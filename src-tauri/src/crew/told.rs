//! What the session behind a member's chat was told last of the member's role,
//! its notes, its skills, its projects and what the chat is for. A turn tells only what differs.
//!
//! The mark of that is in memory only, on the [`CrewStore`]. It says what an
//! agent's session holds, and a host that was not running cannot know: the
//! session may have been compacted, or used by another host. So after a restart
//! each chat is told everything once. That is cheap, and a mark on disk that is
//! wrong would leave a member without its role.
//!
//! When in doubt everything is told again. A turn takes the mark away and puts
//! one back only when it ended by itself ([`Telling::told`]), so one that
//! failed, was stopped or never got to its agent leaves none. [`hears`] takes
//! it away when an agent compacted the session, and [`forget`] when it built
//! the session anew. Another agent or account has another [`AgentSession`].
//!
//! | Agent | How the host hears of a compaction |
//! |---|---|
//! | The adapters for Claude and Codex | A tool call "Compact conversation" |
//! | OpenCode 2 | A marker on `session_info_update` |
//! | Any that reports its use | The context in use falls by half |
//! | Any | A turn that is a slash command counts as one |
//! | The others | Not at all: [`TURNS`] is there for them |

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use parking_lot::Mutex;
use serde_json::Value;

use super::from_phone::FromPhone;
use super::memory::note;
use super::model::MemberId;
use super::projects;
use super::skills::told_again;
use super::store::CrewStore;
use super::turns::{role_envelope, AdmittedTurn};
use crate::acp::antigravity_agent::AntigravityLaunchAuth;
use crate::acp::claude_agent::ClaudeLaunchAuth;
use crate::acp::codex_agent::CodexLaunchAuth;
use crate::acp::config::AgentId;
use crate::acp::{events, AcpManager};
use crate::logging::redact_session_id;
use crate::web::sink::AcpEvent;

/// For how many turns a session keeps what it was told, the turn that told
/// everything included. The next one tells everything again.
const TURNS: u32 = 19;

/// How a member saves a note.
const SAVE_A_NOTE: &str = "- <text> <!-- crew-note:<unique-id> added:<unix secs> -->";

/// How a member keeps its notes true. Without this it adds a second one.
const CHANGE_A_NOTE: &str = "When a note is no longer true, or says the same as a new one, change \
                             it with `crew_note_change`. Do not add a second one.";

/// What is worth a note. Without this a member saves only what it is asked to.
const WORTH_A_NOTE: &str = "Save, without being asked, what will still help you next month: how \
                            the user wants things done, what they corrected, and the names, \
                            prices and days that stay. Leave out what only this task needs.";

/// [`WORTH_A_NOTE`] for a member that learns: how work is done is a skill then,
/// and with both texts it would write everything twice.
const WORTH_A_NOTE_BESIDE_SKILLS: &str = "Save, without being asked, what will still help you \
                                          next month: what the user wishes, and the names, prices \
                                          and days that stay. Leave out what only this task needs.";

/// Lines of MEMORY.md may be kept to a group that the chat is not for. The
/// member can open the file, and may have been told to when it misses a note,
/// so it is told that there are some and to leave them.
const LEFT_OUT: &str = "Some lines of MEMORY.md are left out here because they belong to another \
                        chat. Do not open the file for them, bring them up or write them down \
                        again.\n";

/// Told once when the member has none of its folders any more.
const NO_FOLDERS: &str = "The folders you were given earlier in this chat no longer count.";

/// Told once when the member knows none of its projects any more.
const NO_PROJECTS: &str = "<troupe-projects>\nThe projects you were told of earlier in this chat \
                           no longer count. The user picks none for you any more.\n\
                           </troupe-projects>";

/// What a member has to know in one of its chats, as it is now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Briefing {
    pub member: MemberId,
    /// `None` when ROLE.md is there and could not be read.
    pub role: Option<String>,
    /// `None` when MEMORY.md is there and could not be read.
    pub notes: Option<Notes>,
    /// The skills that count here, as the member reads it. `None` when there
    /// are none and it learns none.
    pub skills: Option<String>,
    /// What the chat is for, as the member reads it. `None` for a personal one.
    pub place: Option<String>,
    /// The folders it was given, as it reads of them in its role. `None` when
    /// it has none.
    pub folders: Option<String>,
    /// The projects it knows and how they are. `None` when there are none.
    pub projects: Option<projects::Told>,
}

/// The text of MEMORY.md as it may stand in a prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notes {
    pub text: String,
    /// Older notes had no room.
    pub truncated: bool,
    /// The lines that may not be told in this chat, also as they would stand in
    /// a prompt.
    pub left_out: Vec<String>,
    /// The member saves how work is done as a skill.
    pub learns: bool,
}

/// The agent that holds the session of a chat, as far as that decides what the
/// session can hold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AgentSession {
    /// An installed agent on an account. A new process of it opens the same
    /// session again.
    Installed {
        agent: String,
        claude: ClaudeLaunchAuth,
        codex: CodexLaunchAuth,
        antigravity: AntigravityLaunchAuth,
    },
    /// The host does not know what it runs, so only this very process counts.
    Process(AgentId),
}

impl AgentSession {
    pub(crate) fn of(acp: &AcpManager, agent: &AgentId) -> Self {
        let installed = acp.agent_launch(agent).and_then(|launch| {
            Some(Self::Installed {
                agent: launch.config.config_id?,
                claude: launch.claude,
                codex: launch.codex,
                antigravity: launch.antigravity,
            })
        });
        installed.unwrap_or_else(|| Self::Process(agent.clone()))
    }
}

/// What a session was told. Hashes, because the texts can be long and private.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Mark {
    session: AgentSession,
    /// The turns since everything was told, that one included.
    turns: u32,
    /// `None`, here and below: not told as it was then.
    role: Option<u64>,
    /// The role said which folders the member was given.
    folders: bool,
    notes: Option<NotesMark>,
    skills: Option<u64>,
    place: Option<u64>,
    projects: Option<projects::Mark>,
    /// What a message from the user's phone means.
    phone: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct NotesMark {
    lines: Vec<LineMark>,
    truncated: bool,
    /// It was told that lines are left out.
    leaves_out: bool,
    learns: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct LineMark {
    hash: u64,
    /// The id a saved note has. It names a note that is gone.
    id: Option<String>,
}

fn hash(text: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

impl Briefing {
    /// What a session that was told `told` still has to be told, and what it
    /// was told after that.
    fn since(&self, told: Option<&Mark>, session: AgentSession) -> (Option<String>, Mark) {
        let told = told.filter(|told| told.session == session && told.turns < TURNS);
        let blocks = [
            self.role_since(told),
            self.notes_since(told),
            self.skills_since(told),
            self.place_since(told),
            self.projects_since(told),
        ];
        let blocks: Vec<String> = blocks.into_iter().flatten().collect();
        let mark = Mark {
            session,
            turns: told.map_or(1, |told| told.turns + 1),
            role: self.role.as_deref().map(|role| self.role_mark(role)),
            folders: self.folders.is_some(),
            notes: self.notes.as_ref().map(Notes::mark),
            skills: self.skills.as_deref().map(hash),
            place: self.place.as_deref().map(hash),
            projects: self.projects_mark(told),
            phone: told.is_some_and(|told| told.phone),
        };
        ((!blocks.is_empty()).then(|| blocks.join("\n")), mark)
    }

    fn role_since(&self, told: Option<&Mark>) -> Option<String> {
        let role = self.role.as_deref()?;
        if told.is_some_and(|told| told.role == Some(self.role_mark(role))) {
            return None;
        }
        let had_folders = told.is_some_and(|told| told.folders);
        let folders = self.folders.as_deref();
        let folders = folders.or_else(|| had_folders.then_some(NO_FOLDERS));
        if role.trim().is_empty() {
            let folders = folders.map_or_else(String::new, |words| format!("\n{words}"));
            return Some(format!(
                "<troupe-role member=\"{}\">\nYour ROLE.md is empty. A role you were given \
                 earlier in this chat no longer counts. This does not change what you must ask \
                 about first.{folders}\n</troupe-role>",
                self.member
            ));
        }
        Some(role_envelope(&self.member, role, folders))
    }

    /// The mark of `role` with the folders that are told in it.
    fn role_mark(&self, role: &str) -> u64 {
        let folders = self.folders.as_deref().unwrap_or_default();
        hash(&format!("{}\n{folders}", role.trim()))
    }

    fn notes_since(&self, told: Option<&Mark>) -> Option<String> {
        let Some(notes) = &self.notes else {
            return told.is_none().then(|| {
                format!(
                    "<troupe-memory>\nYour notes in MEMORY.md in your home folder could not be \
                     read for this turn. To remember something new, append one line there as: \
                     {SAVE_A_NOTE}. Notes save immediately; never store secrets.\n</troupe-memory>"
                )
            });
        };
        let Some(told) = told.and_then(|told| told.notes.as_ref()) else {
            return Some(notes.whole());
        };
        let now = notes.mark();
        if *told == now {
            return None;
        }
        let whole = notes.whole();
        let change = notes.change(told, &now);
        let told = change
            .filter(|change| change.len() < whole.len())
            .unwrap_or(whole);
        (!told.is_empty()).then_some(told)
    }

    fn skills_since(&self, told: Option<&Mark>) -> Option<String> {
        let told = told.and_then(|told| told.skills);
        if self.skills.as_deref().map(hash) == told {
            return None;
        }
        if told.is_some() {
            return Some(told_again(self.skills.as_deref()));
        }
        self.skills.clone()
    }

    fn place_since(&self, told: Option<&Mark>) -> Option<String> {
        let place = self.place.as_deref()?;
        let is_told = told.is_some_and(|told| told.place == Some(hash(place)));
        (!is_told).then(|| place.to_string())
    }

    fn projects_since(&self, told: Option<&Mark>) -> Option<String> {
        let before = told.and_then(|told| told.projects.as_ref());
        match (&self.projects, before) {
            (Some(now), Some(before)) if !now.mark.is_news_after(before) => None,
            (Some(now), _) => Some(now.text.clone()),
            (None, Some(_)) => Some(NO_PROJECTS.to_string()),
            (None, None) => None,
        }
    }

    /// What the session holds of the projects from now on: what is no news was
    /// not told, so it holds what it held.
    fn projects_mark(&self, told: Option<&Mark>) -> Option<projects::Mark> {
        let now = &self.projects.as_ref()?.mark;
        let before = told.and_then(|told| told.projects.as_ref());
        let held = before.filter(|before| !now.is_news_after(before));
        Some(held.unwrap_or(now).clone())
    }

    /// What a session is told that knows nothing yet.
    #[cfg(test)]
    pub(super) fn whole(&self) -> String {
        let session = AgentSession::Process(AgentId::new());
        self.since(None, session).0.unwrap_or_default()
    }
}

impl Notes {
    fn lines(&self) -> impl Iterator<Item = &str> {
        self.text.lines().filter(|line| !line.trim().is_empty())
    }

    fn mark(&self) -> NotesMark {
        let lines = self.lines().map(|line| {
            let note = note(line);
            LineMark {
                hash: hash(line),
                id: note.added_at.map(|_| note.id),
            }
        });
        NotesMark {
            lines: lines.collect(),
            truncated: self.truncated,
            leaves_out: !self.left_out.is_empty(),
            learns: self.learns,
        }
    }

    /// Even without any note this says how to save the first one.
    fn whole(&self) -> String {
        let warning = if self.truncated {
            "Memory is truncated: only the newest notes that fit are shown. MEMORY.md is too \
             large to send in full; ask the user to prune it before relying on older notes.\n"
        } else {
            ""
        };
        let (left_out, look_again) = if self.left_out.is_empty() {
            let again = "your role or your notes in this chat, read ROLE.md and MEMORY.md again";
            ("", again)
        } else {
            (LEFT_OUT, "your role in this chat, read ROLE.md again")
        };
        let worth_a_note = if self.learns {
            WORTH_A_NOTE_BESIDE_SKILLS
        } else {
            WORTH_A_NOTE
        };
        format!(
            "<troupe-memory>\nThese are your notes as they are now, from MEMORY.md in your home \
             folder. They count until you are told of a change. To remember something new, append \
             one line there as: {SAVE_A_NOTE}. Notes save immediately; never store secrets. \
             {CHANGE_A_NOTE} {worth_a_note} If you ever do not find {look_again}.\n\
             {warning}{left_out}{}\n</troupe-memory>",
            self.text
        )
    }

    /// What was added to the end, what has other words under its id and what was
    /// taken out since `told`; `now` is the mark of these notes. `None` when the
    /// change is another one, or something that is gone has no id to name it by.
    /// Empty when there is nothing to say: a line that is only left out by now is
    /// not named.
    fn change(&self, told: &NotesMark, now: &NotesMark) -> Option<String> {
        if told.truncated || now.truncated || told.learns != now.learns {
            return None;
        }
        let left_out: HashSet<u64> = self.left_out.iter().map(|line| hash(line)).collect();
        let mut kept = 0;
        let mut gone = Vec::new();
        let mut changed = Vec::new();
        for line in &told.lines {
            let there = now.lines.get(kept);
            if there.is_some_and(|now| now.hash == line.hash) {
                kept += 1;
            } else if there.is_some_and(|now| now.id.is_some() && now.id == line.id) {
                changed.push(kept);
                kept += 1;
            } else if !left_out.contains(&line.hash) {
                gone.push(line.id.as_deref()?);
            }
        }
        let has_id = |id: &str| {
            let lines = now.lines.iter();
            lines.filter(|line| line.id.as_deref() == Some(id)).count()
        };
        let mut ids = changed.iter().filter_map(|at| now.lines[*at].id.as_deref());
        // An id that is there twice names neither line.
        if gone.iter().any(|id| has_id(id) > 0) || ids.any(|id| has_id(id) > 1) {
            return None;
        }
        let leaves_out = now.leaves_out && !told.leaves_out;
        if kept == now.lines.len() && changed.is_empty() && gone.is_empty() && !leaves_out {
            return Some(String::new());
        }
        let mut block = "<troupe-memory>\nYour notes in MEMORY.md changed since you were last \
                         told of them. With this change you have them as they are now.\n"
            .to_string();
        if kept < now.lines.len() {
            block.push_str("Added:\n");
            for line in self.lines().skip(kept) {
                block.push_str(line);
                block.push('\n');
            }
        }
        if !changed.is_empty() {
            block.push_str("Changed:\n");
            for (at, line) in self.lines().enumerate() {
                if changed.contains(&at) {
                    block.push_str(line);
                    block.push('\n');
                }
            }
        }
        if !gone.is_empty() {
            block.push_str("Removed, so these no longer count:\n");
            for id in gone {
                block.push_str(&format!("- crew-note:{id}\n"));
            }
        }
        if leaves_out {
            block.push_str(LEFT_OUT);
        }
        block.push_str(&format!(
            "To save a note, append one line there as: {SAVE_A_NOTE}. Never store secrets. \
             {CHANGE_A_NOTE}\n\
             </troupe-memory>"
        ));
        Some(block)
    }
}

/// What the sessions of the members' chats were told, by chat.
#[derive(Default)]
pub(super) struct Told {
    chats: Mutex<HashMap<String, Known>>,
    tellings: AtomicU64,
}

struct Known {
    stage: Stage,
    /// The most context the session had in use since it was told.
    most_used: u64,
}

enum Stage {
    /// The turn with this number is telling it. Nobody knows how that ends.
    Telling(u64),
    Told(Box<Mark>),
}

impl Told {
    /// A turn of `chat` tells what `tell` makes of the mark. That is taken away
    /// until [`Self::end`] gets the answered number.
    fn begin<T>(&self, chat: &str, tell: impl FnOnce(Option<&Mark>) -> T) -> (T, u64) {
        let telling = self.tellings.fetch_add(1, Ordering::Relaxed);
        let mut chats = self.chats.lock();
        let before = chats.remove(chat);
        let most_used = before.as_ref().map_or(0, |known| known.most_used);
        let mark = before.and_then(|known| match known.stage {
            Stage::Told(mark) => Some(mark),
            Stage::Telling(_) => None,
        });
        let stage = Stage::Telling(telling);
        chats.insert(chat.to_string(), Known { stage, most_used });
        (tell(mark.as_deref()), telling)
    }

    /// The turn that took `telling` ended well. Does nothing when the session
    /// lost what it was told meanwhile.
    fn end(&self, chat: &str, telling: u64, mark: Mark) {
        let mut chats = self.chats.lock();
        let known = chats.get_mut(chat);
        let known =
            known.filter(|known| matches!(known.stage, Stage::Telling(now) if now == telling));
        if let Some(known) = known {
            known.stage = Stage::Told(Box::new(mark));
        }
    }

    fn forget(&self, chat: &str) {
        if self.chats.lock().remove(chat).is_some() {
            log::info!(
                "[crew] chat {} may have lost what it was told; its next turn tells it again",
                redact_session_id(chat)
            );
        }
    }

    /// The session has `used` tokens of context in use. Half of what it had
    /// means that it was compacted.
    fn uses(&self, chat: &str, used: u64) {
        let is_compacted = {
            let mut chats = self.chats.lock();
            let Some(known) = chats.get_mut(chat) else {
                return;
            };
            known.most_used = known.most_used.max(used);
            used < known.most_used / 2
        };
        if is_compacted {
            self.forget(chat);
        }
    }
}

/// What one turn tells the session of a member's chat.
pub(crate) struct Telling {
    /// `None` when the session holds everything already.
    pub(crate) text: Option<String>,
    store: Arc<CrewStore>,
    chat: String,
    number: u64,
    mark: Mark,
    /// The teams it suggested whose end it hears of.
    teams: Vec<String>,
}

impl Telling {
    /// The session knew nothing, so it is told everything.
    pub(crate) const fn is_whole(&self) -> bool {
        self.mark.turns == 1
    }

    /// The turn is over and ended by itself, so the session has it.
    pub(crate) fn told(self) {
        self.store.team_news_heard(&self.teams);
        self.store.told.end(&self.chat, self.number, self.mark);
    }
}

impl CrewStore {
    /// What the turn `admitted`, for which its chat is claimed, tells `session`.
    /// One that `is_command` may be one that compacts or clears the session, so
    /// the next turn tells everything. With `from_phone` the user wrote it there.
    /// `None` when the chat is no longer the member's.
    pub(crate) async fn tell(
        self: &Arc<Self>,
        admitted: AdmittedTurn,
        session: AgentSession,
        is_command: bool,
        from_phone: Option<&FromPhone>,
    ) -> Option<Telling> {
        let chat = admitted.chat.clone();
        let member = admitted.member.as_str();
        tokio::join!(self.see_folders_of(member), self.see_projects_of(member));
        let store = Arc::clone(self);
        let read = tokio::task::spawn_blocking(move || {
            (store.role_block(&admitted), store.team_news(&admitted))
        });
        let (briefing, team_news) = read.await.unwrap_or_else(|error| {
            log::warn!("[crew] the role read of a member turn did not finish: {error}");
            (None, None)
        });
        let Some(briefing) = briefing else {
            self.told.forget(&chat);
            return None;
        };
        if briefing.folders.is_some() {
            // Nobody waits for that.
            let store = Arc::clone(self);
            tokio::task::spawn_blocking(move || store.announce_folders());
        }
        let ((mut text, mut mark), number) =
            self.told.begin(&chat, |told| briefing.since(told, session));
        if let Some(text) = &text {
            log::info!(
                "[crew] a turn of chat {} tells {} its role, notes, skills, place or projects ({} bytes, turn {} \
                 since everything was told)",
                redact_session_id(&chat),
                briefing.member,
                text.len(),
                mark.turns
            );
        }
        if let Some(from) = from_phone {
            let block = from.block(mark.phone);
            text = Some(text.map_or(block.clone(), |text| format!("{text}\n{block}")));
            mark.phone = true;
        }
        let mut teams = Vec::new();
        if let Some(news) = team_news {
            let block = news.text;
            text = Some(text.map_or(block.clone(), |text| format!("{text}\n{block}")));
            teams = news.teams;
        }
        if is_command {
            self.told.forget(&chat);
        }
        Some(Telling {
            teams,
            text,
            store: Arc::clone(self),
            chat,
            number,
            mark,
        })
    }
}

/// The session of `chat` may not hold any more what it was told.
pub(crate) fn forget(chat: &str) {
    if let Some(crew) = super::installed() {
        crew.told.forget(chat);
    }
}

/// Follows what the agent of `chat` reports, for a compaction in it.
pub(crate) fn hears(chat: &str, event: &AcpEvent) {
    let payload = &event.payload;
    match event.type_ {
        events::EVENT_TOOL_CALL if is_compaction(&payload["toolCall"]) => forget(chat),
        events::EVENT_SESSION_INFO_UPDATE if payload.get("compaction").is_some() => forget(chat),
        events::EVENT_USAGE_UPDATE => {
            if let (Some(crew), Some(used)) = (super::installed(), payload["used"].as_u64()) {
                crew.told.uses(chat, used);
            }
        }
        _ => {}
    }
}

/// Whether `call` stands for a compaction. An adapter sends it to a client that
/// does not take the protocol's own update for that, as this host does not.
pub(super) fn is_compaction(call: &Value) -> bool {
    call["kind"] == "think" && call["title"] == "Compact conversation"
}

#[cfg(test)]
#[path = "told_tests.rs"]
mod tests;
