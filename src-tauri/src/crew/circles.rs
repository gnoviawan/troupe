//! A member that goes in circles: the same tool with the same input and the
//! same answer, again and again in one turn. After [`TOLD_AT`] the host tells it so,
//! when its AI hears something in the middle of a turn. Then the host stops that turn
//! (`rooms::engine::in_circles`), and it ends with a reason of its own
//! ([`WENT_IN_CIRCLES`]).
//!
//! Every step of a member passes here. Of each the host keeps a fingerprint,
//! in memory and for as long as the turn goes on; nothing a step says is kept
//! or logged. In doubt a step counts as another one.
//!
//! A step that failed counts, whatever it was. One that worked counts only when
//! it looked at something and says what it saw ([`LOOKS`]): the next page, one
//! more row or a message sent answer "ok" each time, and that is good work. And
//! it takes more of those ([`WORKED_STEPS`]): who looks whether something is
//! ready does the same step too.
//!
//! A command that worked counts only when it is known in which folder: ten times
//! `git pull` in ten folders may print the same. Codex and OpenCode tell it with
//! each command. Claude tells none, and works in one shell where a `cd` is a step
//! or a part of the command. Cursor tells none, so what counts of its commands is
//! what ended with another exit code than zero. It never says that a step failed,
//! so that takes [`WORKED_STEPS`].
//!
//! An AI that does not tell the input of its steps is never stopped, and one that
//! does not tell their answers only when they fail:
//!
//! - Claude, Codex, Cursor and OpenCode tell both. The answer of a command comes
//!   from Claude and Codex in pieces, as `_meta.terminal_output_delta`.
//! - Codex tells no input of a command that only reads, lists or searches files,
//!   and Gemini tells none at all.
//! - What some of them put in that is new each time is left out: the id of the
//!   call (Codex), the id of a terminal, and what OpenCode notes of a command
//!   ([`NEW_EACH_TIME`]).

use std::collections::HashMap;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use super::rooms::works::is_hosts_own;
use crate::acp::events;
use crate::acp::provider_errors::WENT_IN_CIRCLES;
use crate::web::sink::AcpEvent;

/// So many times in a row the same step may come before the member is told.
pub(crate) const TOLD_AT: u32 = 3;
/// So many times in a row a step may fail in the same way. Then the turn ends.
pub(crate) const FAILED_STEPS: u32 = 5;
/// And so many times it may work and give the same answer.
pub(crate) const WORKED_STEPS: u32 = 10;
/// A step that takes longer waits for something.
const LONGEST_STEP: Duration = Duration::from_secs(10);
/// Steps followed at once in one chat. An AI that never tells the end of its
/// steps is not followed.
const MAX_OPEN: usize = 100;
/// Notes of OpenCode beside the answer of a command, in `rawOutput.metadata`.
const NEW_EACH_TIME: [&str; 6] = [
    "shellID",
    "pid",
    "callID",
    "sessionID",
    "jobID",
    "outputPath",
];
/// The kinds of steps that look at something and say what they saw. A command
/// may do more than that, but one that prints nothing never counts.
const LOOKS: [&str; 4] = ["read", "search", "fetch", "execute"];
/// Fields whose words are no answer by themselves.
const SAYS_NOTHING: [&str; 3] = ["type", "status", "mimeType"];
/// How a command ended. A zero says that nothing went wrong, and no more.
const EXIT_CODE: [&str; 2] = ["exit_code", "exitCode"];
/// The folder of a command, in its input.
const FOLDER: [&str; 2] = ["cwd", "workdir"];
/// How OpenCode writes that a command printed nothing.
const PRINTED_NOTHING: &str = "(no output";

type Fingerprint = [u8; 32];

/// What the host does about the same step again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Again {
    /// It came [`TOLD_AT`] times in a row: the member is told.
    Tell,
    /// It came so many times in a row, which is too often: the turn ends.
    Stop(u32),
}

/// How many times the member did the same step, when `end`, the payload of
/// `acp:prompt_complete`, is of a turn that the host stopped for this.
pub(crate) fn ended_so(end: &Value) -> Option<u32> {
    let error = &end["error"];
    let times = error["times"]
        .as_u64()
        .filter(|_| error["providerCode"] == WENT_IN_CIRCLES)?;
    u32::try_from(times).ok()
}

/// The steps of the members' running turns.
#[derive(Default)]
pub(crate) struct Circles {
    chats: Mutex<HashMap<String, Chat>>,
}

#[derive(Default)]
struct Chat {
    /// The steps that go on, by the id of the call.
    open: HashMap<String, Step>,
    /// The step that ended last, and how many times in a row.
    last: Option<(Fingerprint, u32)>,
    /// A command of the member was left running.
    has_command: bool,
}

struct Step {
    began: Instant,
    kind: String,
    title: Option<Fingerprint>,
    /// `None` while the AI told none.
    input: Option<Fingerprint>,
    /// The files and folders it is about. Cursor tells the folder of a search
    /// only there.
    places: Option<Fingerprint>,
    /// What a command printed, in the pieces it came in.
    printed: Sha256,
    has_printed: bool,
    /// Another one went on at the same time.
    is_beside: bool,
    /// It is a tool of the host itself.
    is_hosts: bool,
    /// In which folder a command runs. An app's tool has none, also when the AI
    /// says that it is a command, as Codex does.
    has_folder: bool,
}

/// What one event says of a step.
struct Heard<'a> {
    tool: &'a Value,
    title: Option<Fingerprint>,
    input: Option<Fingerprint>,
    places: Option<Fingerprint>,
    end: Option<End>,
}

/// The end of a step, with the fingerprint of its answer when it told one.
struct End {
    has_failed: bool,
    /// It is a command that ended with another exit code than zero.
    went_wrong: bool,
    answer: Option<Fingerprint>,
}

impl Circles {
    /// Hears `event` of `chat`. Answers what to do about it, once, when the turn
    /// there did the same step again and again. Asks `is_members` only about a
    /// tool's event, and `has_helper` only at the end of a step.
    pub(crate) fn hears(
        &self,
        chat: &str,
        event: &AcpEvent,
        is_members: impl FnOnce() -> bool,
        has_helper: impl FnOnce() -> bool,
    ) -> Option<Again> {
        let (tool, begins) = match event.type_ {
            events::EVENT_TOOL_CALL => (&event.payload["toolCall"], true),
            events::EVENT_TOOL_CALL_UPDATE => (&event.payload["update"], false),
            events::EVENT_BACKGROUND_COMMANDS => {
                let commands = event.payload["commands"].as_array();
                let runs =
                    commands.is_some_and(|all| all.iter().any(|one| one["state"] == "running"));
                if runs && is_members() {
                    let mut chats = self.chats.lock();
                    let chat = chats.entry(chat.to_string()).or_default();
                    (chat.has_command, chat.last) = (true, None);
                } else if let Some(chat) = self.chats.lock().get_mut(chat).filter(|_| !runs) {
                    chat.has_command = false;
                }
                return None;
            }
            events::EVENT_PROMPT_COMPLETE => {
                let mut chats = self.chats.lock();
                if let Some(of) = chats.get_mut(chat) {
                    (of.open, of.last) = (HashMap::new(), None);
                    if !of.has_command {
                        chats.remove(chat);
                    }
                }
                return None;
            }
            events::EVENT_SESSION_CLOSED => {
                self.chats.lock().remove(chat);
                return None;
            }
            _ => return None,
        };
        if !is_members() {
            return None;
        }
        self.hears_tool(chat, tool, begins, Instant::now(), has_helper)
    }

    /// The next step of `chat` is the first of its kind: the person or a
    /// sub-agent told it something in the middle of its turn.
    pub(crate) fn begins_anew(&self, chat: &str) {
        if let Some(chat) = self.chats.lock().get_mut(chat) {
            chat.last = None;
        }
    }

    fn hears_tool(
        &self,
        chat: &str,
        tool: &Value,
        begins: bool,
        now: Instant,
        has_helper: impl FnOnce() -> bool,
    ) -> Option<Again> {
        // A sub-agent did it, so one works.
        if tool["_meta"]["claudeCode"]["parentToolUseId"].is_string() {
            self.begins_anew(chat);
            return None;
        }
        let id = tool["toolCallId"].as_str()?;
        // Before the lock: an answer can be a whole page.
        let heard = Heard::of(tool, id);
        let has_helper = heard.end.is_some() && has_helper();
        let mut chats = self.chats.lock();
        if begins {
            chats.entry(chat.to_string()).or_default().begins(id, now);
        }
        chats.get_mut(chat)?.hears(id, heard, now, has_helper)
    }
}

impl Chat {
    fn begins(&mut self, id: &str, now: Instant) {
        if self.open.contains_key(id) {
            return;
        }
        if self.open.len() >= MAX_OPEN {
            self.open.clear();
            self.last = None;
        }
        let is_beside = !self.open.is_empty();
        self.open
            .values_mut()
            .for_each(|step| step.is_beside = true);
        self.open
            .insert(id.to_string(), Step::begin(now, is_beside));
    }

    /// Answers what to do about the step that `heard` ends, when it was the same
    /// as the ones before it.
    fn hears(
        &mut self,
        id: &str,
        heard: Heard<'_>,
        now: Instant,
        has_helper: bool,
    ) -> Option<Again> {
        // What an AI adds to a step that ended is nothing new.
        let end = self.open.get_mut(id)?.hears(heard)?;
        let step = self.open.remove(id);
        let is_waiting = has_helper || self.has_command;
        let step = step
            .filter(|step| !is_waiting && !step.is_beside && !step.is_hosts)
            .filter(|step| now.saturating_duration_since(step.began) <= LONGEST_STEP);
        let Some(print) = step.and_then(|step| step.print(&end)) else {
            self.last = None;
            return None;
        };
        let times = match self.last {
            Some((last, times)) if last == print => times + 1,
            _ => 1,
        };
        let most = if end.has_failed {
            FAILED_STEPS
        } else {
            WORKED_STEPS
        };
        self.last = (times < most).then_some((print, times));
        match times {
            times if times >= most => Some(Again::Stop(times)),
            TOLD_AT => Some(Again::Tell),
            _ => None,
        }
    }
}

impl Step {
    fn begin(began: Instant, is_beside: bool) -> Self {
        Self {
            began,
            // A call says no kind when it is none of the known ones.
            kind: "other".to_string(),
            title: None,
            input: None,
            places: None,
            printed: Sha256::new(),
            has_printed: false,
            is_beside,
            is_hosts: false,
            has_folder: false,
        }
    }

    fn hears(&mut self, heard: Heard<'_>) -> Option<End> {
        let Heard {
            tool,
            title,
            input,
            places,
            end,
        } = heard;
        if let Some(kind) = tool["kind"].as_str() {
            self.kind = kind.to_string();
        }
        self.is_hosts |= is_hosts_own(tool, &self.kind);
        let mut folders = FOLDER.iter().map(|name| &tool["rawInput"][*name]);
        self.has_folder |= tool["_meta"]["claudeCode"].is_object()
            || folders.any(|folder| folder.as_str().is_some_and(|folder| !folder.is_empty()));
        self.title = title.or(self.title);
        self.input = input.or(self.input);
        self.places = places.or(self.places);
        for key in ["terminal_output_delta", "terminal_output"] {
            let printed = tool["_meta"][key]["data"].as_str();
            if let Some(printed) = printed {
                self.printed.update(printed.as_bytes());
                self.has_printed |= !printed.trim().is_empty();
            }
        }
        end
    }

    /// `None` when the step does not count, see the module.
    fn print(self, end: &End) -> Option<Fingerprint> {
        let input = self.input?;
        let has_answer = end.answer.is_some() || self.has_printed;
        let is_placed = self.kind != "execute" || self.has_folder || end.went_wrong;
        let looks = is_placed && LOOKS.contains(&self.kind.as_str());
        if !end.has_failed && !(looks && has_answer) {
            return None;
        }
        let mut all = Sha256::new();
        all.update(self.kind.as_bytes());
        all.update([0, u8::from(end.has_failed)]);
        all.update(input);
        all.update(self.printed.finalize());
        for part in [self.title, self.places, end.answer] {
            all.update([u8::from(part.is_some())]);
            all.update(part.unwrap_or_default());
        }
        Some(all.finalize().into())
    }
}

impl<'a> Heard<'a> {
    fn of(tool: &'a Value, id: &str) -> Self {
        let has_failed = match tool["status"].as_str() {
            Some("completed") => Some(false),
            Some("failed") => Some(true),
            _ => None,
        };
        let exit = &tool["_meta"]["terminal_exit"]["exit_code"];
        let exit = if *exit == 0 { &Value::Null } else { exit };
        let output = &tool["rawOutput"];
        let codes = EXIT_CODE.iter().map(|name| &output[*name]);
        let went_wrong = codes
            .chain([exit])
            .any(|code| code.is_number() && *code != 0);
        let notes = output["metadata"].as_object();
        Self {
            tool,
            title: Marks::of(&[&tool["title"]], id, None),
            input: Marks::of(&[&tool["rawInput"]], id, None),
            places: Marks::of(&[&tool["locations"]], id, None),
            end: has_failed.map(|has_failed| End {
                has_failed,
                went_wrong,
                answer: Marks::of(&[output, &tool["content"], exit], id, notes),
            }),
        }
    }
}

/// Takes the fingerprint of what an AI told.
struct Marks<'a> {
    /// The call's own id, which some AIs repeat in its input or its answer.
    id: &'a str,
    /// Fields that may have some of [`NEW_EACH_TIME`], and are no answer.
    notes: Option<&'a Map<String, Value>>,
    all: Sha256,
}

impl<'a> Marks<'a> {
    /// `None` when `values` say nothing: no words, and no number but the zero of
    /// a command that ended well.
    fn of(
        values: &[&Value],
        id: &'a str,
        notes: Option<&'a Map<String, Value>>,
    ) -> Option<Fingerprint> {
        let mut marks = Self {
            id,
            notes,
            all: Sha256::new(),
        };
        let mut says = false;
        for value in values {
            says |= marks.take(value);
        }
        says.then(|| marks.all.finalize().into())
    }

    /// Answers whether `value` says something.
    fn take(&mut self, value: &Value) -> bool {
        match value {
            Value::Null => self.mark("-", ""),
            Value::Bool(is) => self.mark("b", if *is { "1" } else { "0" }),
            Value::Number(number) => {
                self.mark("n", &number.to_string());
                return true;
            }
            Value::String(text) => {
                if text != self.id {
                    self.mark("s", text);
                    let text = text.trim();
                    return !text.is_empty() && !text.starts_with(PRINTED_NOTHING);
                }
            }
            Value::Array(values) => {
                self.mark("[", &values.len().to_string());
                return values.iter().fold(false, |says, one| self.take(one) | says);
            }
            Value::Object(fields) => return self.take_fields(fields),
        }
        false
    }

    fn take_fields(&mut self, fields: &Map<String, Value>) -> bool {
        let is_notes = self.notes.is_some_and(|notes| std::ptr::eq(notes, fields));
        let is_new = |name: &str| {
            // The terminal is another one each time. What it shows is not told.
            name == "terminalId" || (is_notes && NEW_EACH_TIME.contains(&name))
        };
        let mut says = false;
        self.mark("{", "");
        for (name, value) in fields.iter().filter(|(name, _)| !is_new(name)) {
            self.mark("k", name);
            let name = name.as_str();
            let says_nothing =
                SAYS_NOTHING.contains(&name) || (EXIT_CODE.contains(&name) && *value == 0);
            says |= self.take(value) && !says_nothing;
        }
        self.mark("}", "");
        says && !is_notes
    }

    fn mark(&mut self, what: &str, text: &str) {
        self.all.update(what.as_bytes());
        self.all.update((text.len() as u64).to_le_bytes());
        self.all.update(text.as_bytes());
    }
}

#[cfg(test)]
#[path = "circles_tests.rs"]
mod tests;
