//! Skills: how the user wants a kind of work done, kept for each member.
//!
//! The record of a member is `crew-skills/<member-id>.json` in the data dir
//! ([`book`]), and nothing else counts. The home of the member has a readable
//! copy of each skill ([`file`]). Every change can be taken back ([`change`]).
//!
//! A person changes skills over `/ws` (`crate::web::ws::crew_skills`). What a
//! member learns by itself comes in through [`CrewStore::learn`], which decides
//! and saves under one lock: [`own`] has the two tools of the member, [`decide`]
//! what they may do, [`proof`] the words of the user they need, and [`tell`]
//! what the member reads. A person gives a skill to other members ([`give`]).
//! No words of a skill go into a log.
//!
//! Locks: the writer of the crew, then the one in here. The second is never
//! held while a watcher is told.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use parking_lot::Mutex;
use serde_json::{json, Value};
use troupe_protocol::ws::{
    CrewMemberSkills, CrewNoteBy, CrewNoteFrom, CrewSkillAnswerPayload, CrewSkillChange,
    CrewSkillDetail, CrewSkillFilePayload, CrewSkillLineBy, CrewSkillOffer, CrewSkillPayload,
    CrewSkillRefusal, CrewSkillRefused, CrewSkillSetPayload, CrewSkillUndoPayload, CrewSkillWhy,
    CrewSkillWritePayload, CrewSkills,
};

use super::home::CrewHomes;
use super::model::{CrewError, CrewGroup, CrewState, MemberId};
use super::private::Groups;
use super::remembered::plain;
use super::store::{io_error, now_ms, CrewStore};
use crate::acp::atomic_file::{self, NewerSchema};

mod book;
mod change;
mod decide;
mod file;
mod give;
mod own;
mod proof;
mod retire;
mod sentence;
mod similar;
mod tell;
mod words;

pub use book::{Book, Draft, Skill, MAX_ON, MAX_SKILLS};
pub use change::{Change, Words};
pub use decide::{NotDone, Wish};
use file::OnDisk;
pub use own::Learned;
pub(crate) use proof::Answering;
pub use proof::Said;
pub(super) use tell::told_again;
pub use words::{own_words, typed, SentWords};

/// The watch scope, next to `""` and `"remembered"`.
pub const SKILLS_SCOPE: &str = "skills";
const DIR_NAME: &str = "crew-skills";
/// How long the host waits to drop past skills when it could not save that.
const HOUR_MS: u64 = 60 * 60 * 1000;

/// Why a skill was not changed.
#[derive(Debug)]
pub enum SkillError {
    Crew(CrewError),
    /// There is no such skill, offer or change.
    Unknown(&'static str),
    Refused(Box<CrewSkillRefused>),
}

impl From<CrewError> for SkillError {
    fn from(error: CrewError) -> Self {
        Self::Crew(error)
    }
}

impl From<CrewSkillRefused> for SkillError {
    fn from(refused: CrewSkillRefused) -> Self {
        Self::Refused(Box::new(refused))
    }
}

fn refusal(reason: CrewSkillRefusal) -> CrewSkillRefused {
    CrewSkillRefused {
        reason,
        field: None,
        skill_id: None,
        current: None,
    }
}

impl SkillError {
    fn refused(reason: CrewSkillRefusal) -> Self {
        refusal(reason).into()
    }

    fn field(field: &str, reason: CrewSkillRefusal) -> Self {
        CrewSkillRefused {
            field: Some(field.to_string()),
            ..refusal(reason)
        }
        .into()
    }

    fn name_taken(by: &str) -> Self {
        CrewSkillRefused {
            field: Some("name".to_string()),
            skill_id: Some(by.to_string()),
            ..refusal(CrewSkillRefusal::NameTaken)
        }
        .into()
    }

    /// The `/ws` error code.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Crew(error) => error.code(),
            Self::Unknown(_) => "not_found",
            Self::Refused(refused) => match refused.reason {
                CrewSkillRefusal::ChangedSince | CrewSkillRefusal::OfferClosed => {
                    "REVISION_CONFLICT"
                }
                _ => "VALIDATION_ERROR",
            },
        }
    }
}

impl std::fmt::Display for SkillError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Crew(error) => error.fmt(f),
            Self::Unknown(what) => write!(f, "there is no such {what}"),
            Self::Refused(refused) => {
                write!(f, "the skill was not saved: {:?}", refused.reason)?;
                match &refused.field {
                    Some(field) => write!(f, " ({field})"),
                    None => Ok(()),
                }
            }
        }
    }
}

/// What the member wants to keep, and whether the user is asked first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lesson {
    Save(Draft),
    /// The user is asked first, for that reason. The lines are those with an
    /// address that the user never wrote.
    Ask(Draft, CrewSkillWhy, Vec<String>),
}

struct Kept {
    book: Book,
    /// Why the file is never written: a newer Troupe wrote it, or it could not
    /// be read or set aside.
    read_only: Option<String>,
}

type Listener = Box<dyn Fn(&Value) + Send + Sync>;

/// The skills of every member that has a record.
pub struct Skills {
    dir: PathBuf,
    books: Mutex<BTreeMap<String, Kept>>,
    /// The groups that the books were last judged by.
    groups: Mutex<Vec<CrewGroup>>,
    listeners: Mutex<Vec<Listener>>,
    /// What the user wrote for the turns that run.
    answers: proof::Answers,
    /// Before that time nothing past is dropped, because it could not be saved.
    drops_from: AtomicU64,
}

impl Skills {
    /// Reads the records of the members in `crew`. Without `whole` that crew may
    /// miss some, so nobody counts as gone. A crew that is `read_only` gets none
    /// of its files written.
    pub(super) fn open(
        data_dir: &Path,
        crew: &CrewState,
        groups: &Groups,
        homes: &CrewHomes,
        whole: bool,
        read_only: bool,
    ) -> Self {
        let skills = Self {
            dir: data_dir.join(DIR_NAME),
            books: Mutex::default(),
            groups: Mutex::new(crew.groups.clone()),
            listeners: Mutex::default(),
            answers: proof::Answers::default(),
            drops_from: AtomicU64::new(0),
        };
        for member in &crew.members {
            let Ok(id) = MemberId::parse(&member.id) else {
                continue;
            };
            let Some(mut kept) = skills.load(&id, member.created_at, homes, read_only) else {
                continue;
            };
            if !read_only && kept.read_only.is_none() {
                let before = kept.book.clone();
                kept.book.judge(crew, groups, whole);
                homes.settle_skills(&id, &mut kept.book);
                if kept.book != before || !skills.path(&id).exists() {
                    if let Err(error) = skills.save(&id, &kept.book) {
                        log::warn!("[crew] the skills of {id} were not saved: {error}");
                    }
                }
            }
            skills.books.lock().insert(member.id.clone(), kept);
        }
        if whole && !read_only {
            skills.drop_strangers(crew);
        }
        skills
    }

    /// `None` when the member has no record, or only one of an earlier hire.
    /// `keep_file` says that nothing may be written.
    fn load(&self, id: &MemberId, hire: u64, homes: &CrewHomes, keep_file: bool) -> Option<Kept> {
        let path = self.path(id);
        let read_only = |reason: String| {
            log::warn!("[crew] the skills of {id} are read-only");
            Some(Kept {
                book: Book::new(hire),
                read_only: Some(reason),
            })
        };
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return None,
            Err(error) => return read_only(format!("its skills could not be read: {error}")),
        };
        if NewerSchema::check(&path, &bytes, book::VERSION).is_err() {
            return read_only("a newer Troupe saved its skills".to_string());
        }
        let error = match serde_json::from_slice::<Book>(&bytes) {
            Ok(book) => {
                let read_only = None;
                return (book.hire == hire).then_some(Kept { book, read_only });
            }
            Err(error) => error,
        };
        // Only where it breaks: the error itself may quote the skill.
        log::warn!(
            "[crew] the skills of {id} cannot be used (line {}, column {}); reading its files",
            error.line(),
            error.column()
        );
        if keep_file {
            return read_only("its skills cannot be read".to_string());
        }
        if let Err(error) = atomic_file::backup_corrupt(&path, &bytes) {
            return read_only(format!("its skills could not be set aside: {error}"));
        }
        if let Err(error) = std::fs::remove_file(&path) {
            return read_only(format!("its skills could not be set aside: {error}"));
        }
        Some(Kept {
            book: homes.skills_from_files(id, hire, now_ms()),
            read_only: None,
        })
    }

    fn path(&self, id: &MemberId) -> PathBuf {
        self.dir.join(format!("{id}.json"))
    }

    fn save(&self, id: &MemberId, book: &Book) -> io::Result<()> {
        let bytes = serde_json::to_vec(book).map_err(io::Error::other)?;
        match atomic_file::replace_private_tracked(&self.path(id), &bytes) {
            Err(error) if error.landed => {
                log::warn!(
                    "[crew] the skills of {id} are saved but not synced: {}",
                    error.source
                );
                Ok(())
            }
            saved => saved.map_err(|error| error.source),
        }
    }

    fn remove(&self, id: &str) {
        match std::fs::remove_file(self.dir.join(format!("{id}.json"))) {
            Ok(()) => log::info!("[crew] the skills of {id}, who left, are removed"),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => log::warn!("[crew] the skills of {id}, who left, stay: {error}"),
        }
    }

    /// Removes the records of members that left while nothing could be written.
    fn drop_strangers(&self, crew: &CrewState) {
        for entry in std::fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            let name = entry.file_name();
            let id = name.to_str().and_then(|name| name.strip_suffix(".json"));
            if let Some(id) = id.filter(|id| crew.member(id).is_none()) {
                self.remove(id);
            }
        }
    }

    /// Call `listener` with the scope after every change. The writer of the crew
    /// stays locked meanwhile, so a listener must not change that store.
    pub fn on_change(&self, listener: impl Fn(&Value) + Send + Sync + 'static) {
        self.listeners.lock().push(Box::new(listener));
    }

    /// The state of the scope.
    #[must_use]
    pub fn value(&self) -> Value {
        let mut all = CrewSkills {
            members: Vec::new(),
            changes: Vec::new(),
        };
        for (member, Kept { book, read_only }) in self.books.lock().iter() {
            all.members.push(CrewMemberSkills {
                read_only: read_only.is_some().then_some(true),
                ..book.view(member)
            });
            let changes = book.changes.iter();
            all.changes
                .extend(changes.map(|change| book.change_view(member, change)));
        }
        json!(all)
    }

    fn publish(&self) {
        let value = self.value();
        for listener in self.listeners.lock().iter() {
            listener(&value);
        }
    }

    /// The record of this hire, a new one when it has none.
    fn book(&self, member: &str, hire: u64) -> Book {
        let books = self.books.lock();
        let kept = books.get(member).filter(|kept| kept.book.hire == hire);
        kept.map_or_else(|| Book::new(hire), |kept| kept.book.clone())
    }

    fn writable(&self, member: &str) -> Result<(), CrewError> {
        let books = self.books.lock();
        match books.get(member).and_then(|kept| kept.read_only.clone()) {
            Some(reason) => Err(CrewError::ReadOnly { reason }),
            None => Ok(()),
        }
    }

    fn keep(&self, member: &str, book: Book) {
        let read_only = None;
        let kept = Kept { book, read_only };
        self.books.lock().insert(member.to_string(), kept);
    }

    fn with_past(&self, now: u64) -> Vec<String> {
        let books = self.books.lock();
        let past = books.iter();
        let past = past.filter(|(_, kept)| kept.read_only.is_none() && kept.book.has_past(now));
        past.map(|(member, _)| member.clone()).collect()
    }

    /// Whether words are here that go by now.
    pub(super) fn has_past(&self, now: u64) -> bool {
        !self.with_past(now).is_empty()
    }

    /// Whose change it is.
    fn member_of(&self, change_id: &str) -> Option<String> {
        let books = self.books.lock();
        let mut found = books.iter().filter(|(_, kept)| {
            let mut changes = kept.book.changes.iter();
            changes.any(|change| change.id == change_id)
        });
        found.next().map(|(member, _)| member.clone())
    }
}

fn by_user() -> CrewNoteFrom {
    plain(CrewNoteBy::User, now_ms())
}

impl CrewStore {
    /// Changes the skills of `member` with `act`, saves them and tells the
    /// watchers. Nothing is changed when `act` refuses or the record cannot be
    /// written. Answers the skills as they are then.
    fn change_skills<T, E: From<SkillError>>(
        &self,
        member: &str,
        act: impl FnOnce(&mut Book) -> Result<T, E>,
    ) -> Result<(T, Book), E> {
        let _writer = self.writer.lock();
        let writable = self
            .writable()
            .and_then(|()| self.skills.writable(member))
            .and_then(|()| self.skill_owner(member));
        let (id, hire) = writable.map_err(SkillError::from)?;
        let before = self.skills.book(member, hire);
        let mut book = before.clone();
        let done = act(&mut book)?;
        self.commit_skills(&id, &before, &mut book)
            .map_err(SkillError::from)?;
        Ok((done, book))
    }

    fn skill_owner(&self, member: &str) -> Result<(MemberId, u64), CrewError> {
        let state = self.state();
        let hired = state.member(member);
        let hired = hired.ok_or_else(|| CrewError::UnknownMember(member.to_string()))?;
        Ok((MemberId::parse(member)?, hired.created_at))
    }

    /// Saves the record first, then the files: after a crash between the two the
    /// next start writes them. Call it with the writer locked.
    fn commit_skills(
        &self,
        id: &MemberId,
        before: &Book,
        book: &mut Book,
    ) -> Result<(), CrewError> {
        let groups = self.remembered.groups();
        book.judge(&self.state(), &groups, self.names_everybody());
        book.prune(now_ms());
        self.homes().place_skills(id, book);
        if *book != *before {
            self.skills
                .save(id, book)
                .map_err(|error| io_error("saving the skills of a member", &error))?;
            log::info!(
                "[crew] {id} has {} skills now, {} of them on",
                book.skills.len(),
                book.count_on()
            );
        }
        let saved = book.clone();
        self.homes().settle_skills(id, book);
        if *book != saved {
            // Which files are ours. The next start finds out when this fails.
            if let Err(error) = self.skills.save(id, book) {
                log::warn!("[crew] the skill files of {id} were not noted: {error}");
            }
        }
        if *book != *before {
            self.know_lines_of_user(before, book);
            self.skills.keep(id.as_str(), book.clone());
            self.skills.publish();
        }
        Ok(())
    }

    /// An address in a line that the user wrote is one they know.
    fn know_lines_of_user(&self, before: &Book, book: &Book) {
        for skill in &book.skills {
            let old = before.skill(&skill.id).ok();
            // What stands in a changed file may be of the member.
            if old.is_some_and(|old| old.text == skill.text || old.file_changed) {
                continue;
            }
            // An offer that the user changed is the member's but for that.
            let is_its = |offer: &&CrewSkillOffer| offer.skill_id.as_deref() == Some(&skill.id);
            let offers = book.offers.iter().filter(is_its).map(|offer| &offer.text);
            let texts = old.map(|old| &old.text).into_iter().chain(offers);
            let before: Vec<&str> = texts
                .flat_map(|text| text.steps.iter().chain(&text.look_out))
                .map(|line| line.text.as_str())
                .collect();
            let before = before.join("\n");
            let lines = skill.text.steps.iter().chain(&skill.text.look_out);
            for line in lines.filter(|line| line.by == CrewSkillLineBy::User) {
                self.known
                    .wrote(skill.only_in.as_deref(), &line.text, &before);
            }
        }
    }

    /// The crew changed: drops the skills of who is no longer on it, and says
    /// anew where the others count. Call it with the writer locked.
    pub(super) fn follow_skills(&self, crew: &CrewState) {
        let members: Vec<(String, u64)> = {
            let books = self.skills.books.lock();
            let hires = books
                .iter()
                .map(|(member, kept)| (member.clone(), kept.book.hire));
            hires.collect()
        };
        let was = std::mem::replace(&mut *self.skills.groups.lock(), crew.groups.clone());
        let mut left = false;
        for (member, hire) in members {
            let is_there = crew.member(&member);
            if is_there.is_none_or(|member| member.created_at != hire) {
                self.skills.books.lock().remove(&member);
                self.skills.remove(&member);
                left = true;
                continue;
            }
            if was == crew.groups {
                continue;
            }
            let before = self.skills.book(&member, hire);
            let mut book = before.clone();
            book.judge(crew, &self.remembered.groups(), self.names_everybody());
            if book == before || self.skills.writable(&member).is_err() {
                continue;
            }
            if let Ok(id) = MemberId::parse(&member) {
                // The next start judges them again when this fails.
                let _ = self.commit_skills(&id, &before, &mut book);
            }
        }
        if left {
            self.skills.publish();
        }
    }

    /// Compares the files of all skills with what the host wrote, and tells the
    /// watchers when one differs. Blocking.
    pub fn look_at_skill_files(&self) {
        let members: Vec<String> = self.skills.books.lock().keys().cloned().collect();
        for member in members {
            if let Err(error) = self.change_skills(&member, |_| Ok::<(), SkillError>(())) {
                log::info!("[crew] skill files were not looked at ({})", error.code());
            }
        }
    }

    /// Drops the skills that a person took out a day before `now`, with all that
    /// was told of them. Blocking.
    pub(super) fn drop_past_skills(&self, now: u64) {
        if self.writable().is_err() || now < self.skills.drops_from.load(Ordering::Relaxed) {
            return;
        }
        for member in self.skills.with_past(now) {
            let dropped = self.change_skills(&member, |book| {
                book.drop_past(now);
                Ok::<(), SkillError>(())
            });
            if let Err(error) = dropped {
                let again = now.saturating_add(HOUR_MS);
                self.skills.drops_from.store(again, Ordering::Relaxed);
                log::warn!(
                    "[crew] the skills taken out by {member} stay ({})",
                    error.code()
                );
            }
        }
    }

    /// The way in for what `member` learns by itself. `decide` sees its skills
    /// as they are and says what to do: nothing comes between that and the
    /// save. A draft passes the same checks as what a person writes, and says
    /// itself whose each line is. Answers the id of the skill, or of the offer.
    ///
    /// The writer of the crew is locked while `decide` runs, and it cannot be
    /// locked twice: `decide` may read the store, but any change of it from
    /// there would hang the whole crew.
    pub fn learn<E: From<SkillError>>(
        &self,
        member: &str,
        decide: impl FnOnce(&Book) -> Result<Lesson, E>,
    ) -> Result<String, E> {
        let (id, _) = self.change_skills(member, |book| {
            let id = match decide(book)? {
                Lesson::Save(draft) => {
                    let from = draft.from.clone();
                    book.put(draft, from)
                }
                Lesson::Ask(draft, why, strange) => book.offer(draft, why, strange),
            };
            id.map_err(E::from)
        })?;
        Ok(id)
    }

    fn skill_detail(
        &self,
        member: &str,
        book: &Book,
        id: &str,
    ) -> Result<CrewSkillDetail, SkillError> {
        let skill = book.skill(id)?;
        let member = MemberId::parse(member)?;
        let file = if skill.file_changed {
            self.homes().skill_on_disk(&member, &skill.slug)
        } else {
            OnDisk::Missing
        };
        Ok(CrewSkillDetail {
            skill: skill.view(),
            text: skill.text.clone(),
            because: skill.because.clone(),
            earlier: skill.earlier.clone(),
            file_hash: file.hash(),
            file_text: file.text(),
        })
    }

    /// One skill whole. Its file is looked at when it may be.
    pub fn skill(&self, asked: &CrewSkillPayload) -> Result<CrewSkillDetail, SkillError> {
        let member = &asked.member_id;
        let looked = self.change_skills(member, |_| Ok::<(), SkillError>(()));
        let book = match looked {
            Ok(((), book)) => book,
            Err(_) => {
                let (_, hire) = self.skill_owner(member)?;
                self.skills.book(member, hire)
            }
        };
        self.skill_detail(member, &book, &asked.skill_id)
    }

    /// A person writes a new skill, or changes one.
    pub fn write_skill(&self, asked: CrewSkillWritePayload) -> Result<CrewSkillDetail, SkillError> {
        let CrewSkillWritePayload {
            member_id: member,
            skill_id,
            base,
            fields,
        } = asked;
        let (id, book) = self.change_skills(&member, |book| {
            let old = skill_id.as_deref().map(|id| book.skill(id)).transpose()?;
            let text = book::checked(book::written(fields, old.map(|skill| &skill.text)))?;
            // What is saved already is no conflict: a client sends its change
            // again when the first reply got lost.
            if let Some(old) = old.filter(|old| base != Some(old.rev) && old.text != text) {
                return Err(SkillError::from(CrewSkillRefused {
                    current: Some(self.skill_detail(&member, book, &old.id)?),
                    ..refusal(CrewSkillRefusal::ChangedSince)
                }));
            }
            let by = by_user();
            let draft = Draft {
                skill_id,
                text,
                because: None,
                from: by.clone(),
            };
            book.put(draft, by)
        })?;
        self.skill_detail(&member, &book, &id)
    }

    /// Switches one skill, or whether the member learns.
    pub fn set_skill(&self, asked: &CrewSkillSetPayload) -> Result<CrewMemberSkills, SkillError> {
        let CrewSkillSetPayload {
            member_id: member,
            skill_id,
            on,
            everywhere,
            learns,
        } = asked;
        let ((), book) = self.change_skills(member, |book| {
            match (skill_id, on, everywhere, learns) {
                (None, None, None, Some(learns)) => book.learns = *learns,
                (Some(id), Some(on), None, None) => self.switch_skill(book, id, *on)?,
                (Some(id), None, Some(everywhere), None) => {
                    let skill = book.skill_mut(id)?;
                    skill.everywhere = *everywhere;
                    if *everywhere {
                        skill.only_in = None;
                    }
                }
                _ => {
                    let want = "skillId with one of on and everywhere, or learns alone";
                    return Err(CrewError::Invalid(format!("expected {want}")).into());
                }
            }
            Ok::<(), SkillError>(())
        })?;
        Ok(book.view(member))
    }

    fn switch_skill(&self, book: &mut Book, id: &str, on: bool) -> Result<(), SkillError> {
        let has_room = book.count_on() < MAX_ON;
        let skill = book.skill_mut(id)?;
        if on && !skill.on {
            let group = skill.only_in.as_deref();
            if group.is_some_and(|group| self.state().group(group).is_none()) {
                return Err(SkillError::refused(CrewSkillRefusal::GroupIsGone));
            }
            if !has_room {
                return Err(SkillError::refused(CrewSkillRefusal::TooManyOn));
            }
        }
        skill.on = on;
        Ok(())
    }

    /// A person keeps what a member suggested, or says no.
    pub fn answer_skill_offer(
        &self,
        asked: CrewSkillAnswerPayload,
    ) -> Result<CrewSkillOffer, SkillError> {
        let CrewSkillAnswerPayload {
            member_id: member,
            offer_id,
            keep,
            fields,
        } = asked;
        let ((), book) = self.change_skills(&member, |book| {
            book.answer(&offer_id, keep, fields, by_user())
        })?;
        let mut offers = book.offers.into_iter();
        let answered = offers.find(|offer| offer.id == offer_id);
        answered.ok_or(SkillError::Unknown("offer"))
    }

    /// Takes a change back, or puts it in place again.
    pub fn undo_skill(&self, asked: &CrewSkillUndoPayload) -> Result<CrewSkillChange, SkillError> {
        let CrewSkillUndoPayload { change_id, undone } = asked;
        let member = self.skills.member_of(change_id);
        let member = member.ok_or(SkillError::Unknown("change"))?;
        let ((), book) =
            self.change_skills(&member, |book| book.flip(change_id, *undone, now_ms()))?;
        change_of(&member, &book, change_id)
    }

    pub fn delete_skill(&self, asked: &CrewSkillPayload) -> Result<CrewSkillChange, SkillError> {
        let member = &asked.member_id;
        let (id, book) =
            self.change_skills(member, |book| book.delete(&asked.skill_id, by_user()))?;
        change_of(member, &book, &id)
    }

    /// Takes the words of a file that was changed outside, or writes ours back.
    /// A yes counts only for the file the person saw: the member can write there
    /// too.
    pub fn answer_skill_file(
        &self,
        asked: &CrewSkillFilePayload,
    ) -> Result<CrewSkillDetail, SkillError> {
        let CrewSkillFilePayload {
            member_id: member,
            skill_id,
            take,
            seen,
        } = asked;
        let id = MemberId::parse(member)?;
        let ((), book) = self.change_skills(member, |book| {
            let skill = book.skill(skill_id)?;
            if !skill.file_changed {
                return Ok(());
            }
            let on_disk = self.homes().skill_on_disk(&id, &skill.slug);
            if on_disk.hash() != *seen {
                return Err(SkillError::from(CrewSkillRefused {
                    current: Some(self.skill_detail(member, book, skill_id)?),
                    ..refusal(CrewSkillRefusal::ChangedSince)
                }));
            }
            if *take {
                let fields = match &on_disk {
                    OnDisk::Holds(bytes) => file::read(bytes),
                    OnDisk::Missing | OnDisk::Odd(_) => None,
                };
                let unreadable = || SkillError::refused(CrewSkillRefusal::UnreadableFile);
                let fields = fields.ok_or_else(unreadable)?;
                let by = by_user();
                let draft = Draft {
                    skill_id: Some(skill_id.clone()),
                    text: book::written(fields, Some(&skill.text)),
                    because: None,
                    from: by.clone(),
                };
                book.put(draft, by)?;
            }
            let skill = book.skill_mut(skill_id)?;
            if matches!(on_disk, OnDisk::Odd(_)) {
                // Nothing there is ours to remove: it gets another folder.
                skill.slug.clear();
            } else {
                // What the person saw may be written over, and nothing newer.
                skill.file_hash.clone_from(seen);
            }
            Ok(())
        })?;
        self.skill_detail(member, &book, skill_id)
    }
}

fn change_of(member: &str, book: &Book, id: &str) -> Result<CrewSkillChange, SkillError> {
    let mut changes = book.changes.iter();
    let change = changes.find(|change| change.id == id);
    let change = change.ok_or(SkillError::Unknown("change"))?;
    Ok(book.change_view(member, change))
}

#[cfg(test)]
#[path = "skills_tests.rs"]
mod tests;
