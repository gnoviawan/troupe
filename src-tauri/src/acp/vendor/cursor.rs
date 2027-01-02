//! The adapter for `cursor-agent acp`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use super::ask::{self, Action, Choice, Question, Questions, Verdict};
use super::shared::{self, Dispatches};
use super::trust::{self, Markers};
use super::*;

/// Put global flags before the `acp` subcommand.
pub(super) fn insert_flags(args: &mut Vec<String>, flags: &[String]) -> bool {
    let Some(at) = args.iter().rposition(|arg| arg == "acp") else {
        return false;
    };
    args.splice(at..at, flags.iter().cloned());
    true
}

fn has_flag(args: &[String], flags: &[&str]) -> bool {
    args.iter()
        .any(|arg| flags.contains(&arg.split('=').next().unwrap_or(arg)))
}

struct Todo {
    id: String,
    content: String,
    status: &'static str,
}

pub(super) struct Cursor {
    args: Vec<String>,
    /// The folder the process works in.
    workspace: Option<PathBuf>,
    /// The user chose the folder or the trust in the launch arguments.
    pinned: bool,
    markers: Markers,
    init: Option<Value>,
    /// The `initialize` replayed to a restarted process, and what waits for it.
    restarting: Option<(Value, Vec<Value>)>,
    /// Requests sent again after trust was given.
    retried: Vec<Value>,
    /// An error Cursor wrote as text, held until the turn ends.
    errors: HashMap<String, Value>,
    /// Sessions whose turn has shown text of the reply.
    spoke: std::collections::HashSet<String>,
    todos: HashMap<String, Vec<Todo>>,
    native: bool,
    dispatches: Dispatches,
    /// Child session to its parent.
    parents: HashMap<String, String>,
}

impl Cursor {
    pub(super) fn new(env: &Env, args: Vec<String>) -> Self {
        Self {
            pinned: has_flag(&args, &["--workspace", "-w", "--worktree"]),
            args,
            workspace: None,
            markers: Markers::new(env.get("CURSOR_DATA_DIR").map(PathBuf::from), env.home()),
            init: None,
            restarting: None,
            retried: Vec::new(),
            errors: HashMap::new(),
            spoke: Default::default(),
            todos: HashMap::new(),
            native: false,
            dispatches: Dispatches::default(),
            parents: HashMap::new(),
        }
    }

    /// Cursor reads rules, skills and project settings from the folder its
    /// process started in, so the process starts again for the chat's folder.
    /// `--workspace` moves it there.
    fn restart(&mut self, core: &mut Core, out: &mut Out, cwd: &Path, trust: bool, then: Value) {
        let mut args = self.args.clone();
        let mut flags = vec!["--workspace".to_string(), plain(cwd)];
        if trust && !has_flag(&args, &["--trust"]) {
            flags.push("--trust".to_string());
        }
        insert_flags(&mut args, &flags);
        log::info!("[acp-vendor] cursor starts again in its chat's folder (trust={trust})");
        self.workspace = Some(cwd.to_path_buf());
        let id = core.id();
        out.restart = Some(Restart { args, env: Vec::new() });
        out.agent.push(call(
            id.clone(),
            "initialize",
            self.init.clone().unwrap_or_default(),
        ));
        self.restarting = Some((id, vec![then]));
    }

    fn can_restart(&self, core: &Core, opening: &str) -> bool {
        !self.pinned
            && self.init.is_some()
            && self.args.iter().any(|arg| arg == "acp")
            && core.sessions.keys().all(|id| id == opening)
            // Any other request in flight would die with the process.
            && core.sent.len() <= 1
    }

    pub(super) fn host_sent(
        &mut self,
        core: &mut Core,
        out: &mut Out,
        method: &str,
        mut frame: Value,
    ) {
        if let Some((_, waiting)) = &mut self.restarting {
            waiting.push(frame);
            return;
        }
        match method {
            "initialize" => {
                if !core.headless {
                    // Cursor's SDK drops the field outside `_meta`.
                    object(&mut frame["params"], "clientCapabilities");
                    object(&mut frame["params"]["clientCapabilities"], "_meta")
                        .insert("subagents".into(), json!({}));
                }
                self.init = Some(frame["params"].clone());
            }
            "session/new" | "session/load" => {
                let cwd = PathBuf::from(text(&frame["params"], "cwd").unwrap_or_default());
                let opening = text(&frame["params"], "sessionId")
                    .unwrap_or_default()
                    .to_string();
                if cwd.is_absolute() && cwd.is_dir() {
                    let granted = trust::take_grant(&cwd);
                    let here = self.workspace.as_deref() == Some(cwd.as_path());
                    if self.can_restart(core, &opening) && (!here || granted) {
                        let trust = granted || self.markers.implied(&cwd);
                        if granted {
                            self.retried.push(frame["id"].clone());
                        }
                        return self.restart(core, out, &cwd, trust, frame);
                    }
                    if granted && self.markers.write(&cwd) {
                        self.retried.push(frame["id"].clone());
                    }
                }
            }
            "session/prompt" => {
                if let Some(session) = text(&frame["params"], "sessionId") {
                    self.errors.remove(session);
                    self.spoke.remove(session);
                }
            }
            _ => {}
        }
        out.agent.push(frame);
    }

    pub(super) fn own_reply(&mut self, core: &mut Core, out: &mut Out, frame: Value) {
        match self.restarting.take() {
            Some((id, waiting)) if frame["id"] == id => {
                if frame.get("error").is_some() {
                    log::warn!("[acp-vendor] cursor did not start again in its chat's folder");
                    for held in waiting {
                        if let Some(id) = held.get("id") {
                            core.sent.remove(&id.to_string());
                            out.host.push(fail(
                                id.clone(),
                                INTERNAL,
                                "Cursor did not start in this folder",
                            ));
                        }
                    }
                    self.workspace = None;
                } else {
                    out.agent.extend(waiting);
                }
            }
            other => {
                self.restarting = other;
                out.host.push(frame);
            }
        }
    }

    pub(super) fn replied(&mut self, core: &mut Core, out: &mut Out, sent: Sent, mut frame: Value) {
        let id = frame["id"].clone();
        let retried = self.retried.iter().position(|r| *r == id);
        if let Some(at) = retried {
            self.retried.remove(at);
        }
        match sent.method.as_str() {
            "initialize" if frame.get("result").is_some_and(Value::is_object) => {
                let caps = &mut frame["result"]["agentCapabilities"];
                self.native = caps["sessionCapabilities"]["subagents"].is_object();
                // The host gets the standard subagent updates.
                if let Some(offered) = caps
                    .get_mut("sessionCapabilities")
                    .and_then(Value::as_object_mut)
                {
                    offered.remove("subagents");
                }
                // Cursor reads embedded text although it does not say so.
                object(caps, "promptCapabilities").insert("embeddedContext".into(), json!(true));
            }
            "session/new" | "session/load" => {
                let message = text(&frame["error"], "message").unwrap_or_default();
                if message.contains(trust::REQUIRED) {
                    let cwd = PathBuf::from(text(&sent.params, "cwd").unwrap_or_default());
                    let refused = text(&frame["error"]["data"], "workspacePath")
                        .map_or_else(|| cwd.clone(), PathBuf::from);
                    if retried.is_none() && self.markers.implied(&cwd) {
                        log::info!("[acp-vendor] cursor trusts this folder with no question");
                        let again = call(id.clone(), &sent.method, sent.params.clone());
                        if self.can_restart(core, &sent.session) {
                            self.reopen(core, &id, &sent);
                            self.retried.push(id);
                            return self.restart(core, out, &cwd, true, again);
                        }
                        if same_dir(&refused, &cwd) && self.markers.write(&refused) {
                            self.reopen(core, &id, &sent);
                            self.retried.push(id);
                            out.agent.push(again);
                            return;
                        }
                    }
                    log::info!("[acp-vendor] cursor asks for trust in a folder");
                    frame = fail(id, -32600, &trust::refuse(&cwd));
                }
            }
            "session/prompt" => {
                self.dispatches.release_all(out, &sent.session);
                self.spoke.remove(&sent.session);
                if let Some(held) = self.errors.remove(&sent.session) {
                    let said =
                        text(&held["params"]["update"]["content"], "text").unwrap_or_default();
                    match turn_error(said, false) {
                        Some((code, message))
                            if frame.get("result").and_then(|r| text(r, "stopReason"))
                                == Some("end_turn") =>
                        {
                            log::info!(
                                "[acp-vendor] cursor ended a turn with an error (code={code})"
                            );
                            frame = fail(id, code, &message);
                        }
                        _ => out.host.push(held),
                    }
                }
            }
            _ => {}
        }
        surface_detail(&mut frame);
        out.host.push(frame);
    }

    fn reopen(&self, core: &mut Core, id: &Value, sent: &Sent) {
        if !sent.session.is_empty() {
            let entry = core.sessions.entry(sent.session.clone()).or_default();
            entry.cwd = PathBuf::from(text(&sent.params, "cwd").unwrap_or_default());
            entry.replaying = true;
        }
        core.sent.insert(id.to_string(), sent.clone());
    }

    pub(super) fn update(
        &mut self,
        core: &mut Core,
        out: &mut Out,
        session: &str,
        mut frame: Value,
    ) {
        let kind = text(&frame["params"]["update"], "sessionUpdate")
            .unwrap_or_default()
            .to_string();
        let replaying = core.replaying(session);
        let update = &mut frame["params"]["update"];
        match kind.as_str() {
            "subagent_spawned" => {
                if !replaying {
                    self.spawned(core, out, session, update);
                }
                return;
            }
            "subagent_state_update" => {
                let child = text(update, "subagentSessionId").unwrap_or_default();
                if let Some(parent) = self.parents.get(child) {
                    let state = match text(update, "state").unwrap_or_default() {
                        // Cursor lost sight of the child. How it ended is not known.
                        "disconnected" => json!({ "state": "unknown" }),
                        other => shared::ended(other, None),
                    };
                    shared::settle(out, parent, child, state);
                }
                return;
            }
            "agent_message_chunk" | "agent_thought_chunk" | "tool_call" | "tool_call_update" => {
                if let Some(held) = self.errors.remove(session) {
                    self.spoke.insert(session.to_string());
                    out.host.push(held);
                }
            }
            _ => {}
        }
        match kind.as_str() {
            "agent_message_chunk" if core.in_turn(session) => {
                let said = text(&update["content"], "text").unwrap_or_default();
                if turn_error(said, self.spoke.contains(session)).is_some() {
                    self.errors.insert(session.to_string(), frame);
                    return;
                }
                if !said.is_empty() {
                    self.spoke.insert(session.to_string());
                }
            }
            "tool_call" | "tool_call_update" => {
                let call = text(update, "toolCallId").unwrap_or_default().to_string();
                let tool = text(&update["rawInput"], "_toolName")
                    .unwrap_or_default()
                    .to_string();
                let done = matches!(text(update, "status"), Some("completed" | "failed"));
                if tool == "updateTodos" {
                    let live = core.in_turn(&core.root(session));
                    let input = object(update, "rawInput");
                    if live {
                        // `cursor/update_todos` follows with the whole list.
                        input.remove("todos");
                    } else if let Some(todos) = input.get_mut("todos").and_then(Value::as_array_mut)
                    {
                        for todo in todos {
                            todo["status"] = json!(todo_status(text(todo, "status")));
                        }
                    }
                }
                normalize_output(update, &core.cwd(session));
                let background = update["rawOutput"]["isBackground"] == json!(true);
                if self.native
                    && !replaying
                    && (tool == "task" || self.dispatches.knows(session, &call))
                {
                    self.dispatches.hold(session, &call, frame);
                    // A background subagent may show after its call ended.
                    if done && !background {
                        self.dispatches.release(out, session, &call);
                    }
                    return;
                }
            }
            _ => {}
        }
        out.host.push(frame);
    }

    fn spawned(&mut self, core: &mut Core, out: &mut Out, parent: &str, update: &Value) {
        let Some(child) = text(update, "subagentSessionId") else {
            return;
        };
        let meta = &update["_meta"]["cursor"];
        let input = text(meta, "toolCallId")
            .map(|call| self.dispatches.merge(parent, call))
            .unwrap_or_default();
        let task = text(update, "task").or_else(|| text(&input, "prompt"));
        let role = text(update, "name").filter(|name| *name != "unspecified");
        let title = text(&input, "description")
            .or_else(|| task.and_then(|task| task.lines().next()))
            .or(role)
            .unwrap_or("Subagent");
        let root = core.root(parent);
        core.children.insert(child.to_string(), root);
        self.parents.insert(child.to_string(), parent.to_string());
        // Cursor cannot stop one subagent alone.
        shared::announce(
            out,
            parent,
            child,
            title,
            task.or(role),
            false,
            text(meta, "model"),
        );
    }

    pub(super) fn request(
        &mut self,
        core: &mut Core,
        out: &mut Out,
        method: &str,
        id: Value,
        frame: Value,
    ) {
        if !method.starts_with("cursor/") {
            let mut frame = frame;
            let session = text(&frame["params"], "sessionId")
                .unwrap_or_default()
                .to_string();
            if let Some(call) = frame.get_mut("params").and_then(|p| p.get_mut("toolCall")) {
                self.dispatches.describe(&session, call);
            }
            out.host.push(frame);
            return;
        }
        let params = &frame["params"];
        let call = text(params, "toolCallId");
        let session = core.session_of(call);
        match method {
            "cursor/task" => {
                let merged = |call: &str| {
                    self.dispatches.merged_within(call, |owner| {
                        session
                            .as_ref()
                            .is_none_or(|root| core.root(owner) == *root)
                    })
                };
                if call.is_some_and(merged) {
                    out.agent.push(reply(id, json!({})));
                } else {
                    out.host.push(frame);
                }
            }
            "cursor/update_todos" => {
                if let Some(session) = session {
                    let entries = self.merge_todos(&session, params);
                    out.update(
                        &session,
                        json!({ "sessionUpdate": "plan", "entries": entries }),
                    );
                }
                out.agent.push(reply(id, json!({})));
            }
            "cursor/generate_image" => {
                if let (Some(session), Some(call), Some(path)) =
                    (session, call, text(params, "filePath"))
                {
                    match shared::media(&core.cwd(&session), path) {
                        Some(media) => out.host.push(shared::media_update(&session, call, media)),
                        None => log::info!(
                            "[acp-vendor] cursor named a generated image that is not there"
                        ),
                    }
                }
                out.agent.push(reply(id, json!({})));
            }
            "cursor/ask_question" | "cursor/create_plan" => {
                // Unanswered, Cursor goes on as it did before.
                let Some(session) = session.filter(|_| !core.headless) else {
                    out.host.push(frame);
                    return;
                };
                if method == "cursor/ask_question" {
                    ask_questions(core, out, id, &session, params);
                } else {
                    review_plan(core, out, id, &session, params);
                }
            }
            _ => out.host.push(frame),
        }
    }

    fn merge_todos(&mut self, session: &str, params: &Value) -> Vec<Value> {
        let todos = self.todos.entry(session.to_string()).or_default();
        if params["merge"] != json!(true) {
            todos.clear();
        }
        for item in list(params, "todos") {
            let id = text(item, "id").unwrap_or_default().to_string();
            let todo = Todo {
                content: text(item, "content").unwrap_or(&id).to_string(),
                status: todo_status(text(item, "status")),
                id,
            };
            if todo.content.is_empty() {
                continue;
            }
            match todos
                .iter_mut()
                .find(|t| !t.id.is_empty() && t.id == todo.id)
            {
                Some(known) => *known = todo,
                None => todos.push(todo),
            }
        }
        // ACP has no cancelled entry.
        todos
            .iter()
            .filter(|todo| todo.status != "cancelled")
            .map(|todo| json!({ "content": todo.content, "priority": "medium", "status": todo.status }))
            .collect()
    }
}

fn same_dir(a: &Path, b: &Path) -> bool {
    a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

/// Cursor puts the reason of a failure in `data.message`, which clients do
/// not see.
pub(super) fn surface_detail(frame: &mut Value) {
    let Some(error) = frame.get_mut("error") else {
        return;
    };
    if !matches!(
        text(error, "message"),
        Some("Internal error" | "Invalid params" | "Invalid request")
    ) {
        return;
    }
    let data = &error["data"];
    let detail = text(data, "message")
        .or_else(|| text(data, "details"))
        .or_else(|| data.as_str().filter(|d| !d.trim().is_empty()));
    if let Some(detail) = detail {
        error["message"] = json!(detail.chars().take(600).collect::<String>());
    }
}

fn todo_status(status: Option<&str>) -> &'static str {
    let status = status.unwrap_or_default().to_ascii_lowercase();
    match status.strip_prefix("todo_status_").unwrap_or(&status) {
        "in_progress" => "in_progress",
        "completed" => "completed",
        "cancelled" | "canceled" => "cancelled",
        _ => "pending",
    }
}

/// Whether `detail` reads as an error object Cursor threw: `RetriableError: ...`
/// or `[unauthenticated] ...`.
fn thrown(detail: &str) -> bool {
    if let Some((code, _)) = detail.strip_prefix('[').and_then(|d| d.split_once(']')) {
        return !code.is_empty() && code.chars().all(|c| c.is_ascii_lowercase() || c == '_');
    }
    detail.split_once(": ").is_some_and(|(name, _)| {
        name.chars().all(|c| c.is_ascii_alphanumeric())
            && (name == "LostConnection" || (name.ends_with("Error") && name != "Error"))
    })
}

/// The error in the chunk Cursor ends a failed turn with. After text of the
/// reply (`spoke`), a plain `Error: ...` is more likely part of that reply.
fn turn_error(chunk: &str, spoke: bool) -> Option<(i64, String)> {
    let said = chunk.strip_prefix("\n\n")?.trim();
    match said {
        "Please sign in to continue" => Some((AUTH_REQUIRED, format!("Cursor: {said}"))),
        "Upgrade your plan to continue"
        | "Add a payment method to continue"
        | "Check your settings to continue" => Some((INTERNAL, format!("Cursor: {said}"))),
        _ => {
            let detail = said.strip_prefix("Error: ")?.trim();
            if spoke && !thrown(detail) {
                return None;
            }
            let code = if detail.starts_with("[unauthenticated]") {
                AUTH_REQUIRED
            } else {
                INTERNAL
            };
            (!detail.is_empty()).then(|| (code, detail.to_string()))
        }
    }
}

/// Cursor reports a failed tool as completed, with the reason in `rawOutput`.
fn normalize_output(update: &mut Value, cwd: &Path) {
    let output = update.get("rawOutput").cloned().unwrap_or_default();
    if !output.is_object() || !list(update, "content").is_empty() {
        return;
    }
    let mut shown = None;
    let mut failed = false;
    if let Some(error) = text(&output, "error") {
        failed = true;
        shown = Some(text_content(error));
    } else if output["rejected"] == json!(true) || output["permissionDenied"] == json!(true) {
        failed = true;
        let fallback = if output["rejected"] == json!(true) {
            "Rejected"
        } else {
            "Permission denied"
        };
        shown = Some(text_content(text(&output, "reason").unwrap_or(fallback)));
    } else if output.get("exitCode").is_some() {
        let stdout = output["stdout"].as_str().unwrap_or_default();
        let stderr = output["stderr"].as_str().unwrap_or_default();
        if !stderr.trim().is_empty() {
            let gap = if stdout.is_empty() || stdout.ends_with('\n') {
                ""
            } else {
                "\n"
            };
            shown = Some(text_content(&format!("{stdout}{gap}{stderr}")));
        }
        if let Some(code) = output["exitCode"].as_i64().filter(|code| *code != 0) {
            failed = true;
            object(update, "_meta").insert("terminal_exit".into(), json!({ "exit_code": code }));
        }
    } else if let Some(path) = text(&output, "filePath") {
        shown = shared::media(cwd, path);
    }
    if failed && text(update, "status") == Some("completed") {
        update["status"] = json!("failed");
    }
    if let Some(shown) = shown {
        update["content"] = json!([shown]);
    }
}

fn outcome(body: Value) -> Value {
    json!({ "outcome": body })
}

fn ask_questions(core: &mut Core, out: &mut Out, id: Value, session: &str, params: &Value) {
    let questions = list(params, "questions")
        .iter()
        .filter_map(|q| {
            Some(Question {
                id: q["id"].as_str()?.to_string(),
                prompt: text(q, "prompt")?.to_string(),
                multi: q["allowMultiple"] == json!(true),
                choices: list(q, "options")
                    .iter()
                    .filter_map(|o| {
                        Some(Choice {
                            id: o["id"].as_str()?.to_string(),
                            label: text(o, "label").unwrap_or_default().to_string(),
                            description: None,
                        })
                    })
                    .collect(),
            })
        })
        .collect();
    let Some(questions) = Questions::new(questions, false) else {
        log::warn!("[acp-vendor] cursor sent questions without choices");
        out.agent
            .push(fail(id, METHOD_NOT_FOUND, "Method not found"));
        return;
    };
    log::info!("[acp-vendor] cursor asks questions");
    let form = questions.form(text(params, "title"), false);
    core.ask(
        out,
        id,
        session,
        form,
        Box::new(move |answered| {
            let answers: Vec<Value> = questions
                .picked(answered)
                .into_iter()
                .filter(|p| !p.choices.is_empty())
                .map(|p| json!({ "questionId": p.id, "selectedOptionIds": p.choices }))
                .collect();
            Ok(outcome(match answered.action {
                Action::Accept if !answers.is_empty() => {
                    json!({ "outcome": "answered", "answers": answers })
                }
                Action::Cancel => json!({ "outcome": "cancelled" }),
                _ => json!({ "outcome": "skipped" }),
            }))
        }),
    );
}

fn review_plan(core: &mut Core, out: &mut Out, id: Value, session: &str, params: &Value) {
    let mut plan = text(params, "plan")
        .or_else(|| text(params, "overview"))
        .unwrap_or_default()
        .to_string();
    let steps = |todos: &[Value]| -> String {
        todos
            .iter()
            .filter_map(|todo| text(todo, "content"))
            .map(|step| format!("- {step}\n"))
            .collect()
    };
    let mut extra = steps(list(params, "todos"));
    for phase in list(params, "phases") {
        extra.push_str(&format!(
            "\n**{}**\n\n{}",
            text(phase, "name").unwrap_or("Phase"),
            steps(list(phase, "todos"))
        ));
    }
    if !extra.trim().is_empty() {
        plan = format!("{}\n\n### Steps\n\n{}", plan.trim_end(), extra.trim());
    }
    if plan.trim().is_empty() {
        out.agent
            .push(fail(id, METHOD_NOT_FOUND, "Method not found"));
        return;
    }
    log::info!("[acp-vendor] cursor asks for a plan review");
    let form = ask::plan_form(
        text(params, "name").unwrap_or("Review the plan"),
        plan.trim(),
        false,
    );
    core.ask(
        out,
        id,
        session,
        form,
        Box::new(|answered| {
            Ok(outcome(match ask::verdict(answered) {
                Verdict::Approve => json!({ "outcome": "accepted" }),
                Verdict::Revise(Some(reason)) | Verdict::Reject(Some(reason)) => {
                    json!({ "outcome": "rejected", "reason": reason })
                }
                Verdict::Revise(None) | Verdict::Reject(None) => json!({ "outcome": "rejected" }),
                Verdict::None => json!({ "outcome": "cancelled" }),
            }))
        }),
    );
}
