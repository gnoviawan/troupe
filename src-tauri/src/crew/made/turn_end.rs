//! What happens around a turn: it is noted when it begins, and when it is over
//! the host looks once at what it made. Nobody waits for that.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use tokio::runtime::Handle;
use troupe_protocol::ws::{CrewMadeLooked, CrewMadeState, CrewNoteFrom};

use super::at_work::{AtWork, Ended};
use super::later::again;
use super::one::{One, MAX_READ, MAX_READ_OF_MANY};
use super::record::{Many, Record, What, MAX_FILES};
use super::store::{home_of, Looked};
use super::{aside, made, How, Row, Stamped, Turn};
use crate::acp::events;
use crate::acp::host_mcp::chat_reader::{turn_records, turn_reply};
use crate::acp::AcpManager;
use crate::crew::model::MemberId;
use crate::crew::requests::in_time;
use crate::crew::rooms::model::turn_of_chat_turn;
use crate::crew::rooms::works::also_named;
use crate::crew::rooms::{self, installed_work_for, WorkFor};
use crate::crew::turns::AdmittedTurn;
use crate::crew::CrewStore;
use crate::web::sink::AcpEvent;

/// With what [`in_time`] adds, a turn counts as looked at after two seconds, also
/// when the disk does not answer.
pub(super) const LOOK: Duration = Duration::from_millis(1_750);
/// How long a look waits for another one at the same files. One that hangs would
/// keep a thread for each turn after it.
const WAITS: Duration = Duration::from_secs(60);

/// A member works on a turn. Dropped without [`Self::over`], the agent never got
/// it.
pub(crate) struct Making {
    store: Arc<CrewStore>,
    number: u64,
}

impl Making {
    /// The turn is over, however it ended, and that was told. A turn of no member
    /// makes nothing.
    pub(crate) fn over(making: Option<Self>) {
        let Some(Self { store, number }) = &making else {
            return;
        };
        if let Some(ended) = store.made.works.end(*number) {
            tokio::spawn(look_and_tell(Arc::clone(store), ended));
        }
    }
}

impl Drop for Making {
    fn drop(&mut self) {
        self.store.made.works.never_began(self.number);
    }
}

/// Somebody looks for what the work from `from` made. Dropped, also by a look
/// that broke off, nobody does any more.
pub(crate) struct Looking {
    store: Arc<CrewStore>,
    from: CrewNoteFrom,
}

impl Looking {
    fn of(store: &Arc<CrewStore>, ended: &Ended) -> Self {
        Self {
            store: Arc::clone(store),
            from: ended.from.clone(),
        }
    }
}

impl Drop for Looking {
    fn drop(&mut self) {
        self.store.made.works.looked_at(&self.from);
    }
}

/// What the work was for, as the groups have it.
#[derive(Default)]
struct Asked {
    group: Option<String>,
    request: Option<String>,
    /// When the job began that the turn is a round of.
    job_since: Option<u64>,
    /// What the job named as proofs in this turn.
    proofs: Vec<String>,
}

impl Asked {
    fn of(ended: &Ended) -> Self {
        let CrewNoteFrom {
            chat_id,
            turn_id,
            goes_on_with,
            place,
            ..
        } = &ended.from;
        let group = place.as_ref().and_then(|place| place.group());
        let mut asked = Self {
            group: group.map(str::to_string),
            ..Self::default()
        };
        let Some(began) = goes_on_with.as_ref().or(turn_id.as_ref()) else {
            return asked;
        };
        if asked.group.is_none() {
            asked.group = match installed_work_for(began) {
                WorkFor::Group(group) | WorkFor::Phone(Some(group)) => Some(group),
                _ => None,
            };
        }
        let Some(rooms) = rooms::installed() else {
            return asked;
        };
        let turn = turn_of_chat_turn(began).and_then(|id| rooms.store().turn(id).ok()?);
        asked.request = turn.map(|turn| turn.request_id);
        let is_its = |turn: &String| turn_id.as_ref() == Some(turn) || turn == began;
        let mut works = rooms.store().works().unwrap_or_default().into_iter();
        let work = works.find(|work| {
            let is_round = is_its(&work.turn_id) || work.round_turns.iter().any(is_its);
            is_round && Some(&work.chat_id) == chat_id.as_ref()
        });
        if let Some(work) = work {
            asked.job_since = Some(work.began_at).filter(|at| *at > 0);
            let parts = work.parts.into_iter().filter(|part| {
                let is_new = part.done_at.is_none_or(|at| at >= ended.since);
                part.done && is_new
            });
            asked.proofs = parts.filter_map(|part| part.proof).collect();
        }
        asked
    }
}

/// Looks at what the turn made and tells that it was looked at, once, whatever
/// comes of it.
async fn look_and_tell(store: Arc<CrewStore>, ended: Ended) {
    let looking = Looking::of(&store, &ended);
    let looked = Arc::new(Looked::new(CrewMadeLooked {
        chat_id: ended.from.chat_id.clone().unwrap_or_default(),
        turn_id: ended.from.turn_id.clone(),
    }));
    let asked = Asked::of(&ended);
    let (its, turn) = (Arc::clone(&store), Arc::clone(&looked));
    let look = in_time(LOOK, move |_| {
        its.look_after(&ended, &asked, Some(&turn), Some(looking));
    });
    if look.await.is_none() {
        log::warn!("[crew] nobody waits any more for a look at what a turn made");
    }
    store.made.say(&looked);
}

/// Work without a turn is over, and nobody waits to hear that.
fn look_later(store: &Arc<CrewStore>, ended: Ended) {
    let looking = Looking::of(store, &ended);
    let asked = Asked::of(&ended);
    let store = Arc::clone(store);
    aside(move || {
        store.look_after(&ended, &asked, None, Some(looking));
    });
}

/// What stands under the answer of a turn.
struct Found {
    home: PathBuf,
    /// Each with the newest time of its files.
    rows: Vec<(What, u64)>,
    /// All files that are new, changed or moved.
    seen: Vec<Stamped>,
}

fn find(home: PathBuf, member: &Path, folders: &[PathBuf], ended: &Ended, asked: &Asked) -> Found {
    let made = made(&Turn {
        home: &home,
        home_is_also: &also_named(&home, member),
        since: ended.since,
        job_since: asked.job_since,
        now: ended.now,
        answer: &ended.answer,
        proofs: &asked.proofs,
        tools: &ended.tools,
        folders,
        is_alone: ended.is_alone,
        follows_others: ended.follows_others,
    });
    let of_folder = |below: &Path, files: &[Stamped]| {
        let (many, at) = many(&home, files.iter().collect())?;
        let below = below.to_str()?.to_string();
        let state = CrewMadeState::Here;
        Some((What::Folder { below, state, many }, at))
    };
    let rows = made.rows.iter().filter_map(|row| match row {
        Row::File(file) => {
            let what = What::File {
                file: One::new(&home, file, MAX_READ)?,
                was: None,
                edited: file.how == How::Changed,
            };
            Some((what, file.at))
        }
        Row::Folder { below, files } => of_folder(below, files),
    });
    let mut rows: Vec<(What, u64)> = rows.collect();
    let more = made.more.iter().flat_map(|row| match row {
        Row::File(file) => std::slice::from_ref(file),
        Row::Folder { files, .. } => files.as_slice(),
    });
    let more = many(&home, more.collect());
    rows.extend(more.map(|(many, at)| (What::List { many }, at)));
    Found {
        home,
        rows,
        seen: made.seen,
    }
}

/// One row for all of `files` that are still there, and the newest time of them.
fn many(home: &Path, files: Vec<&Stamped>) -> Option<(Many, u64)> {
    let newest = files.iter().map(|file| file.at).max()?;
    let (first, others) = files.split_at(files.len().min(MAX_FILES));
    let first = first.iter();
    let first = first.filter_map(|file| One::new(home, file, MAX_READ_OF_MANY));
    let first: Vec<One> = first.collect();
    let others = others.iter();
    let others = others.filter_map(|file| std::fs::symlink_metadata(&file.path).ok());
    let others: Vec<u64> = others.map(|file| file.len()).collect();
    let many = Many {
        count: u32::try_from(first.len() + others.len()).unwrap_or(u32::MAX),
        size: first.iter().map(|file| file.now.size).chain(others).sum(),
        files: first,
    };
    (!many.files.is_empty()).then_some((many, newest))
}

impl CrewStore {
    /// The turn `turn` of the chat of `admitted` is about to begin. It goes on
    /// with the work of `goes_on_with`, when that is another turn.
    pub(crate) fn makes(
        self: &Arc<Self>,
        admitted: &AdmittedTurn,
        turn: Option<&str>,
        goes_on_with: Option<&str>,
    ) -> Option<Making> {
        let hire = (admitted.member.to_string(), admitted.hire);
        let from = CrewNoteFrom {
            turn_id: turn.map(str::to_string),
            goes_on_with: goes_on_with.map(str::to_string),
            ..self.origin_in(&admitted.chat)?
        };
        let works = &self.made.works;
        let (number, before) = works.begin(&hire, &admitted.chat, from, true)?;
        if let Some(before) = before {
            look_later(self, before);
        }
        let store = Arc::clone(self);
        aside(move || store.made.save_at_work());
        Some(Making {
            store: Arc::clone(self),
            number,
        })
    }

    /// Looks at what `ended` made and how the member's older files fare. It reads
    /// files, so it may hang. `looking` ends when the rows of `ended` are there.
    fn look_after(
        &self,
        ended: &Ended,
        asked: &Asked,
        looked: Option<&Looked>,
        looking: Option<Looking>,
    ) {
        let Ok(id) = MemberId::parse(&ended.hire.0) else {
            return;
        };
        let gate = self.made.gate(&ended.hire);
        let Some(at_gate) = gate.try_lock_for(WAITS) else {
            log::warn!("[crew] what a turn made was not looked at: an earlier look hangs");
            return;
        };
        let home = || home_of(self.homes(), &self.state(), &ended.hire);
        let named = self.homes().home_dir(&id);
        let folders = self.folders_of(&ended.hire);
        let mut found = find(home(), &named, &folders, ended, asked);
        // The member was let go meanwhile, and its folder moved away.
        let home = home();
        if home != found.home {
            found = find(home, &named, &folders, ended, asked);
        }
        let moved = self.moved(&found.seen);
        let news = self.older_rows(ended, &found, &moved);
        let Found { home, rows, .. } = found;
        let count = rows.len();
        let is_gone =
            |group: &String| self.names_everybody() && self.state().group(group).is_none();
        self.made.commit(looked, |held| {
            news.into_iter().for_each(|record| held.put(record));
            if asked.group.as_ref().is_some_and(is_gone) {
                return Vec::new();
            }
            for (what, newest) in rows {
                let is_known = |known: &Record| {
                    let is_same_turn = ended.from.turn_id.is_some()
                        && known.from.turn_id == ended.from.turn_id
                        && known.from.chat_id == ended.from.chat_id;
                    let is_same_request = asked.request.is_some() && known.request == asked.request;
                    newest < ended.since || is_same_turn || is_same_request
                };
                if held.has(&what, &home, is_known) {
                    continue;
                }
                held.is_at(ended.hire.clone(), home.clone());
                held.records.push(Record {
                    id: uuid::Uuid::new_v4().to_string(),
                    rev: 0,
                    member_id: ended.hire.0.clone(),
                    hire: ended.hire.1,
                    from: ended.from.clone(),
                    group: asked.group.clone(),
                    request: asked.request.clone(),
                    what,
                });
            }
            held.prune();
            Vec::new()
        });
        if count > 0 {
            log::info!("[crew] {id} made something: {count} rows");
        }
        drop((at_gate, looking));
        self.look_elsewhere(&ended.hire, &moved);
    }

    /// Those of `seen` that are in no row yet.
    fn moved<'a>(&self, seen: &'a [Stamped]) -> Vec<&'a Stamped> {
        let rows = self.made.rows(|_, _| true).into_iter();
        let known = rows.filter_map(|(record, home)| record.what.path(&home));
        let known: HashSet<PathBuf> = known.collect();
        let is_new = |file: &&Stamped| !known.contains(&file.path);
        seen.iter().filter(is_new).collect()
    }

    /// The rows that are not as they were: those of the member, and those of
    /// others for a file that it just made. What is elsewhere and was not just
    /// made is looked at later ([`Self::look_elsewhere`]).
    fn older_rows(&self, ended: &Ended, found: &Found, moved: &[&Stamped]) -> Vec<Record> {
        let made: Vec<PathBuf> = found
            .rows
            .iter()
            .filter_map(|(what, _)| what.path(&found.home))
            .collect();
        let is_made_now = |path: &PathBuf| made.contains(path);
        let rows = self.made.rows(|record, home| {
            let path = record.what.path(home);
            let is_its = record.hire() == ended.hire && !record.is_elsewhere();
            is_its || path.as_ref().is_some_and(is_made_now)
        });
        let news = rows.iter().filter_map(|(record, home)| {
            let is_its = record.hire() == ended.hire;
            again(record, home, 0..0, if is_its { moved } else { &[] })
        });
        news.collect()
    }
}

/// Follows the words and tools of `chat`, and an agent that goes on there without
/// a turn. `last_turn` is the newest turn of the chat.
pub(crate) fn hears(chat: &str, event: &AcpEvent, last_turn: impl FnOnce() -> Option<String>) {
    let Some(crew) = crate::crew::installed() else {
        return;
    };
    let works = &crew.made.works;
    works.hear(chat, event);
    let is_working = match event.type_ {
        events::EVENT_AGENT_WORKING => event.payload["working"] == true,
        events::EVENT_SESSION_CLOSED => false,
        _ => return,
    };
    if !is_working {
        if let Some(ended) = works.end_without_turn(chat) {
            look_later(&crew, ended);
        }
        return;
    }
    let from = crew.origin_in(chat);
    if let Some((member, from)) = crew.member_working_in(chat).zip(from) {
        let turn_id = last_turn();
        let hire = (member.id, member.created_at);
        works.begin(&hire, chat, CrewNoteFrom { turn_id, ..from }, false);
    }
}

/// Looks once at what the turns made that ran when the last host was killed.
pub fn look_after_a_cut(acp: &Arc<AcpManager>, store: &Arc<CrewStore>, handle: &Handle) {
    let cut = store.made.cut();
    if cut.is_empty() {
        return;
    }
    log::info!("[crew] {} turns were cut off", cut.len());
    let (acp, store) = (Arc::clone(acp), Arc::clone(store));
    handle.spawn(async move {
        for work in cut {
            look_and_tell(Arc::clone(&store), cut_off(&acp, &work).await).await;
            let store = Arc::clone(&store);
            aside(move || {
                store.made.commit(None, |held| {
                    held.cut.retain(|cut| *cut != work);
                    Vec::new()
                });
            });
        }
    });
}

/// What is saved of the turn `work`. It ended with the last thing that is there.
async fn cut_off(acp: &AcpManager, work: &AtWork) -> Ended {
    let mut ended = Ended {
        hire: (work.member_id.clone(), work.hire),
        from: work.from.clone(),
        since: work.since,
        now: work.since,
        answer: String::new(),
        tools: Vec::new(),
        is_alone: work.is_alone,
        follows_others: work.follows_others,
    };
    let turn = work.from.chat_id.as_ref().zip(work.from.turn_id.as_ref());
    if let Some((saved, (chat, turn))) = acp.persistence().zip(turn) {
        let records = turn_records(&saved, chat, turn, None).await;
        let (records, _) = records.unwrap_or_default();
        let last = records.last().map(|record| record.recorded_at);
        ended.now = last.unwrap_or_default().max(work.since);
        let answer = turn_reply(&saved, chat, turn.clone()).await;
        ended.answer = answer.ok().flatten().unwrap_or_default();
    }
    ended.from.at = ended.now;
    ended
}

/// The rows that `member` gets when it says `answer` in `chat` now.
#[cfg(test)]
pub(crate) fn answer_for_test(
    store: &CrewStore,
    member: &str,
    chat: &str,
    answer: &str,
) -> Vec<troupe_protocol::ws::CrewMadeFile> {
    let turn = uuid::Uuid::new_v4().to_string();
    answers_for_test(store, member, chat, &turn, answer)
}

/// The same for the turn `turn`.
#[cfg(test)]
pub(crate) fn answers_for_test(
    store: &CrewStore,
    member: &str,
    chat: &str,
    turn: &str,
    answer: &str,
) -> Vec<troupe_protocol::ws::CrewMadeFile> {
    let now = crate::crew::store::now_ms();
    let hire = store.state().member(member).unwrap().created_at;
    let ended = Ended {
        hire: (member.to_string(), hire),
        from: CrewNoteFrom {
            at: now,
            turn_id: Some(turn.to_string()),
            ..store.origin_in(chat).unwrap()
        },
        since: now,
        now,
        answer: answer.to_string(),
        tools: Vec::new(),
        is_alone: true,
        follows_others: false,
    };
    store.look_after(&ended, &Asked::of(&ended), None, None);
    let made: troupe_protocol::ws::CrewMade = serde_json::from_value(store.made.value()).unwrap();
    let rows = made.files.into_iter();
    rows.filter(|row| row.from == ended.from).collect()
}

/// `member` has just ended the turn `turn` of `chat`, and said `words` last.
/// Until what this answers is dropped, somebody looks for its files.
#[cfg(test)]
pub(crate) fn looks_for_test(
    store: &Arc<CrewStore>,
    member: &str,
    chat: &str,
    turn: &str,
    words: &str,
) -> Looking {
    let hire = store.state().member(member).unwrap().created_at;
    let from = CrewNoteFrom {
        turn_id: Some(turn.to_string()),
        ..store.origin_in(chat).unwrap()
    };
    let works = &store.made.works;
    let hire = (member.to_string(), hire);
    let (number, _) = works.begin(&hire, chat, from, true).unwrap();
    let said = AcpEvent {
        sid: Some(chat.to_string()),
        type_: events::EVENT_MESSAGE_CHUNK,
        payload: serde_json::json!({ "role": "agent", "content": { "text": words } }),
    };
    works.hear(chat, &said);
    Looking::of(store, &works.end(number).unwrap())
}

#[cfg(test)]
#[path = "turn_end_tests.rs"]
mod tests;
