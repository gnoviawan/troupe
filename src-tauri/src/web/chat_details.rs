//! What each chat asks and does, for a list that shows more than a dot: the
//! `chat_details` watch, beside [`crate::web::chat_activity`].
//!
//! The relay keeps a few facts per chat from the events it numbers ([`Facts`]),
//! folded in the order of their numbers, under the lock that gives them out.
//! Everything a watcher sees is derived from them only while someone watches:
//! `ask` from the relay's tickets, `step`, `failure` and `last` from the
//! facts. Text that can hold a credential (a command, a title, a message) is
//! masked like the titles the host stores, always before it is cut.
//!
//! [`Shown`] is the view every watcher holds. A new watcher starts from it,
//! not from the facts, so a change that is still on its way reaches the old
//! and the new watchers alike. With nobody watching there is no view, and an
//! event costs one look at the facts.
//!
//! Lock order: the view before the facts. The facts are a leaf: nothing is
//! called while they are locked.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;
use std::sync::LazyLock;

use parking_lot::Mutex;
use regex::Regex;
use serde_json::{Map, Value};
use troupe_protocol::ws::{
    ChatAsk, ChatAskKind, ChatAskOption, ChatDetails, ChatFailure, ChatLastLine, ChatStep,
};

use crate::acp::manager::stderr_ring::redact_line;
use crate::acp::session_persistence::{
    changes_files, file_change_paths, is_file_change_kind, is_plan_tool, is_subagent_chunk,
};
use crate::web::store::unix_ms;
use crate::worktree::worktree_path_key;

/// Longest `ask.text` (characters).
pub const MAX_ASK_CHARS: usize = 2_000;
/// Longest `step.text`, `failure.text` and option name (characters).
pub const MAX_LINE_CHARS: usize = 200;
/// Longest `last.text` (characters).
pub const MAX_LAST_CHARS: usize = 140;
/// Most bytes of one text that are masked, far past every cut above.
const MAX_RAW_BYTES: usize = 16 * 1024;
/// Most bytes kept of a title, an error and the first line of a message.
const MAX_FACT_BYTES: usize = 2 * 1024;
/// Most running tool calls remembered of one chat.
const MAX_CALLS: usize = 32;
/// Most changed files counted in one turn.
const MAX_FILES: usize = 10_000;
/// Where the input of a tool can hold its command.
const COMMAND_KEYS: [&str; 4] = ["command", "cmd", "script", "commandLine"];
/// What agents send along with a command that changes neither what runs nor
/// what it may touch. Every key that is not here makes an ask `cut`.
const HARMLESS_KEYS: [&str; 7] = [
    "description",
    "command_description",
    "timeout",
    "timeout_ms",
    "timeout_secs",
    "run_in_background",
    "background",
];

/// What an event asks of the watchers' view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Touch {
    /// Nothing a watcher sees changed.
    Nothing,
    /// The view may have changed: tell the watchers within the pace.
    Soon,
    /// What the chat waits for may have changed: look at once.
    Now,
}

/// What a chat's details are derived from besides its [`Facts`].
#[derive(Debug, Default)]
pub struct DetailInputs {
    /// The chat works ([`crate::web::chat_activity::ChatActivity::busy`]).
    pub busy: bool,
    /// The requests that wait: kind, when each was raised, its payload.
    pub waiting: Vec<(ChatAskKind, u64, Value)>,
    /// The folder the chat works in, when a permission waits and it is known.
    pub folder: Option<String>,
}

#[derive(Debug, Clone)]
struct RunningCall {
    id: String,
    title: String,
    tool: Option<String>,
    since: u64,
    /// A subagent's own call or a plan write: the chat has no row for it.
    hidden: bool,
    files: Vec<u64>,
}

/// The first line of a message that says something.
#[derive(Debug, Default)]
struct FirstLine {
    text: String,
    complete: bool,
}

impl FirstLine {
    fn push(&mut self, chunk: &str) {
        for piece in chunk.split_inclusive('\n') {
            if self.complete {
                return;
            }
            let piece = if self.text.is_empty() {
                piece.trim_start()
            } else {
                piece
            };
            self.text.push_str(piece);
            if self.text.len() > MAX_FACT_BYTES {
                // The rest of the line can be half a credential: no later
                // chunk may start it anew.
                self.text = clip(&self.text, MAX_FACT_BYTES);
                self.complete = true;
            } else if piece.ends_with('\n') {
                self.complete = self.says_something();
                if !self.complete {
                    self.text.clear();
                }
            }
        }
    }

    /// Not a blank line, a rule or the opening of a code block.
    fn says_something(&self) -> bool {
        self.text.contains(char::is_alphanumeric) && !self.text.trim_start().starts_with("```")
    }
}

/// How the newest turn of a chat stands.
#[derive(Debug, Default)]
enum Turn {
    #[default]
    Open,
    Finished,
    /// A person stopped it.
    Stopped,
    Failed(ChatFailure),
}

/// What the relay remembers of one chat, from its first prompt until it
/// closes. Titles and text are raw here and masked when derived.
#[derive(Debug, Default)]
struct Facts {
    agent_id: Option<String>,
    turn: Turn,
    /// Oldest first.
    calls: Vec<RunningCall>,
    plan: Option<(String, u64)>,
    message: FirstLine,
    /// The ACP `messageId` of `message`.
    message_id: Option<String>,
    /// The next chunk begins another message.
    message_over: bool,
    /// Hashes of the paths changed since the turn began.
    files: HashSet<u64>,
}

impl Facts {
    fn start_turn(&mut self, agent_id: Option<String>) {
        *self = Self {
            agent_id: agent_id.or_else(|| self.agent_id.take()),
            ..Self::default()
        };
    }

    fn end_turn(&mut self, payload: &Value) {
        self.stop_work();
        self.turn = match text(payload, "stopReason") {
            Some("cancelled") => Turn::Stopped,
            Some(reason @ ("error" | "timeout" | "crashed")) => {
                Turn::Failed(failure(reason, payload))
            }
            _ => Turn::Finished,
        };
    }

    /// Whether `payload` comes from the agent that runs the chat.
    fn is_owner(&self, payload: &Value) -> bool {
        match (self.agent_id.as_deref(), text(payload, "agentId")) {
            (Some(owner), Some(agent_id)) => owner == agent_id,
            _ => true,
        }
    }

    fn stop_work(&mut self) {
        self.calls.clear();
        self.plan = None;
        self.message_over = true;
    }

    fn message_chunk(&mut self, payload: &Value) {
        if is_subagent_chunk(payload) {
            return;
        }
        if text(payload, "role") != Some("agent") {
            self.message_over = true;
            return;
        }
        let chunk = payload.pointer("/content/text").and_then(Value::as_str);
        let Some(chunk) = chunk.filter(|chunk| !chunk.is_empty()) else {
            return;
        };
        let id = text(payload, "messageId");
        if self.message_over || (id.is_some() && id != self.message_id.as_deref()) {
            self.message = FirstLine::default();
            self.message_over = false;
        }
        if self.message_id.as_deref() != id {
            self.message_id = id.map(str::to_string);
        }
        self.message.push(chunk);
    }

    /// A `tool_call`. Returns whether the step may be another one now.
    fn call_started(&mut self, tool: &Map<String, Value>, now: u64) -> bool {
        let field = |name: &str| tool.get(name).and_then(Value::as_str);
        let Some(id) = field("toolCallId") else {
            return false;
        };
        let of_subagent = tool
            .get("_meta")
            .and_then(|meta| meta.pointer("/claudeCode/parentToolUseId"))
            .and_then(Value::as_str)
            .is_some_and(|parent| !parent.is_empty());
        if !of_subagent {
            self.message_over = true;
        }
        self.calls.retain(|call| call.id != id);
        if self.calls.len() == MAX_CALLS {
            self.calls.remove(0);
        }
        let hidden = of_subagent || is_plan_tool(tool);
        self.calls.push(RunningCall {
            id: id.to_string(),
            title: String::new(),
            tool: None,
            since: now,
            hidden,
            files: Vec::new(),
        });
        self.call_changed("tool_call", tool);
        !hidden
    }

    /// The fields of a `tool_call` or `tool_call_update` for a call that
    /// runs. Returns whether the step may be another one now.
    fn call_changed(&mut self, type_: &str, tool: &Map<String, Value>) -> bool {
        let field = |name: &str| tool.get(name).and_then(Value::as_str);
        let Some(at) = self
            .calls
            .iter()
            .position(|call| Some(call.id.as_str()) == field("toolCallId"))
        else {
            return false;
        };
        let call = &mut self.calls[at];
        let mut changed = false;
        if let Some(title) = field("title").map(|title| clip(title.trim(), MAX_FACT_BYTES)) {
            if !title.is_empty() && title != call.title {
                call.title = title;
                changed = true;
            }
        }
        if let Some(kind) = field("kind").filter(|kind| call.tool.as_deref() != Some(*kind)) {
            call.tool = Some(kind.to_string());
            changed = true;
        }
        // An update may leave out the kind its call has.
        if changes_files(type_, tool) || is_file_change_kind(call.tool.as_deref()) {
            for path in file_change_paths(tool) {
                let path = hash(path);
                if !call.files.contains(&path) {
                    call.files.push(path);
                }
            }
        }
        let hidden = call.hidden;
        if let Some(ended @ ("completed" | "failed")) = field("status") {
            let call = self.calls.remove(at);
            if ended == "completed" {
                let room = MAX_FILES.saturating_sub(self.files.len());
                self.files.extend(call.files.into_iter().take(room));
            }
            changed = true;
        }
        changed && !hidden
    }

    fn plan_changed(&mut self, payload: &Value, now: u64) -> bool {
        let active = payload
            .pointer("/plan/entries")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .find(|entry| text(entry, "status") == Some("in_progress"))
            .and_then(|entry| text(entry, "content"))
            .map(|step| clip(step.trim(), MAX_FACT_BYTES))
            .filter(|step| !step.is_empty());
        if active.as_ref() == self.plan.as_ref().map(|(step, _)| step) {
            return false;
        }
        self.plan = active.map(|step| (step, now));
        true
    }

    /// The agent exited or closed the chat. Only a turn that failed is still
    /// news then, and not after somebody closed the chat. Returns whether the
    /// facts may go.
    fn closed(&mut self, payload: &Value) -> bool {
        if !self.is_owner(payload) {
            return false;
        }
        let exited = matches!(text(payload, "reason"), Some("reaped" | "crashed"));
        self.stop_work();
        self.message = FirstLine::default();
        self.files.clear();
        !(exited && matches!(self.turn, Turn::Failed(_)))
    }

    /// The details but `ask`, their texts neither masked nor cut.
    fn raw_details(&self, busy: bool) -> ChatDetails {
        ChatDetails {
            ask: None,
            step: self.step().filter(|_| busy),
            failure: match &self.turn {
                Turn::Failed(failure) => Some(failure.clone()),
                _ => None,
            },
            last: self
                .last()
                .filter(|_| !busy && matches!(self.turn, Turn::Finished)),
        }
    }

    fn step(&self) -> Option<ChatStep> {
        let call = self
            .calls
            .iter()
            .rev()
            .find(|call| !call.hidden && !call.title.is_empty());
        if let Some(call) = call {
            return Some(ChatStep {
                text: call.title.clone(),
                tool: call.tool.clone(),
                since: call.since,
            });
        }
        self.plan.as_ref().map(|(step, since)| ChatStep {
            text: step.clone(),
            tool: None,
            since: *since,
        })
    }

    fn last(&self) -> Option<ChatLastLine> {
        self.message.says_something().then(|| ChatLastLine {
            text: self.message.text.clone(),
            files: self.files.len() as u64,
        })
    }
}

/// The view every watcher holds, kept only while someone watches.
#[derive(Default)]
struct Shown {
    watched: bool,
    /// Rises with every new watcher.
    generation: u64,
    chats: HashMap<String, ChatDetails>,
    /// The chats whose change waits for the pace.
    changed: HashSet<String>,
}

impl Shown {
    fn show(&mut self, session_id: &str, details: ChatDetails) {
        if details == ChatDetails::default() {
            self.chats.remove(session_id);
        } else {
            self.chats.insert(session_id.to_string(), details);
        }
    }

    fn of(&self, session_id: &str) -> ChatDetails {
        self.chats.get(session_id).cloned().unwrap_or_default()
    }
}

#[derive(Default)]
struct Known {
    chats: HashMap<String, Facts>,
    /// The deleted chats. Their agents can still run and hold requests, which
    /// must not bring them back.
    deleted: HashSet<String>,
}

/// The details of every chat of one host.
#[derive(Default)]
pub struct ChatDetailsTable {
    shown: Mutex<Shown>,
    known: Mutex<Known>,
}

impl ChatDetailsTable {
    /// Fold the session event `type_` into the facts of `session_id`. Call in
    /// the order of the events' numbers: a chunk that comes late would be lost
    /// or land in the wrong place. Only a prompt or work outside a turn makes
    /// a chat known.
    pub fn observe(&self, session_id: &str, type_: &str, payload: &Value) -> Touch {
        let begins = match type_ {
            "user_prompt" => true,
            "agent_working" => payload["working"] == true,
            "message_chunk" | "user_steer" | "tool_call" | "tool_call_update" | "plan_update"
            | "prompt_complete" | "session_closed" => false,
            "permission_request"
            | "permission_resolved"
            | "question_request"
            | "question_cancelled"
            | "elicitation_request"
            | "elicitation_cancelled"
            | "mcp_install_request"
            | "mcp_install_resolved" => return Touch::Now,
            _ => return Touch::Nothing,
        };
        // Both release the requests of the chat, whatever the facts say.
        let ends = matches!(type_, "prompt_complete" | "session_closed");
        let otherwise = if ends { Touch::Now } else { Touch::Nothing };
        let mut known = self.known.lock();
        if begins && !known.deleted.contains(session_id) {
            known.chats.entry(session_id.to_string()).or_default();
        }
        let Some(facts) = known.chats.get_mut(session_id) else {
            return otherwise;
        };
        let agent_id = || text(payload, "agentId").map(str::to_string);
        let tool = |key: &str| payload.get(key).and_then(Value::as_object);
        let changed = match type_ {
            "message_chunk" => {
                facts.message_chunk(payload);
                false
            }
            // The agent answers the steer in a new message of the same turn.
            "user_steer" => {
                facts.message_over = true;
                false
            }
            "tool_call" => tool("toolCall").is_some_and(|tool| facts.call_started(tool, unix_ms())),
            "tool_call_update" => {
                tool("update").is_some_and(|update| facts.call_changed(type_, update))
            }
            "plan_update" => facts.plan_changed(payload, unix_ms()),
            "user_prompt" => {
                facts.start_turn(agent_id());
                true
            }
            "agent_working" => {
                if begins {
                    facts.agent_id = agent_id().or_else(|| facts.agent_id.take());
                } else if facts.is_owner(payload) {
                    facts.calls.clear();
                }
                true
            }
            "prompt_complete" => {
                if facts.is_owner(payload) {
                    facts.end_turn(payload);
                }
                true
            }
            _ => {
                if facts.closed(payload) {
                    known.chats.remove(session_id);
                }
                true
            }
        };
        if changed && !ends {
            Touch::Soon
        } else {
            otherwise
        }
    }

    /// Drop a deleted session for good.
    pub fn forget(&self, session_id: &str) {
        let mut known = self.known.lock();
        known.chats.remove(session_id);
        known.deleted.insert(session_id.to_string());
    }

    fn derive(&self, session_id: &str, inputs: DetailInputs) -> ChatDetails {
        let count = inputs.waiting.len() as u64;
        let oldest = inputs.waiting.iter().min_by_key(|(_, since, _)| *since);
        let asked_call = oldest
            .and_then(|(_, _, request)| request.pointer("/toolCall/toolCallId"))
            .and_then(Value::as_str);
        let mut call = None;
        let mut details = ChatDetails::default();
        // Every publish waits for the facts, so they are only copied here and
        // masked after the lock.
        {
            let known = self.known.lock();
            if known.deleted.contains(session_id) {
                return details;
            }
            if let Some(facts) = known.chats.get(session_id) {
                call = facts
                    .calls
                    .iter()
                    .find(|call| Some(call.id.as_str()) == asked_call)
                    .cloned();
                details = facts.raw_details(inputs.busy);
            }
        }
        details.ask = oldest.map(|(kind, since, request)| {
            let folder = inputs.folder.as_deref();
            ask(*kind, *since, request, count, call.as_ref(), folder)
        });
        if let Some(step) = &mut details.step {
            step.text = one_line(&step.text, MAX_LINE_CHARS);
        }
        if let Some(failure) = &mut details.failure {
            failure.text = one_line(&failure.text, MAX_LINE_CHARS);
        }
        if let Some(last) = &mut details.last {
            last.text = one_line(&last.text, MAX_LAST_CHARS);
        }
        details
    }

    /// The view for a new watcher. The first one derives it; `needing_you`
    /// names the chats that wait for the user, known here or not.
    pub fn watch(
        &self,
        needing_you: impl FnOnce() -> Vec<String>,
        inputs: impl Fn(&str) -> DetailInputs,
    ) -> BTreeMap<String, ChatDetails> {
        let mut shown = self.shown.lock();
        shown.generation += 1;
        if !shown.watched {
            shown.watched = true;
            let mut sessions: HashSet<String> = self.known.lock().chats.keys().cloned().collect();
            sessions.extend(needing_you());
            for session_id in sessions {
                let details = self.derive(&session_id, inputs(&session_id));
                shown.show(&session_id, details);
            }
        }
        let chats = &shown.chats;
        chats
            .iter()
            .map(|(id, details)| (id.clone(), details.clone()))
            .collect()
    }

    /// The generation of the view, or `None` when nobody watches.
    #[must_use]
    pub fn watched(&self) -> Option<u64> {
        let shown = self.shown.lock();
        shown.watched.then_some(shown.generation)
    }

    /// The last watcher left: drop the view, unless one came after
    /// `generation` was read. Returns whether the view is gone.
    pub fn unwatch(&self, generation: u64) -> bool {
        let mut shown = self.shown.lock();
        if shown.watched && shown.generation != generation {
            return false;
        }
        *shown = Shown {
            generation: shown.generation,
            ..Shown::default()
        };
        true
    }

    /// Look at `session_id` at once. [`Touch::Now`]: what it asks changed, and
    /// the view with it. [`Touch::Soon`]: something else did, and waits for
    /// the pace.
    pub fn look(&self, session_id: &str, inputs: impl FnOnce() -> DetailInputs) -> Touch {
        let mut shown = self.shown.lock();
        if !shown.watched {
            return Touch::Nothing;
        }
        let details = self.derive(session_id, inputs());
        let before = shown.chats.get(session_id);
        if before.and_then(|before| before.ask.as_ref()) != details.ask.as_ref() {
            shown.changed.remove(session_id);
            shown.show(session_id, details);
            return Touch::Now;
        }
        if before.map_or(details == ChatDetails::default(), |before| {
            *before == details
        }) {
            return Touch::Nothing;
        }
        shown.changed.insert(session_id.to_string());
        Touch::Soon
    }

    /// `session_id` changed, but not in what it asks.
    pub fn mark(&self, session_id: &str) {
        let mut shown = self.shown.lock();
        if shown.watched {
            shown.changed.insert(session_id.to_string());
        }
    }

    /// Bring the marked chats up to date. Returns those whose details changed.
    pub fn settle(&self, inputs: impl Fn(&str) -> DetailInputs) -> Vec<String> {
        let mut shown = self.shown.lock();
        let mut changed: Vec<String> = shown.changed.drain().collect();
        changed.retain(|session_id| {
            let details = self.derive(session_id, inputs(session_id));
            let differs = shown.of(session_id) != details;
            shown.show(session_id, details);
            differs
        });
        changed
    }

    /// The details of `session_id` as the watchers see them.
    #[must_use]
    pub fn get(&self, session_id: &str) -> ChatDetails {
        self.shown.lock().of(session_id)
    }
}

/// `request` as a list shows it. `call` is the running call it is about,
/// `folder` the one of the chat.
fn ask(
    kind: ChatAskKind,
    since: u64,
    request: &Value,
    count: u64,
    call: Option<&RunningCall>,
    folder: Option<&str>,
) -> ChatAsk {
    let field = |name: &str| text(request, name).unwrap_or_default();
    let tool = &request["toolCall"];
    // A request may leave out what its call already said.
    let tool_kind = text(tool, "kind").or_else(|| call?.tool.as_deref());
    let is_permission = kind == ChatAskKind::Permission;
    let (raw, whole) = match kind {
        ChatAskKind::Permission => permission_text(tool, tool_kind, call, folder),
        ChatAskKind::Question => (field("question").to_string(), true),
        ChatAskKind::Form => (field("message").to_string(), true),
        // The name of a server does not say what installing it would start.
        ChatAskKind::Install => match field("title") {
            "" => (field("name").to_string(), false),
            title => (title.to_string(), false),
        },
    };
    let raw = raw.trim();
    let text = masked(raw, MAX_ASK_CHARS);
    ChatAsk {
        kind,
        request_id: match kind {
            ChatAskKind::Question => field("questionId"),
            _ => field("requestId"),
        }
        .to_string(),
        agent_id: field("agentId").to_string(),
        tool: tool_kind.filter(|_| is_permission).map(str::to_string),
        cut: !whole || text.is_empty() || text != raw,
        text,
        options: is_permission.then(|| options(request)),
        count,
        since,
    }
}

/// The command a permission would run, else its title, else the title of its
/// `call`, and whether that is all it asks for. Only a command can say it all:
/// a title does not tell what it leaves out.
fn permission_text(
    tool: &Value,
    kind: Option<&str>,
    call: Option<&RunningCall>,
    folder: Option<&str>,
) -> (String, bool) {
    let input = &tool["rawInput"];
    let title = text(tool, "title").filter(|title| !title.trim().is_empty());
    let call_title = call.map(|call| call.title.as_str());
    if let Some(command) = command(input).filter(|_| kind == Some("execute")) {
        // Codex asks for network access along with a command, and names a
        // protocol other than HTTP only in the title.
        let wants_network = |title: &str| title.contains(" network access to ");
        let network = title.is_some_and(wants_network) || call_title.is_some_and(wants_network);
        // The text is trimmed, and a space after a backslash belongs to the command.
        let escaped_end = command.trim_end().ends_with('\\');
        let whole = !network && !escaped_end && !hides(&command) && only_a_command(input, folder);
        return (command, whole);
    }
    let said = title.or(call_title);
    (said.unwrap_or_default().to_string(), false)
}

/// Whether `input` is one command line that runs in `folder`, and nothing else
/// that matters. Words are no line: joined, they do not say where one ends.
fn only_a_command(input: &Value, folder: Option<&str>) -> bool {
    let Some(input) = input.as_object() else {
        return false;
    };
    let commands = COMMAND_KEYS
        .iter()
        .filter(|key| input.contains_key(**key))
        .count();
    commands == 1
        && input.iter().all(|(key, value)| match key.as_str() {
            "cwd" | "workdir" => value
                .as_str()
                .zip(folder)
                .is_some_and(|(cwd, chat)| same_folder(cwd, chat)),
            key if COMMAND_KEYS.contains(&key) => value.is_string(),
            key => HARMLESS_KEYS.contains(&key),
        })
}

/// The key folds case and trims spaces, which only Windows paths allow:
/// elsewhere `p` and `p ` are two folders. Saved chat folders are canonical, so
/// a command may name the same folder through a symlink (macOS `/var`) or a
/// Windows 8.3 short name. A path that cannot be resolved stays different
/// unless the spelling already matches: a missing alias must never look whole.
fn same_folder(left: &str, right: &str) -> bool {
    if spelled_the_same(left, right) {
        return true;
    }
    let left = Path::new(left);
    let right = Path::new(right);
    // A relative name is not an alias of the chat folder. Resolving it would
    // use the host process directory.
    if !left.is_absolute() || !right.is_absolute() {
        return false;
    }
    match (left.canonicalize(), right.canonicalize()) {
        (Ok(left), Ok(right)) => {
            left == right
                || (cfg!(windows)
                    && worktree_path_key(&left.to_string_lossy())
                        == worktree_path_key(&right.to_string_lossy()))
        }
        _ => false,
    }
}

fn spelled_the_same(left: &str, right: &str) -> bool {
    if cfg!(windows) {
        worktree_path_key(left) == worktree_path_key(right)
    } else {
        Path::new(left) == Path::new(right)
    }
}

/// Whether `command` holds a character that does not show, looks like a plain
/// space, or turns the direction of the text: it can then read as another command.
fn hides(command: &str) -> bool {
    static HIDDEN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"[\p{C}\p{Z}\p{Default_Ignorable_Code_Point}\u{2800}&&[^ \n\t]]")
            .expect("static regex")
    });
    HIDDEN.is_match(command)
}

/// The command in the input of a tool, as a line or as words.
fn command(input: &Value) -> Option<String> {
    COMMAND_KEYS
        .iter()
        .find_map(|key| match &input[*key] {
            Value::String(command) => Some(command.clone()),
            Value::Array(words) => {
                let words: Option<Vec<&str>> = words.iter().map(Value::as_str).collect();
                words.map(|words| words.join(" "))
            }
            _ => None,
        })
        .filter(|command| !command.trim().is_empty())
}

fn options(request: &Value) -> Vec<ChatAskOption> {
    request["options"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|option| {
            let id = text(option, "optionId")?;
            Some(ChatAskOption {
                option_id: id.to_string(),
                name: one_line(text(option, "name").unwrap_or(id), MAX_LINE_CHARS),
                kind: text(option, "kind").unwrap_or_default().to_string(),
            })
        })
        .collect()
}

/// Why the turn failed, not masked yet: the agent's error, else the line every
/// client shows for the stop reason.
fn failure(reason: &str, payload: &Value) -> ChatFailure {
    let error = &payload["error"];
    let message = text(error, "message").filter(|message| !message.trim().is_empty());
    let message = message.unwrap_or(match reason {
        "timeout" => "The turn timed out.",
        "crashed" => "The agent stopped unexpectedly.",
        _ => "The turn ended with an error.",
    });
    ChatFailure {
        text: clip(message.trim(), MAX_FACT_BYTES),
        code: text(error, "providerCode").map(str::to_string),
    }
}

fn text<'a>(value: &'a Value, name: &str) -> Option<&'a str> {
    value.get(name).and_then(Value::as_str)
}

fn hash(path: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    path.hash(&mut hasher);
    hasher.finish()
}

/// At most about `max` bytes of `text`, safe to mask: the mask does not know
/// half a credential, so the word at the cut goes, and a quote that is still
/// open there is closed.
fn clip(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_string();
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let mut kept = text[..end]
        .trim_end_matches(|ch: char| ch.is_ascii_graphic())
        .to_string();
    for quote in ['"', '\''] {
        if kept.matches(quote).count() % 2 == 1 {
            kept.push(quote);
        }
    }
    kept.push('…');
    kept
}

/// `raw` with credentials masked, at most `max` characters.
fn masked(raw: &str, max: usize) -> String {
    redact_line(&clip(raw, MAX_RAW_BYTES))
        .chars()
        .take(max)
        .collect()
}

/// The first line of `raw` that is not blank, credentials masked, at most
/// `max` characters with the ellipsis of a cut.
fn one_line(raw: &str, max: usize) -> String {
    let masked = redact_line(&clip(raw.trim(), MAX_RAW_BYTES));
    let line = masked
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default();
    if line.chars().count() <= max {
        return line.to_string();
    }
    let mut cut: String = line.chars().take(max - 1).collect();
    cut.push('…');
    cut
}

#[cfg(test)]
#[path = "chat_details_tests.rs"]
mod tests;
