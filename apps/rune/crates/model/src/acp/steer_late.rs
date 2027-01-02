//! Steers beyond the ported store: the sender's own blocks, a steer that has to wait, a steer
//! the host got no answer for, and the bubble of an OpenCode steer the host records after the
//! message that was streaming.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::types::{ChatMessage, Object, Role};
use super::{Effect, Env, State};

/// The message of the host's `outcome_unknown` for a steer the agent did not answer
/// (`web::steer_turn::UNANSWERED`).
pub const UNANSWERED: &str = "the agent did not answer the steer";

const KEPT: usize = 32;
/// On a bubble drawn before the host recorded it: the `messageId` it follows.
const FOLLOWS: &str = "steerFollows";
/// On a parked steer the host got no answer for.
const HELD: &str = "steerUnanswered";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LateSteers {
    /// What this client sent under `session|steerId`, oldest first.
    sent: Vec<(String, Value)>,
}

fn key(session: &str, steer: &str) -> String {
    format!("{session}|{steer}")
}

fn blocks_of(item: &Value, field: &str) -> Option<Vec<Value>> {
    item.get(field).and_then(Value::as_array).cloned()
}

/// Whether `message` is input steered into a running turn.
#[must_use]
pub fn is_steered(message: &ChatMessage) -> bool {
    message.role == Role::User && message.rest.get("steered").and_then(Value::as_bool) == Some(true)
}

impl LateSteers {
    pub(super) fn sent(&mut self, session: &str, steer: &str, item: &Value) {
        if steer.is_empty() {
            return;
        }
        let key = key(session, steer);
        self.sent.retain(|(k, _)| *k != key);
        if self.sent.len() >= KEPT {
            self.sent.remove(0);
        }
        self.sent.push((key, item.clone()));
    }

    pub(super) fn forget(&mut self, session: &str, steer: &str) {
        let key = key(session, steer);
        self.sent.retain(|(k, _)| *k != key);
    }

    /// The blocks the sender of this steer had, when the host's echo lost one to the live
    /// clamp.
    pub(super) fn own_blocks(&mut self, session: &str, steer: Option<&str>, echo: &[Value]) -> Option<Vec<Value>> {
        let key = key(session, steer?);
        let at = self.sent.iter().position(|(k, _)| *k == key)?;
        let (_, item) = self.sent.remove(at);
        let clamped = echo.iter().any(|b| super::pdf_block::prompt_block(b.clone()) != *b);
        if !clamped {
            return None;
        }
        blocks_of(&item, "displayBlocks").or_else(|| blocks_of(&item, "blocks")).filter(|b| !b.is_empty())
    }
}

/// Mark a parked steer as one the host got no answer for.
pub(super) fn unanswered(mut item: Value) -> Value {
    item[HELD] = json!(true);
    item
}

impl State {
    /// Whether a steer that was not taken waits in the queue: OpenCode's chat is still busy.
    pub(super) fn steer_waits_here(&self, session: &str) -> bool {
        self.sessions.get(session).is_some_and(|s| s.turn_busy())
            && self.is_opencode(session)
            && !self.book.send_now.contains_key(session)
    }

    /// A steer OpenCode did not take waits at the head of the queue, where the user sees it.
    pub(super) fn steer_waits(&mut self, session: &str, item: Value, fx: &mut Vec<Effect>) {
        self.book.late_steers.forget(session, item.get("id").and_then(Value::as_str).unwrap_or_default());
        fx.push(Effect::info("acp-store:prompt-steer", format!("[acp-opencode] steer into chat {session} waits in the queue")));
        self.prompt_queues.entry(session.to_owned()).or_default().insert(0, item);
    }

    /// Before a flush: steers the host got no answer for go back to the queue and stay there
    /// for the user to decide. A late `user_steer` still takes them out. True when the queue
    /// holds.
    pub(super) fn hold_unanswered_steers(&mut self, session: &str, fx: &mut Vec<Effect>) -> bool {
        let Some(parked) = self.book.parked_steers.get_mut(session) else { return false };
        let (mut held, rest): (Vec<Value>, Vec<Value>) = std::mem::take(parked).into_iter().partition(|i| i.get(HELD).is_some());
        *parked = rest;
        if held.is_empty() {
            return false;
        }
        if parked.is_empty() {
            self.book.parked_steers.remove(session);
        }
        for item in &mut held {
            if let Some(item) = item.as_object_mut() {
                item.remove(HELD);
            }
        }
        self.prompt_queues.entry(session.to_owned()).or_default().splice(0..0, held);
        fx.push(Effect::warn("acp-store:prompt-steer", format!("A steer into chat {session} got no answer; it waits in the queue")));
        fx.push(Effect::Toast {
            level: "warning".into(),
            message: "Your message may have arrived".into(),
            detail: Some("The agent did not answer. The message is in the queue. Check the chat before you send it again.".into()),
        });
        true
    }

    /// OpenCode took the steer and the host records it after the streaming message: draw the
    /// bubble now.
    pub(super) fn show_steer_early(&mut self, session: &str, steer: &str, item: &Value, env: &Env<'_>) {
        if steer.is_empty() || !self.is_opencode(session) {
            return;
        }
        let id = format!("steer:{steer}");
        let guard = self.read_only_guard(session);
        let tools = self.tool_calls.get(session).map_or(&[][..], Vec::as_slice);
        let Some(list) = self.messages.get(session) else { return };
        if list.iter().any(|m| m.id == id) {
            return;
        }
        let Some(at) = list.iter().rposition(|m| m.rest.get(FOLLOWS).is_none()) else { return };
        let open = &list[at];
        let Some(follows) = open.message_id.clone().filter(|m| !m.is_empty() && open.role != Role::User) else { return };
        if tool_after(tools, open) {
            return;
        }
        let blocks = match blocks_of(item, "displayBlocks") {
            Some(blocks) => blocks,
            None => super::wire_display::wire_blocks_to_display_with_skills(blocks_of(item, "blocks").unwrap_or_default()).0,
        };
        if blocks.is_empty() {
            return;
        }
        // Until the host stamps it, it stands where the message before it does.
        let host_seq = list.iter().rev().find_map(|m| m.host_seq);
        let seq = self.book.next_seq();
        let mut rest = Object::new();
        rest.insert("steered".into(), json!(true));
        rest.insert(FOLLOWS.into(), json!(follows));
        self.messages.entry(session.to_owned()).or_default().push(ChatMessage {
            id,
            role: Role::User,
            blocks,
            streaming: false,
            timestamp: env.now,
            seq: Some(seq),
            host_seq,
            message_id: None,
            read_only_guard: guard,
            rest,
        });
    }
}

fn tool_after(tools: &[Object], message: &ChatMessage) -> bool {
    message.seq.is_some_and(|seq| tools.iter().any(|t| t.get("seq").and_then(Value::as_f64).is_some_and(|t| t > seq)))
}

/// The host recorded the steer `id`. True when its bubble was drawn early.
pub(super) fn stamp_early(list: &mut [ChatMessage], id: &str, host_seq: Option<f64>) -> bool {
    let Some(message) = list.iter_mut().rev().find(|m| m.id == id) else { return false };
    if message.rest.remove(FOLLOWS).is_none() {
        return false;
    }
    message.host_seq = host_seq.or(message.host_seq);
    true
}

/// The message before early steer bubbles that a chunk of `message_id` continues.
pub(super) fn continued<'a>(
    messages: &'a mut BTreeMap<String, Vec<ChatMessage>>,
    tools: Option<&Vec<Object>>,
    session: &str,
    role: Role,
    message_id: Option<&str>,
) -> Option<&'a mut ChatMessage> {
    let message_id = message_id.filter(|m| !m.is_empty())?;
    let list = messages.get_mut(session)?;
    if list.last()?.rest.get(FOLLOWS)?.as_str() != Some(message_id) {
        return None;
    }
    let at = list.iter().rposition(|m| m.rest.get(FOLLOWS).is_none())?;
    let open = &mut list[at];
    let tools = tools.map_or(&[][..], Vec::as_slice);
    (open.role == role && open.message_id.as_deref() == Some(message_id) && !tool_after(tools, open)).then_some(open)
}

#[cfg(test)]
#[path = "steer_late_tests.rs"]
mod tests;
