//! The prompt an agent predicts the user will send next (`prompt-suggestion-store.ts`): the
//! host's `prompt_suggestions` event (ACP `prompt_suggestions_update`) holds one per chat, and
//! the empty composer offers it while the chat is idle. Live only: never persisted.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::acp::types::Session;

/// One chat's predicted next prompt (`HeldPromptSuggestion`). `turn_id` is the chat's
/// `latestPromptTurnId` when it arrived: once the user sends another prompt the chat moved
/// past the point the agent predicted from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Held {
    pub agent_id: String,
    pub text: String,
    pub turn_id: Option<String>,
}

/// A `prompt_suggestions` payload: the agent, the chat and its suggestions' texts, most
/// likely first. `None` for a payload of the wrong shape.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Update {
    pub agent_id: String,
    pub session_id: String,
    pub texts: Vec<String>,
}

pub fn parse(payload: &Value) -> Option<Update> {
    let field = |key: &str| payload.get(key).and_then(Value::as_str).map(str::to_owned);
    let texts = payload
        .get("suggestions")?
        .as_array()?
        .iter()
        .filter_map(|s| s.get("text").and_then(Value::as_str).map(str::to_owned))
        .collect();
    Some(Update { agent_id: field("agentId")?, session_id: field("sessionId")?, texts })
}

fn latest_turn(session: &Session) -> Option<String> {
    session.rest.get("latestPromptTurnId").and_then(Value::as_str).map(str::to_owned)
}

/// `applyPromptSuggestions`: the update's first non-blank suggestion replaces the chat's, and
/// an empty list withdraws it. A list from an agent the chat no longer runs on, or for a chat
/// this client does not hold, changes nothing. Returns whether the holds changed.
pub fn apply(held: &mut BTreeMap<String, Held>, update: &Update, session: Option<&Session>) -> bool {
    let Some(session) = session.filter(|s| s.agent_id == update.agent_id) else {
        return false;
    };
    match update.texts.iter().map(|t| t.trim()).find(|t| !t.is_empty()) {
        Some(text) => {
            let hold = Held { agent_id: update.agent_id.clone(), text: text.to_owned(), turn_id: latest_turn(session) };
            held.insert(update.session_id.clone(), hold);
            true
        }
        None => held.remove(&update.session_id).is_some(),
    }
}

/// `offeredPromptSuggestion`: the held suggestion while the chat is idle, still runs on the
/// agent that predicted it, and has sent no prompt since.
pub fn offered<'a>(hold: Option<&'a Held>, session: Option<&Session>) -> Option<&'a str> {
    let (hold, session) = (hold?, session?);
    if session.agent_id != hold.agent_id || latest_turn(session) != hold.turn_id || session.turn_busy() {
        return None;
    }
    Some(&hold.text)
}

/// The app setting that turns suggestions off (#3010). The host reads it when an agent starts.
/// It has no entry in the defaults, which are React's: absent means on.
pub const SETTING: &str = "promptSuggestions";

/// Whether the user wants suggestions.
#[must_use]
pub fn enabled(settings: &crate::settings::State) -> bool {
    settings.get(SETTING) != &serde_json::Value::Bool(false)
}

#[cfg(test)]
#[path = "prompt_suggestion_tests.rs"]
mod tests;
