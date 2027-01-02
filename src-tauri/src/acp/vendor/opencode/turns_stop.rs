//! Stopping work outside an ACP prompt. OpenCode ignores `session/cancel`
//! there. `session/close` interrupts the work, and `session/resume` attaches
//! the session again.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::{short, Own, Turn, Turns};
use crate::acp::vendor::opencode::{notice, reply, text, text_content, Ctx, Kind, Out, Role};

/// The driver gives a cancelled turn 5 s to answer.
const ANSWER: Duration = Duration::from_secs(3);
/// After this the queued requests go on, whatever OpenCode did.
const GIVE_UP: Duration = Duration::from_secs(30);

const DIRECT: &str = "troupe-opencode-direct-";

/// Whether `frame` is a request of this stage that goes straight to
/// OpenCode. Later stages must not take its close for the end of the chat.
pub(in crate::acp::vendor::opencode) fn is_direct(frame: &Value) -> bool {
    frame["id"]
        .as_str()
        .is_some_and(|id| id.starts_with(DIRECT))
}

pub(super) struct Stop {
    /// The held reply, until the driver has it.
    reply: Option<Value>,
    answer_by: Instant,
    give_up: Instant,
    queued: Vec<Value>,
    retried: bool,
}

fn cancelled(mut frame: Value) -> Value {
    frame["result"]["stopReason"] = json!("cancelled");
    frame
}

impl Stop {
    pub(super) fn deadline(&self) -> Instant {
        if self.reply.is_some() {
            self.answer_by.min(self.give_up)
        } else {
            self.give_up
        }
    }

    pub(super) fn queue(&mut self, out: &mut Out, method: &str, frame: Value) {
        if method != "session/cancel" {
            self.queued.push(frame);
            return;
        }
        // Stop for a prompt that still waits here.
        if let Some(at) = self
            .queued
            .iter()
            .position(|f| f["method"] == "session/prompt")
        {
            let prompt = self.queued.remove(at);
            out.host.push(reply(
                prompt["id"].clone(),
                json!({ "stopReason": "cancelled" }),
            ));
        }
    }
}

impl Turn {
    fn settle_calls(&mut self, out: &mut Out, session: &str) {
        for call in self.calls.drain(..) {
            out.update(
                session,
                json!({ "sessionUpdate": "tool_call_update", "toolCallId": call, "status": "failed",
                    "content": [text_content("Cancelled")], "rawOutput": { "error": "Cancelled" } }),
            );
        }
        self.asks.clear();
    }
}

impl Turns {
    pub(super) fn cancel(
        &mut self,
        ctx: &mut Ctx,
        out: &mut Out,
        session: &str,
        frame: Value,
    ) -> Option<Value> {
        let Some(turn) = self.chats.get_mut(session) else {
            return Some(frame);
        };
        if let Some(sent) = &mut turn.sent {
            sent.cancelled = true;
            return Some(frame);
        }
        // Closing a session that never had a prompt deletes it.
        if !turn.prompted {
            return Some(frame);
        }
        let held = turn.held.take().map(|held| held.reply);
        let active = held.is_some() || turn.watch.is_some();
        if !active {
            return Some(frame);
        }
        if held.is_some() && self.role != Role::Chat {
            self.kids.lock().stop_all(ctx, out, session);
        }
        if !self.can_stop {
            self.working(ctx, out, session, false);
            if let Some(turn) = self.chats.get_mut(session) {
                turn.watch = None;
            }
            return match held {
                Some(held) => {
                    out.host.push(cancelled(held));
                    None
                }
                None => Some(frame),
            };
        }
        self.interrupt(ctx, out, session, held);
        None
    }

    pub(super) fn interrupt(
        &mut self,
        ctx: &mut Ctx,
        out: &mut Out,
        session: &str,
        held: Option<Value>,
    ) {
        log::info!(
            "[acp-opencode] stopping work outside a prompt in {}",
            short(session)
        );
        self.working(ctx, out, session, false);
        let Some(turn) = self.chats.get_mut(session) else {
            return;
        };
        turn.watch = None;
        turn.gap = false;
        turn.settle_calls(out, session);
        turn.stop = Some(Stop {
            reply: held.map(cancelled),
            answer_by: ctx.now + ANSWER,
            give_up: ctx.now + GIVE_UP,
            queued: Vec::new(),
            retried: false,
        });
        self.kids.lock().lost(ctx, out, session);
        self.direct(
            ctx,
            out,
            "session/close",
            json!({ "sessionId": session }),
            Own::Close(session.to_string()),
        );
    }

    fn direct(&mut self, ctx: &mut Ctx, out: &mut Out, method: &str, params: Value, own: Own) {
        ctx.next += 1;
        let id = json!(format!("{DIRECT}{}", ctx.next));
        self.own.insert(id.to_string(), own);
        out.agent.push(crate::acp::vendor::call(id, method, params));
    }

    fn resume(&mut self, ctx: &mut Ctx, out: &mut Out, session: &str) {
        let seen = self
            .chats
            .get(session)
            .map(|t| &t.open)
            .filter(|o| o.is_object());
        let open = seen
            .or_else(|| ctx.chats.get(session).map(|c| &c.open))
            .cloned()
            .unwrap_or_default();
        let mut params = json!({ "sessionId": session, "cwd": open["cwd"],
            "mcpServers": if open["mcpServers"].is_array() { open["mcpServers"].clone() } else { json!([]) } });
        if open["additionalDirectories"].is_array() {
            params["additionalDirectories"] = open["additionalDirectories"].clone();
        }
        self.direct(
            ctx,
            out,
            "session/resume",
            params,
            Own::Resume(session.to_string()),
        );
    }

    pub(super) fn closed(&mut self, ctx: &mut Ctx, out: &mut Out, session: &str, frame: &Value) {
        if frame.get("error").is_some() {
            log::warn!(
                "[acp-opencode] session/close failed while stopping {}",
                short(session)
            );
        }
        if self.chats.get(session).is_some_and(|t| t.stop.is_some()) {
            self.resume(ctx, out, session);
        }
    }

    pub(super) fn resumed(&mut self, ctx: &mut Ctx, out: &mut Out, session: &str, frame: &Value) {
        let Some(stop) = self.chats.get_mut(session).and_then(|t| t.stop.as_mut()) else {
            return;
        };
        if frame.get("error").is_some() {
            if !stop.retried {
                stop.retried = true;
                log::warn!(
                    "[acp-opencode] resume after stop failed in {}; trying again",
                    short(session)
                );
                return self.resume(ctx, out, session);
            }
            self.failed(out, session);
        } else {
            let options = &frame["result"]["configOptions"];
            if options.is_array() {
                out.update(
                    session,
                    json!({ "sessionUpdate": "config_option_update", "configOptions": options }),
                );
            }
            log::info!(
                "[acp-opencode] {} is attached again after stop",
                short(session)
            );
        }
        self.finish(ctx, out, session);
    }

    fn failed(&self, out: &mut Out, session: &str) {
        log::error!(
            "[acp-opencode] could not attach {} again after stop",
            short(session)
        );
        if self.role == Role::Chat {
            notice(
                out,
                session,
                Kind::Error,
                "OpenCode did not reopen this chat",
                "Reload the chat to continue.",
            );
        }
    }

    pub(super) fn stop_due(&mut self, ctx: &mut Ctx, out: &mut Out, session: &str) {
        let Some(stop) = self.chats.get_mut(session).and_then(|t| t.stop.as_mut()) else {
            return;
        };
        if stop.answer_by <= ctx.now {
            out.host.extend(stop.reply.take());
        }
        if stop.give_up <= ctx.now {
            self.failed(out, session);
            self.finish(ctx, out, session);
        }
    }

    fn finish(&mut self, ctx: &mut Ctx, out: &mut Out, session: &str) {
        let Some(turn) = self.chats.get_mut(session) else {
            return;
        };
        let Some(stop) = turn.stop.take() else { return };
        // OpenCode forwards nothing until the next prompt.
        turn.prompted = false;
        out.host.extend(stop.reply);
        for frame in stop.queued {
            let method = text(&frame, "method").unwrap_or_default().to_string();
            let next = self.take(ctx, out, &method, session, frame);
            out.agent.extend(next);
        }
    }
}
