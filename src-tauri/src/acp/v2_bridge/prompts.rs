//! Prompts of one session. v2 answers a prompt when its message joins the
//! conversation and reports the end of the work apart from it; v1 answers it
//! when the work ends. So each prompt is held until then.

use std::collections::{HashMap, HashSet};

use serde_json::{json, Value};

use super::{error, result, Object};

const REQUEST_CANCELLED: i64 = -32800;
const INTERNAL_ERROR: i64 = -32603;

#[derive(Debug, Default)]
pub(super) struct Prompts {
    held: Vec<Held>,
    /// The agent said it works, and has not said it stopped.
    is_active: bool,
    /// The host sent a cancel for the work that runs or is about to.
    is_cancelling: bool,
    /// User messages that joined since the work began. An agent may report
    /// one, and even end its work, before it answers the prompt.
    joined: HashSet<String>,
    /// How the work of such a message ended. An end that spares it comes
    /// before its own.
    ended: HashMap<String, Vec<Ended>>,
}

#[derive(Debug)]
struct Held {
    id: Value,
    is_inserted: bool,
    /// The host sent a cancel after it.
    is_cancelled: bool,
}

/// The end of some work.
#[derive(Debug, Clone)]
struct Ended {
    /// The idle `state_update`.
    update: Object,
    /// The agent stopped because of a cancel. The next prompt can join before
    /// that, and it is not over.
    spares_new: bool,
}

impl Prompts {
    pub(super) fn sent(&mut self, id: Value) {
        self.held.push(Held {
            id,
            is_inserted: false,
            is_cancelled: false,
        });
    }

    pub(super) fn cancel(&mut self) {
        self.is_cancelling = self.is_working();
        for held in &mut self.held {
            held.is_cancelled = true;
        }
    }

    pub(super) fn is_working(&self) -> bool {
        self.is_active || !self.held.is_empty()
    }

    /// A user message the agent reported on its own channel.
    pub(super) fn joined(&mut self, message: &str) {
        self.joined.insert(message.to_owned());
    }

    /// The agent answered prompt `id`: its message `message` joined. The host
    /// gets an answer only when that message's work is over already.
    pub(super) fn inserted(&mut self, id: &Value, message: &str) -> Option<Value> {
        let at = self.held.iter().position(|held| held.id == *id)?;
        self.held[at].is_inserted = true;
        let mut ends = self.ended.remove(message)?.into_iter();
        let ended = ends.find(|ended| ended.ends(&self.held[at]))?;
        self.held.remove(at);
        Some(ended.answer(id, true))
    }

    /// The agent refused a prompt: its message never joined. Nothing for the
    /// host when [`Self::end_all`] answered it already.
    pub(super) fn refused(&mut self, response: Value) -> Option<Value> {
        let at = self
            .held
            .iter()
            .position(|held| held.id == response["id"])?;
        self.held.remove(at);
        self.is_cancelling &= self.is_working();
        if response["error"]["code"] == REQUEST_CANCELLED {
            return Some(cancelled(&response["id"]));
        }
        Some(response)
    }

    /// A `state_update`: the answers it gives the host.
    pub(super) fn state(&mut self, update: &Object) -> Vec<Value> {
        match update.get("state").and_then(Value::as_str) {
            Some("running" | "requires_action") => {
                self.is_active = true;
                Vec::new()
            }
            Some("idle") => self.idle(update),
            other => {
                log::debug!("[acp-v2] agent state {other:?} changes nothing");
                Vec::new()
            }
        }
    }

    fn idle(&mut self, update: &Object) -> Vec<Value> {
        let reason = update.get("stopReason").filter(|reason| !reason.is_null());
        if !self.is_active && reason.is_none() {
            // The current state again, sent when background work ends. With a
            // reason it counts: work can fail before the agent calls it
            // running, and a turn must not hang.
            return Vec::new();
        }
        self.is_active = false;
        let ended = Ended {
            update: update.clone(),
            spares_new: std::mem::take(&mut self.is_cancelling)
                && reason == Some(&json!("cancelled")),
        };
        for message in &self.joined {
            let ends = self.ended.entry(message.clone()).or_default();
            ends.push(ended.clone());
        }
        // The work of a spared message comes next, and its end counts too.
        if !ended.spares_new {
            self.joined.clear();
        }
        if self.held.iter().all(|held| held.is_inserted) {
            self.ended.clear();
        }
        let (over, held) = std::mem::take(&mut self.held)
            .into_iter()
            .partition::<Vec<_>, _>(|held| held.is_inserted && ended.ends(held));
        self.held = held;
        // The usage of the work counts once.
        let last = over.len().saturating_sub(1);
        over.iter()
            .enumerate()
            .map(|(at, held)| ended.answer(&held.id, at == last))
            .collect()
    }

    /// The session is gone: no prompt of it can end any other way.
    pub(super) fn end_all(&mut self) -> Vec<Value> {
        std::mem::take(&mut self.held)
            .iter()
            .map(|held| cancelled(&held.id))
            .collect()
    }
}

impl Ended {
    fn ends(&self, held: &Held) -> bool {
        held.is_cancelled || !self.spares_new
    }

    fn answer(&self, id: &Value, with_usage: bool) -> Value {
        let reason = self.update.get("stopReason").and_then(Value::as_str);
        if reason == Some("error") {
            return self.failure(id);
        }
        let reason = match reason {
            Some(
                known @ ("end_turn" | "max_tokens" | "max_turn_requests" | "refusal" | "cancelled"),
            ) => known,
            other => {
                log::debug!("[acp-v2] work ended with stop reason {other:?}");
                "end_turn"
            }
        };
        let mut answer = json!({ "stopReason": reason });
        if with_usage {
            if let Some(usage) = self.usage() {
                answer["usage"] = usage;
            }
            if let Some(meta) = self.update.get("_meta").filter(|meta| meta.is_object()) {
                answer["_meta"] = meta.clone();
            }
        }
        result(id, answer)
    }

    /// The connection drops an answer whose error is not well formed, and the
    /// turn would hang.
    fn failure(&self, id: &Value) -> Value {
        let details = self.update.get("error").unwrap_or(&Value::Null);
        let code = details["code"].as_i64().map(i32::try_from);
        match (code, details["message"].as_str()) {
            (Some(Ok(_)), Some(_)) => json!({ "jsonrpc": "2.0", "id": id, "error": details }),
            (_, message) => error(
                id,
                INTERNAL_ERROR,
                message.unwrap_or("The agent stopped because of an error"),
            ),
        }
    }

    /// The `usage` v1 agents put on the prompt answer. v2 has no such field;
    /// Claude still counts the turn in `_meta.quota`.
    fn usage(&self) -> Option<Value> {
        if let Some(usage) = self.update.get("usage").filter(|usage| usage.is_object()) {
            return Some(usage.clone());
        }
        let count = self.update.get("_meta")?.pointer("/quota/token_count")?;
        Some(json!({
            "totalTokens": count["totalTokens"].as_u64()?,
            "inputTokens": count["inputTokens"].as_u64()?,
            "outputTokens": count["outputTokens"].as_u64()?,
            "cachedReadTokens": count["cachedInputTokens"].as_u64().unwrap_or(0),
            "cachedWriteTokens": count["cachedWriteTokens"].as_u64().unwrap_or(0),
        }))
    }
}

fn cancelled(id: &Value) -> Value {
    result(id, json!({ "stopReason": "cancelled" }))
}
