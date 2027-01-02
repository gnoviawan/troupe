//! Host answers to a headless session's permission requests.
//!
//! A headless session (an automation's agent node) has nobody to ask, so the
//! host answers each `session/request_permission` from the session's
//! [`ToolAllowlist`]: a listed tool kind gets the agent's allow-once option,
//! anything else its reject-once option. The host never picks an
//! allow-always option (it writes a lasting rule into the agent's settings)
//! and never allows a mode switch, so the session cannot leave the mode the
//! host checked at start.
//!
//! A file tool (read, search, edit, delete, move) is allowed only when every
//! path it names is inside the session's working directory and none is a
//! protected path: version control, agent or editor config, or an env file.
//! Writing those runs code later, and reading an env file reads secrets.
//!
//! Claude Code itself reads inside its cwd without asking, so a Claude
//! session also gets only the built-in tools its allowlist names, and deny
//! rules for the protected paths (`manager::gates::with_headless_options`).
//!
//! Claude's adapter sends the kind and the paths only on the `tool_call`
//! update that precedes the request, so both are kept here per tool call. A
//! request whose kind the host never saw is refused.
//!
//! Claude's sub-agent tool (`Agent`) reports the `think` kind, so it is told
//! apart by the tool name the adapter puts in the update's
//! `_meta.claudeCode.toolName`, and allowed only when the allowlist lets the
//! session start sub-agents. A sub-agent's own tool calls arrive on the same
//! session and meet the same allowlist.
//!
//! OpenCode's tools are judged by their names (`opencode_policy.rs`).
//!
//! An orchestrated child whose sub-agent profile allows every tool is
//! answered here too: its requests get their allow-once option before they
//! would reach the chat. A mode switch (Claude asks `ExitPlanMode` as a
//! `switch_mode` request), a request whose kind the host never saw, and a
//! request without an allow-once option still go to the chat, so the
//! profile's mode holds.

use std::collections::{HashMap, VecDeque};
use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};

use agent_client_protocol::v1::schema::{
    Meta, PermissionOption, PermissionOptionKind, RequestPermissionOutcome,
    SelectedPermissionOutcome, ToolCallUpdate, ToolKind,
};

use super::app_call;
use crate::crew::approvals::has_nothing;
use crate::path_validation::is_on_this_computer;

/// Claude's tool that starts a sub-agent.
pub(crate) const SUBAGENT_TOOL: &str = "Agent";

/// The tool kinds a headless session may use without asking anyone, and
/// whether it may start sub-agents.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ToolAllowlist {
    kinds: Vec<ToolKind>,
    subagents: bool,
}

impl ToolAllowlist {
    /// `SwitchMode` is dropped: a session never changes its own mode.
    pub fn new(kinds: impl IntoIterator<Item = ToolKind>) -> Self {
        let mut allowed = Vec::new();
        for kind in kinds {
            if kind != ToolKind::SwitchMode && !allowed.contains(&kind) {
                allowed.push(kind);
            }
        }
        Self {
            kinds: allowed,
            subagents: false,
        }
    }

    #[must_use]
    pub fn with_subagents(mut self) -> Self {
        self.subagents = true;
        self
    }

    pub fn allows(&self, kind: ToolKind) -> bool {
        self.kinds.contains(&kind)
    }

    pub fn subagents(&self) -> bool {
        self.subagents
    }
}

/// The tool name Claude Agent ACP puts in a tool call's
/// `_meta.claudeCode.toolName`.
pub(crate) fn claude_tool_name(meta: Option<&Meta>) -> Option<&str> {
    meta?.get("claudeCode")?.get("toolName")?.as_str()
}

/// Directory names a headless agent may not touch at any depth: version
/// control, agent, editor and git-hook config. Compared lowercase.
pub(crate) const PROTECTED_DIRS: [&str; 13] = [
    ".git", ".github", ".husky", ".claude", ".codex", ".gemini", ".cursor", ".agents", ".vscode",
    ".idea", ".termul", ".grok", ".opencode",
];
/// File names a headless agent may not touch, besides `.env*`. Compared
/// lowercase.
pub(crate) const PROTECTED_FILES: [&str; 5] =
    [".mcp.json", ".npmrc", ".netrc", "opencode.json", "opencode.jsonc"];
/// What an agent reads as its instructions in later turns. Only a crew member
/// asks to change one. Compared lowercase.
const INSTRUCTION_FILES: [&str; 3] = ["claude.md", "claude.local.md", "agents.md"];

/// The host's answer to one permission request.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ToolDecision {
    /// `None` when neither the request nor an earlier update named it.
    pub kind: Option<ToolKind>,
    pub allowed: bool,
    pub outcome: RequestPermissionOutcome,
}

#[derive(Default)]
pub(super) struct ToolPolicies {
    sessions: HashMap<String, SessionPolicy>,
    seen_calls: HashMap<String, HashMap<String, SeenCall>>,
    // ACP session-scoped identities; root policy ownership must not namespace calls.
    crew_calls: HashMap<String, HashMap<String, SeenCall>>,
    crew_order: VecDeque<(String, String)>,
    /// The arguments of the newest calls in full, the newest last, for a
    /// request that comes without them. In memory only, at most
    /// [`MOST_ARGUMENTS`].
    crew_arguments: VecDeque<CallArguments>,
    /// Orchestrated child sessions whose sub-agent profile allows every
    /// tool, keyed by the child's own session id, with the kind each of
    /// their tool calls reported.
    auto_approved: HashMap<String, HashMap<String, ToolKind>>,
}

struct SessionPolicy {
    allowlist: ToolAllowlist,
}

#[derive(Default)]
struct SeenCall {
    kind: Option<ToolKind>,
    paths: Vec<PathBuf>,
    name: Option<String>,
    title: Option<String>,
    guard: crate::crew::approvals::GuardContext,
    had_arguments: bool,
    /// An app's call that Codex's adapter reports like a command ([`app_call`]).
    is_app_call: bool,
}

/// What a crew member's call is asked with.
#[derive(Default)]
#[cfg_attr(test, derive(Debug, PartialEq))]
pub(crate) struct CrewArguments {
    pub(crate) arguments: Option<serde_json::Value>,
    /// The call had some, and the host does not have them any more. So nobody
    /// can say what is in the request.
    pub(crate) are_gone: bool,
}

struct CallArguments {
    session: String,
    call: String,
    arguments: serde_json::Value,
    /// Nothing in them was cut.
    are_whole: bool,
}

/// Calls whose arguments are kept.
const MOST_ARGUMENTS: usize = 16;
/// Text in the arguments of a call that is kept.
const MOST_ARGUMENT_TEXT: usize = 256 * 1024;
/// The length to which each text of longer ones is cut, the first that is
/// enough. Who gets it stands beside the long one, which is mostly a file.
const CUT_TO: [usize; 4] = [64 * 1024, 16 * 1024, 4 * 1024, 1024];

/// How much text `value` holds.
fn text_in(value: &serde_json::Value) -> usize {
    match value {
        serde_json::Value::String(text) => text.len(),
        serde_json::Value::Array(values) => values.iter().map(text_in).sum(),
        serde_json::Value::Object(map) => {
            map.iter().map(|(key, value)| key.len() + text_in(value)).sum()
        }
        _ => 1,
    }
}

/// `raw` with so much text as is kept. `None` when it cannot be cut to that.
fn fitting(raw: &serde_json::Value) -> Option<serde_json::Value> {
    if text_in(raw) <= MOST_ARGUMENT_TEXT { return Some(raw.clone()); }
    CUT_TO.iter().filter_map(|longest| cut_texts(raw, *longest)).find(|cut| text_in(cut) <= MOST_ARGUMENT_TEXT)
}

/// `value` with no text over `longest` bytes. `None` when one of these holds
/// JSON: who gets it may stand in there, and half of it cannot be read.
fn cut_texts(value: &serde_json::Value, longest: usize) -> Option<serde_json::Value> {
    use serde_json::Value;
    Some(match value {
        Value::String(text) if text.len() > longest => {
            if text.trim_start().starts_with(['{', '[']) { return None; }
            let end = (0..=longest).rev().find(|end| text.is_char_boundary(*end));
            Value::String(text[..end.unwrap_or(0)].to_string())
        }
        Value::Array(values) => Value::Array(values.iter().map(|value| cut_texts(value, longest)).collect::<Option<_>>()?),
        Value::Object(map) => {
            let fields = map.iter().map(|(key, value)| Some((key.clone(), cut_texts(value, longest)?)));
            Value::Object(fields.collect::<Option<_>>()?)
        }
        _ => value.clone(),
    })
}

impl ToolPolicies {
    pub(super) fn set(&mut self, session_id: String, allowlist: ToolAllowlist) {
        self.seen_calls.remove(&session_id);
        self.sessions.insert(
            session_id,
            SessionPolicy {
                allowlist,
            },
        );
    }

    pub(super) fn forget(&mut self, session_id: &str) {
        self.sessions.remove(session_id);
        self.seen_calls.remove(session_id);
        self.forget_crew(session_id);
        self.auto_approved.remove(session_id);
    }

    pub(super) fn auto_approve(&mut self, session_id: String) {
        self.auto_approved.entry(session_id).or_default();
    }

    pub(super) fn is_auto_approved(&self, session_id: &str) -> bool {
        self.auto_approved.contains_key(session_id)
    }

    pub(super) fn any_auto_approved(&self) -> bool {
        !self.auto_approved.is_empty()
    }

    pub(super) fn has_allowlist(&self, session_id: &str) -> bool {
        self.sessions.contains_key(session_id)
    }

    /// Record the kind an auto-approved session's tool call reported.
    pub(super) fn note_auto_call(
        &mut self,
        session_id: &str,
        tool_call_id: &str,
        kind: Option<ToolKind>,
    ) {
        if let (Some(calls), Some(kind)) = (self.auto_approved.get_mut(session_id), kind) {
            calls.insert(tool_call_id.to_string(), kind);
        }
    }

    /// The allow-once answer to a permission request of an auto-approved
    /// session. `None` when the session is not auto-approved, the request is
    /// a mode switch or of a kind the host never saw, or it offers no
    /// allow-once option: it then goes to the user as usual.
    pub(super) fn auto_approval(
        &self,
        session_id: &str,
        tool_call: &ToolCallUpdate,
        options: &[PermissionOption],
    ) -> Option<RequestPermissionOutcome> {
        let calls = self.auto_approved.get(session_id)?;
        let kind = tool_call
            .fields
            .kind
            .or_else(|| calls.get(tool_call.tool_call_id.0.as_ref()).copied())?;
        if kind == ToolKind::SwitchMode {
            return None;
        }
        if is_question(options) {
            return None;
        }
        let allow_once = options
            .iter()
            .find(|o| o.kind == PermissionOptionKind::AllowOnce)?;
        Some(RequestPermissionOutcome::Selected(
            SelectedPermissionOutcome::new(allow_once.option_id.clone()),
        ))
    }

    /// Record what a `tool_call` or `tool_call_update` said about a call.
    /// Fields an update leaves out keep their earlier value.
    pub(super) fn note_call(
        &mut self,
        session_id: &str,
        tool_call_id: &str,
        kind: Option<ToolKind>,
        paths: Option<Vec<PathBuf>>,
        name: Option<&str>,
    ) {
        if !self.sessions.contains_key(session_id) { return; }
        let seen = self.seen_calls.entry(session_id.to_string()).or_default().entry(tool_call_id.to_string()).or_default();
        if kind.is_some() {
            seen.kind = kind;
        }
        if let Some(paths) = paths {
            seen.paths = paths;
        }
        if let Some(name) = name {
            seen.name = Some(name.to_string());
        }
    }

    pub(super) fn note_crew_call(&mut self, session: &str, id: &str, kind: Option<ToolKind>, name: Option<&str>, title: Option<&str>, raw: Option<&serde_json::Value>) {
        if !self.crew_calls.get(session).is_some_and(|calls| calls.contains_key(id)) {
            // Old context may be forgotten, but a sparse request then asks.
            if self.crew_order.len() >= 4096 {
                if let Some((old_session, old_call)) = self.crew_order.pop_front() {
                    if let Some(calls) = self.crew_calls.get_mut(&old_session) {
                        calls.remove(&old_call);
                        if calls.is_empty() { self.crew_calls.remove(&old_session); }
                    }
                }
            }
            self.crew_order.push_back((session.to_string(), id.to_string()));
        }
        let seen = self.crew_calls.entry(session.to_string()).or_default().entry(id.to_string()).or_default();
        if kind.is_some() { seen.kind = kind; }
        if let Some(name) = name.filter(|name| !name.trim().is_empty()) { seen.name = Some(name.to_string()); }
        if let Some(title) = title.filter(|title| !title.trim().is_empty()) { seen.title = Some(title.to_string()); }
        if raw.is_some() {
            let earlier = std::mem::replace(&mut seen.guard, crate::crew::approvals::GuardContext::from_raw(raw));
            seen.guard.keep(&earlier);
        }
        // Some agents begin or end a call with empty ones.
        if let Some(raw) = raw.filter(|raw| !has_nothing(raw)) {
            seen.had_arguments = true;
            self.keep_arguments(session, id, raw);
        }
    }

    /// [`Self::note_crew_call`] for what an agent reported of a call, with the `meta` of the report.
    /// An app's call reads the same whichever agent made it, see [`app_call`].
    pub(super) fn note_crew_report(&mut self, session: &str, id: &str, meta: Option<&Meta>, kind: Option<ToolKind>, title: Option<&str>, raw: Option<&serde_json::Value>) {
        if !app_call::is_marked(meta) && !self.is_app_call(session, id) {
            self.note_crew_call(session, id, kind, claude_tool_name(meta), title, raw);
            return;
        }
        let empty = serde_json::json!({});
        let app = raw.and_then(app_call::read);
        let name = app.as_ref().map(|(name, _)| name.as_str());
        // The title is the adapter's own: the two names once more.
        let arguments = app.as_ref().map(|(_, arguments)| arguments.unwrap_or(&empty)).or(raw);
        self.note_crew_call(session, id, Some(ToolKind::Other), name, name.or(title), arguments);
        self.mark_app_call(session, id);
    }

    /// Note what the request `call` asks for when its `meta` says that it is for an app's call and no
    /// report was of that call. Nobody knows what that one holds, but it is no command.
    pub(super) fn note_crew_question(&mut self, session: &str, meta: Option<&Meta>, call: &ToolCallUpdate) {
        let id = call.tool_call_id.0.as_ref();
        if !app_call::is_request(meta) || self.is_app_call(session, id) { return; }
        self.note_crew_call(session, id, Some(ToolKind::Other), None, app_call::question(call), None);
        if let Some(seen) = self.mark_app_call(session, id) { seen.had_arguments = true; }
    }

    /// The arguments that the request `call` has itself.
    fn own_arguments<'a>(&self, session: &str, call: &'a ToolCallUpdate) -> Option<&'a serde_json::Value> {
        let raw = call.fields.raw_input.as_ref()?;
        if self.is_app_call(session, call.tool_call_id.0.as_ref()) { app_call::read(raw)?.1 } else { Some(raw) }
    }

    fn is_app_call(&self, session: &str, id: &str) -> bool {
        self.crew_calls.get(session).and_then(|calls| calls.get(id)).is_some_and(|seen| seen.is_app_call)
    }

    fn mark_app_call(&mut self, session: &str, id: &str) -> Option<&mut SeenCall> {
        let seen = self.crew_calls.get_mut(session)?.get_mut(id)?;
        seen.is_app_call = true;
        Some(seen)
    }

    /// An update has the arguments whole, not what is new in them.
    fn keep_arguments(&mut self, session: &str, id: &str, raw: &serde_json::Value) {
        self.crew_arguments.retain(|kept| kept.session != session || kept.call != id);
        let Some(arguments) = fitting(raw) else { return };
        if self.crew_arguments.len() >= MOST_ARGUMENTS { self.crew_arguments.pop_front(); }
        let are_whole = arguments == *raw;
        self.crew_arguments.push_back(CallArguments { session: session.to_string(), call: id.to_string(), arguments, are_whole });
    }

    /// The arguments of the app's call that the request `call` is for, when it says none itself and
    /// they are here as the agent sent them. Codex reports such a call whole and then asks. What
    /// another agent reports may be a part of what it asks for in the end.
    pub(super) fn arguments_left_out(&self, session: &str, call: &ToolCallUpdate) -> Option<serde_json::Value> {
        let id = call.tool_call_id.0.as_ref();
        if call.fields.raw_input.is_some() || !self.is_app_call(session, id) { return None; }
        let kept = self.crew_arguments.iter().find(|kept| kept.session == session && kept.call == id)?;
        kept.are_whole.then(|| kept.arguments.clone())
    }

    /// What `call` is asked with: its own arguments, or those of the last
    /// update when the request has none.
    pub(super) fn crew_arguments(&self, session: &str, call: &ToolCallUpdate) -> CrewArguments {
        let id = call.tool_call_id.0.as_ref();
        let own = self.own_arguments(session, call).filter(|raw| !has_nothing(raw)).cloned();
        let kept = || self.crew_arguments.iter().find(|kept| kept.session == session && kept.call == id);
        let arguments = own.or_else(|| kept().map(|kept| kept.arguments.clone()));
        let seen = self.crew_calls.get(session).and_then(|calls| calls.get(id));
        CrewArguments {
            are_gone: arguments.is_none() && seen.is_some_and(|seen| seen.had_arguments),
            arguments,
        }
    }

    /// The files an update of a call that [`Self::note_crew_call`] knows names.
    /// `None` keeps those of an earlier one.
    pub(super) fn note_crew_paths(&mut self, session: &str, id: &str, paths: Option<Vec<PathBuf>>) {
        let seen = self.crew_calls.get_mut(session).and_then(|calls| calls.get_mut(id));
        if let (Some(seen), Some(paths)) = (seen, paths) { seen.paths = paths; }
    }

    /// Whether every file that a crew member's `call` names is one a headless
    /// session could touch ([`path_permitted`]), and it names one. Only an
    /// absolute path says where a file is: the agent may have changed its
    /// folder. What steers a member's later turns ([`steers_later_turns`]) may
    /// be read, but not changed.
    pub(super) fn crew_paths_permitted(&self, session: &str, root: Option<&Path>, call: &ToolCallUpdate) -> bool {
        let Some(root) = root else { return false; };
        let seen = self.crew_calls.get(session).and_then(|calls| calls.get(call.tool_call_id.0.as_ref()));
        let reads = call.fields.kind.or_else(|| seen.and_then(|s| s.kind)) == Some(ToolKind::Read);
        let argument = call.fields.raw_input.as_ref().and_then(|raw| raw.get("file_path")?.as_str());
        let mut paths = paths_of(call, seen);
        paths.extend(argument.map(Path::new));
        let is_free = |path: &Path| {
            !is_protected(below(root, path)) && (reads || !steers_later_turns(path))
        };
        // Both what it is called and what a link leads to.
        paths_permitted(Some(root), &paths)
            && paths.iter().all(|path| is_free(path) && resolve(root, path).is_some_and(|path| is_free(&path)))
    }

    pub(super) fn forget_crew(&mut self, session: &str) {
        self.crew_calls.remove(session);
        self.crew_order.retain(|(owner, _)| owner != session);
        self.crew_arguments.retain(|kept| kept.session != session);
    }

    pub(super) fn details(&self, session: &str, call: &ToolCallUpdate) -> (Option<ToolKind>, Option<String>, Option<String>, crate::crew::approvals::GuardContext) {
        let seen = self.crew_calls.get(session).and_then(|calls| calls.get(call.tool_call_id.0.as_ref()));
        let earlier = seen.map(|s| &s.guard);
        let guard = match self.own_arguments(session, call) {
            Some(raw) => {
                let mut guard = crate::crew::approvals::GuardContext::from_raw(Some(raw));
                if let Some(earlier) = earlier { guard.keep(earlier); }
                guard
            }
            None => earlier.cloned().unwrap_or_default(),
        };
        // A request for an app's call says that it executes something, and may have a title of its own.
        let is_sure = seen.is_none_or(|s| !s.is_app_call);
        (call.fields.kind.filter(|_| is_sure).or_else(|| seen.and_then(|s| s.kind)),
         claude_tool_name(call.meta.as_ref()).filter(|name| !name.trim().is_empty()).map(str::to_string).or_else(|| seen.and_then(|s| s.name.clone())),
         call.fields.title.as_ref().filter(|title| is_sure && !title.trim().is_empty()).cloned().or_else(|| seen.and_then(|s| s.title.clone())), guard)
    }

    /// `None` when the session has no allowlist. `root` is the session's
    /// canonical working directory.
    pub(super) fn answer(
        &self,
        session_id: &str,
        root: Option<&Path>,
        tool_call: &ToolCallUpdate,
        options: &[PermissionOption],
    ) -> Option<ToolDecision> {
        let policy = self.sessions.get(session_id)?;
        let seen = self.seen_calls.get(session_id).and_then(|calls| calls.get(tool_call.tool_call_id.0.as_ref()));
        let kind = tool_call.fields.kind.or_else(|| seen.and_then(|s| s.kind));
        let paths = paths_of(tool_call, seen);
        let name = claude_tool_name(tool_call.meta.as_ref())
            .or_else(|| seen.and_then(|s| s.name.as_deref()));
        let judged = opencode::judged(session_id, &policy.allowlist, root, tool_call, &paths);
        let (kind, permitted) = if let Some(judged) = judged {
            judged
        } else if name == Some(SUBAGENT_TOOL) {
            (kind, policy.allowlist.subagents
                && subagent_input_permitted(tool_call.fields.raw_input.as_ref()))
        } else {
            (kind, kind.is_some_and(|kind| {
                policy.allowlist.allows(kind)
                    && (!is_file_kind(kind) || paths_permitted(root, &paths))
            }))
        };
        let allow_once = options
            .iter()
            .find(|o| o.kind == PermissionOptionKind::AllowOnce);
        let reject_once = options
            .iter()
            .find(|o| o.kind == PermissionOptionKind::RejectOnce);
        let permitted = permitted && !is_question(options);
        let (allowed, option) = match (permitted, allow_once) {
            (true, Some(option)) => (true, Some(option)),
            _ => (false, reject_once),
        };
        let outcome = option.map_or(RequestPermissionOutcome::Cancelled, |o| {
            RequestPermissionOutcome::Selected(SelectedPermissionOutcome::new(o.option_id.clone()))
        });
        Some(ToolDecision {
            kind,
            allowed,
            outcome,
        })
    }
}

/// A question dressed as a permission request: Cursor offers each answer as
/// an allow-once option. Only the user can pick one.
fn is_question(options: &[PermissionOption]) -> bool {
    options.iter().any(|o| o.option_id.0.as_ref() == "__ask_question_skip__")
}

/// A sub-agent in the session's own folder. `isolation` would give it a
/// worktree under `.claude/` that the protected-path rules cannot see into,
/// and a `fork` sub-agent inherits the parent's whole context.
fn subagent_input_permitted(raw_input: Option<&serde_json::Value>) -> bool {
    let Some(input) = raw_input.and_then(serde_json::Value::as_object) else {
        return false;
    };
    !input.contains_key("isolation")
        && input
            .get("subagent_type")
            .and_then(serde_json::Value::as_str)
            != Some("fork")
}

/// The files a request names, or else what was seen of its call before.
fn paths_of<'a>(call: &'a ToolCallUpdate, seen: Option<&'a SeenCall>) -> Vec<&'a Path> {
    match &call.fields.locations {
        Some(locations) if !locations.is_empty() => {
            locations.iter().map(|l| l.path.as_path()).collect()
        }
        _ => seen
            .map(|s| s.paths.iter().map(PathBuf::as_path).collect())
            .unwrap_or_default(),
    }
}

fn is_file_kind(kind: ToolKind) -> bool {
    matches!(
        kind,
        ToolKind::Read | ToolKind::Search | ToolKind::Edit | ToolKind::Delete | ToolKind::Move
    )
}

/// At least one path, and every one inside `root` and not protected.
fn paths_permitted(root: Option<&Path>, paths: &[&Path]) -> bool {
    let Some(root) = root else {
        return false;
    };
    !paths.is_empty() && paths.iter().all(|path| path_permitted(root, path))
}

fn path_permitted(root: &Path, path: &Path) -> bool {
    // The disk is asked before anybody answers, so not about another computer.
    if !path.is_absolute() || !is_on_this_computer(path, [root]) {
        return false;
    }
    let Some(resolved) = resolve(root, path) else {
        return false;
    };
    let Ok(inside) = resolved.strip_prefix(root) else {
        return false;
    };
    !is_protected(inside)
}

/// Whether `path` is one of [`PROTECTED_FILES`], an env file or in one of
/// [`PROTECTED_DIRS`]. Give a path in the root without the root, which may be
/// in such a folder itself.
pub(crate) fn is_protected(path: &Path) -> bool {
    path.components().any(|component| {
        let Component::Normal(name) = component else {
            return false;
        };
        let name = plain_name(name);
        PROTECTED_DIRS.contains(&name.as_str())
            || PROTECTED_FILES.contains(&name.as_str())
            || name.starts_with(".env")
    })
}

/// `name` as every file system may open it: case-insensitive ones (macOS,
/// Windows) open `.Claude` as `.claude`, and Windows drops trailing dots and
/// spaces.
fn plain_name(name: &OsStr) -> String {
    name.to_string_lossy()
        .trim_end_matches(['.', ' '])
        .to_ascii_lowercase()
}

/// The part of `path` below the canonical `root`, which `path` may spell
/// another way, or all of `path` when no part of it is `root`.
fn below<'a>(root: &Path, path: &'a Path) -> &'a Path {
    let is_root = |folder: &&Path| folder.canonicalize().is_ok_and(|folder| folder == root);
    path.ancestors()
        .filter(is_root)
        .last()
        .and_then(|folder| path.strip_prefix(folder).ok())
        .unwrap_or(path)
}

/// Whether `path` is a crew member's role or a file that an agent reads as its
/// instructions, in whatever folder.
fn steers_later_turns(path: &Path) -> bool {
    path.file_name().is_some_and(|name| {
        let name = plain_name(name);
        name.eq_ignore_ascii_case(crate::crew::home::ROLE_FILE)
            || INSTRUCTION_FILES.contains(&name.as_str())
    })
}

/// `path` made absolute against `root`, with `.` and `..` folded the way the
/// OS folds them and the deepest existing ancestor canonicalized, so a
/// symlink cannot lead out.
fn resolve(root: &Path, path: &Path) -> Option<PathBuf> {
    let mut resolved = PathBuf::new();
    // After a canonicalize + pop, further consecutive `..` can just pop —
    // the parent of a canonical path stays canonical. Re-canonicalize only
    // after a new component that might be a symlink, so a long `a/../b/../…`
    // chain is linear instead of quadratic in filesystem calls.
    let mut is_canonical = false;
    for component in root.join(path).components() {
        match component {
            Component::ParentDir => {
                // The OS follows a symlink before `..` leaves it.
                if !is_canonical {
                    resolved = canonical_prefix(&resolved)?;
                    is_canonical = true;
                }
                if !resolved.pop() {
                    return None;
                }
            }
            Component::CurDir => {}
            other => {
                resolved.push(other);
                is_canonical = false;
            }
        }
    }
    if is_canonical {
        Some(resolved)
    } else {
        canonical_prefix(&resolved)
    }
}

/// `path` with its deepest existing ancestor canonicalized. `None` when a link
/// on the way leads to nothing: a write through it lands where it points.
fn canonical_prefix(path: &Path) -> Option<PathBuf> {
    let mut existing = path;
    let mut rest = Vec::new();
    loop {
        if let Ok(canonical) = existing.canonicalize() {
            return Some(rest.iter().rev().fold(canonical, |p, c| p.join(c)));
        }
        if existing.is_symlink() {
            return None;
        }
        rest.push(existing.file_name()?.to_owned());
        existing = existing.parent()?;
    }
}

#[path = "opencode_policy.rs"]
mod opencode;

#[cfg(test)]
#[path = "tool_policy_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "path_resolve_props_tests.rs"]
mod path_resolve_props_tests;
