//! Compaction, usage and goals of an OpenCode chat.
//!
//! Compaction goes through the translation Claude's uses
//! (`vendor::claude_status`): a live status line and a durable divider.

use std::collections::HashMap;

use serde_json::{json, Value};

use super::commands::{visible, Slash};
use super::{object, signal, tell, text, Asked, Ctx, Out, Role, Stage};
use crate::acp::opencode_status::{Goal, GOAL, STALE_META};
use crate::acp::session_trace::{self, Kind};
use crate::acp::vendor::claude_status;

const GOAL_META: &str = "opencode/goal";
const COMPACTION_META: &str = "opencode/compaction";
const RETRY_META: &str = "opencode/retry";
const CHILD_META: &str = "opencode/child-session";
/// Longest reason a failed compaction shows in its title, in characters.
const MAX_INLINE_REASON: usize = 80;

#[derive(Default)]
pub(super) struct Status {
    chats: HashMap<String, ChatStatus>,
}

#[derive(Default)]
struct ChatStatus {
    status: claude_status::Status,
    /// The compaction that ended last.
    ended: Option<String>,
    /// The prompt is `/compact`.
    manual: bool,
    /// The prompt is `/goal pause`, `resume` or `clear`.
    control: Option<&'static str>,
    /// A compaction ended in this turn and the model wrote nothing since, so
    /// the usage the turn reports is from before it.
    compacted: bool,
    /// A status line is up.
    retrying: bool,
    compacting: bool,
}

fn watches(ctx: &Ctx) -> bool {
    ctx.launch.role == Role::Chat
}

fn marker(key: &str, body: Value) -> Value {
    json!({ "sessionUpdate": "session_info_update", "_meta": { key: body } })
}

fn is_child(ctx: &Ctx, session: &str, update: &Value) -> bool {
    ctx.roots.contains_key(session)
        || update["_meta"].get(CHILD_META).is_some()
        || update
            .pointer("/_meta/claudeCode/parentToolUseId")
            .is_some()
}

impl Stage for Status {
    fn initialize(&mut self, ctx: &mut Ctx, params: &mut Value) {
        if watches(ctx) {
            let caps = object(params, "clientCapabilities");
            let caps = caps.entry("session").or_insert_with(|| json!({}));
            if !caps.is_object() {
                *caps = json!({});
            }
            caps["compaction"] = json!({});
        }
    }

    fn host(&mut self, ctx: &mut Ctx, out: &mut Out, method: &str, frame: Value) -> Option<Value> {
        if !watches(ctx) {
            return Some(frame);
        }
        let session = text(&frame["params"], "sessionId").unwrap_or_default();
        match method {
            "session/prompt" => {
                let prompt = &frame["params"]["prompt"];
                let slash = ctx.chat(session).slash(prompt);
                let chat = self.chats.entry(session.to_string()).or_default();
                chat.begin(out, session, slash, prompt);
            }
            "session/close" => {
                self.chats.remove(session);
            }
            _ => {}
        }
        Some(frame)
    }

    fn replied(
        &mut self,
        ctx: &mut Ctx,
        out: &mut Out,
        asked: &Asked,
        frame: Value,
    ) -> Option<Value> {
        if !watches(ctx) {
            return Some(frame);
        }
        let session = asked.session.as_str();
        match asked.method.as_str() {
            "session/load" | "session/resume" => {
                self.chats.remove(session);
                // Only a saved chat has a saved goal.
                if frame.get("error").is_none() && ctx.launch.store.is_some() {
                    tell(out, session, "status.reopened", json!({}));
                }
            }
            "session/prompt" => {
                if let Some(chat) = self.chats.get_mut(session) {
                    chat.end(out, session, &frame);
                }
            }
            _ => {}
        }
        Some(frame)
    }

    fn update(
        &mut self,
        ctx: &mut Ctx,
        out: &mut Out,
        session: &str,
        mut frame: Value,
    ) -> Option<Value> {
        if !watches(ctx) {
            return Some(frame);
        }
        let update = &mut frame["params"]["update"];
        let kind = text(update, "sessionUpdate")
            .unwrap_or_default()
            .to_string();
        let child = is_child(ctx, session, update);
        let replaying = ctx.chats.get(session).is_some_and(|chat| chat.replaying);
        match kind.as_str() {
            "compaction_update" | "compaction_summary_chunk" => {
                if child {
                    log::debug!("[acp-opencode] dropped a child's compaction");
                } else {
                    let chat = self.chats.entry(session.to_string()).or_default();
                    chat.status.replaying = replaying;
                    if kind == "compaction_update" {
                        chat.compaction(out, session, update);
                    } else {
                        chat.status.summary_chunk(update);
                    }
                }
                None
            }
            "session_info_update" => {
                let meta = &update["_meta"];
                if let Some(old) = meta.get(COMPACTION_META) {
                    if child {
                        log::debug!("[acp-opencode] dropped a child's compaction");
                    } else if let Some(standard) = standard_of(old) {
                        let chat = self.chats.entry(session.to_string()).or_default();
                        chat.status.replaying = replaying;
                        chat.compaction(out, session, &standard);
                    } else {
                        return Some(frame);
                    }
                    return None;
                }
                if let Some(retry) = meta.get(RETRY_META).filter(|_| !child) {
                    self.chats.entry(session.to_string()).or_default().retrying = !retry.is_null();
                }
                let Some(goal) = update["_meta"].get(GOAL_META) else {
                    return Some(frame);
                };
                if !child {
                    report_goal(out, session, goal);
                }
                let rest = object(update, "_meta");
                rest.remove(GOAL_META);
                let empty = rest.is_empty() && update.get("title").is_none();
                (!empty).then_some(frame)
            }
            "usage_update" if !child => {
                let compacted = self.chats.get(session).is_some_and(|c| c.compacted);
                if compacted {
                    object(update, "_meta").insert(STALE_META.into(), json!(true));
                } else if let Some(meta) = update.get_mut("_meta").and_then(Value::as_object_mut) {
                    meta.remove(STALE_META);
                }
                Some(frame)
            }
            "agent_message_chunk" | "agent_thought_chunk" | "tool_call" if !child => {
                if let Some(chat) = self.chats.get_mut(session) {
                    chat.compacted = false;
                }
                Some(frame)
            }
            _ => Some(frame),
        }
    }
}

impl ChatStatus {
    fn begin(&mut self, out: &mut Out, session: &str, slash: Option<Slash>, prompt: &Value) {
        self.manual = slash == Some(Slash::Compact);
        self.control = match &slash {
            Some(Slash::Command(name)) if name == "goal" => control_of(&visible(prompt)),
            _ => None,
        };
        self.compacted = false;
        // OpenCode forgets what ran outside a turn when another prompt takes
        // over, so nothing would clear its status line.
        if !matches!(slash, Some(Slash::Command(_))) {
            if std::mem::take(&mut self.retrying) {
                out.update(session, marker(RETRY_META, Value::Null));
            }
            if std::mem::take(&mut self.compacting) {
                out.update(
                    session,
                    marker(COMPACTION_META, json!({ "status": "completed" })),
                );
                self.status = claude_status::Status::default();
            }
        }
    }

    fn end(&mut self, out: &mut Out, session: &str, frame: &Value) {
        let control = self.control.take();
        self.manual = false;
        self.compacted = false;
        // Clients clear the status line at the end of a turn.
        self.retrying = false;
        self.compacting = false;
        self.status.turn_over(&mut Vec::new());
        let error = &frame["error"];
        if control.is_some() && text(&error["data"], "service") == Some("command") {
            if let Some(refusal) = refusal_of(text(error, "message").unwrap_or_default()) {
                tell(
                    out,
                    session,
                    "status.goalRefused",
                    json!({ "refusal": refusal }),
                );
            }
        }
    }

    fn compaction(&mut self, out: &mut Out, session: &str, update: &Value) {
        let (Some(id), Some(state)) = (text(update, "compactionId"), text(update, "status")) else {
            log::warn!("[acp-opencode] dropped a compaction update without id or status");
            return;
        };
        if self.ended.as_deref() == Some(id) {
            return;
        }
        let replaying = self.status.replaying;
        let mut update = update.clone();
        // The standard form does not say who asked for it.
        let trigger = match text(&update, "reason") {
            Some(reason) => Some(reason.to_string()),
            None if replaying => None,
            None => Some(if self.manual { "manual" } else { "auto" }.to_string()),
        };
        if let Some(trigger) = trigger {
            update["_meta"] =
                json!({ "jetbrains": { "air": { "contextCompaction": { "trigger": trigger } } } });
        }
        let mut made = Vec::new();
        self.status.compaction(&update, &mut made);
        match state {
            "in_progress" => self.compacting = !replaying,
            "completed" | "failed" | "cancelled" => {
                self.compacting = false;
                self.ended = Some(id.to_string());
            }
            _ => return,
        }
        log::info!("[acp-opencode] compaction {state}");
        for mut made in made {
            let meta = &mut made["_meta"];
            if let Some(trace) = meta
                .get_mut(session_trace::SIGNAL)
                .and_then(|signal| signal.get_mut("trace"))
            {
                if state == "failed" {
                    *trace = failed_trace(id, text(&update, "error").unwrap_or_default());
                }
                signal(out, session, json!({ "trace": trace.take() }));
            } else {
                out.update(session, made);
            }
        }
        if state == "completed" && !replaying {
            self.compacted = true;
            tell(out, session, "status.compacted", json!({}));
        }
    }
}

/// A failed compaction says why in its title, so the reason shows without a
/// click.
fn failed_trace(id: &str, why: &str) -> Value {
    let why = why.trim();
    let line = why.split_whitespace().collect::<Vec<_>>().join(" ");
    let (title, detail) = if line.is_empty() || line == "Compaction failed" {
        ("Compaction failed".to_string(), "")
    } else if line.chars().count() <= MAX_INLINE_REASON {
        (format!("Compaction failed · {line}"), "")
    } else {
        let short = session_trace::bounded(&line, MAX_INLINE_REASON);
        (format!("Compaction failed · {short}"), why)
    };
    let id = session_trace::id(Kind::Compaction, id);
    session_trace::carrier(&id, &title, detail, true, false)
}

/// The marker an older OpenCode 2 sends, in the standard form.
fn standard_of(old: &Value) -> Option<Value> {
    let id = text(old, "messageId")?;
    let error = &old["error"];
    let state = match text(old, "status")? {
        "started" => "in_progress",
        "completed" => "completed",
        "failed" => match text(error, "type") {
            Some("aborted" | "compaction.interrupted") => "cancelled",
            _ => "failed",
        },
        _ => return None,
    };
    let mut update = json!({ "compactionId": id, "status": state });
    if let Some(reason) = text(old, "reason") {
        update["reason"] = json!(reason);
    }
    if let Some(why) = text(error, "message") {
        update["error"] = json!(why);
    }
    Some(update)
}

fn report_goal(out: &mut Out, session: &str, goal: &Value) {
    if goal.is_null() {
        return tell(out, session, "status.goal", json!({ GOAL: null }));
    }
    match Goal::of(goal) {
        Some(goal) => tell(out, session, "status.goal", json!({ GOAL: goal })),
        None => log::warn!("[acp-opencode] dropped a goal that cannot be read"),
    }
}

fn control_of(prompt: &str) -> Option<&'static str> {
    let word = prompt.trim().strip_prefix("/goal")?.trim().to_lowercase();
    ["pause", "resume", "clear"]
        .into_iter()
        .find(|control| *control == word)
}

/// What OpenCode's refusal of a goal control says of the goal it holds.
fn refusal_of(message: &str) -> Option<&'static str> {
    [
        ("No goal is set.", "none"),
        ("No active goal to pause.", "inactive"),
        ("No paused goal to resume.", "unpaused"),
    ]
    .into_iter()
    .find(|(words, _)| message.contains(words))
    .map(|(_, refusal)| refusal)
}

#[cfg(test)]
#[path = "status_tests.rs"]
mod tests;
