//! ACP prompt suggestions: the prompt an agent predicts the user will send
//! next (RFD "Prompt Suggestions", `prompt_suggestions_update`).
//!
//! The host advertises `clientCapabilities.session.promptSuggestions` in
//! `initialize`; agents that predict (Claude Agent ACP 0.109+) then send a
//! `session/update` whose `update.sessionUpdate` is
//! `"prompt_suggestions_update"`. The `agent-client-protocol` schema has that
//! variant only behind `unstable_prompt_suggestions`, which the host leaves
//! off, so the typed handler cannot parse it: the driver's raw
//! router hands every `session/update` to [`deliver_prompt_suggestions`]
//! first, and a match is claimed here.
//!
//! A suggestion is an offer for the user's next prompt, never part of the
//! conversation: the event is live only (not durable, not replayed from
//! disk), and the clients decide whether to show it. v1 offers text-only
//! suggestions; one with any other block is skipped whole, because dropping a
//! block would change what the prompt asks for.

use std::sync::Arc;

use serde::Serialize;
use serde_json::Value;

use crate::acp::config::{AgentId, SessionId};
use crate::acp::events::EVENT_PROMPT_SUGGESTIONS;
use crate::web::EventSink;

/// The `sessionUpdate` discriminator of the update.
const UPDATE_KIND: &str = "prompt_suggestions_update";

/// One offered prompt: its text, ready for the composer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptSuggestion {
    pub text: String,
}

/// Payload of [`EVENT_PROMPT_SUGGESTIONS`]: the session's whole current list,
/// most likely first. An empty list withdraws the suggestions a client holds.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptSuggestionsEvent {
    pub agent_id: AgentId,
    pub session_id: SessionId,
    pub suggestions: Vec<PromptSuggestion>,
}

/// A parsed `prompt_suggestions_update`.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct ParsedSuggestions {
    pub(super) session_id: String,
    pub(super) suggestions: Vec<PromptSuggestion>,
    /// Suggestions dropped because they were blank or held a block that is
    /// not text.
    pub(super) skipped: usize,
}

/// Parse raw `session/update` params. `None` when they are not a
/// `prompt_suggestions_update` (every other update passes on unchanged) or
/// carry no session id.
pub(super) fn parse(params: &Value) -> Option<ParsedSuggestions> {
    let update = params.get("update")?;
    if update.get("sessionUpdate").and_then(Value::as_str) != Some(UPDATE_KIND) {
        return None;
    }
    let session_id = params.get("sessionId").and_then(Value::as_str)?.to_string();
    let entries = update
        .get("suggestions")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let mut suggestions = Vec::new();
    let mut skipped = 0;
    for entry in entries {
        match suggestion_text(entry) {
            Some(text) => suggestions.push(PromptSuggestion { text }),
            None => skipped += 1,
        }
    }
    Some(ParsedSuggestions {
        session_id,
        suggestions,
        skipped,
    })
}

/// The text of one suggestion: its `prompt` blocks joined, trimmed. `None`
/// when `prompt` is missing or empty, holds a block that is not text, or
/// joins to blank text.
fn suggestion_text(entry: &Value) -> Option<String> {
    let blocks = entry.get("prompt")?.as_array()?;
    if blocks.is_empty() {
        return None;
    }
    let mut text = String::new();
    for block in blocks {
        if block.get("type").and_then(Value::as_str) != Some("text") {
            return None;
        }
        text.push_str(block.get("text").and_then(Value::as_str)?);
    }
    let text = literal(&text);
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

/// `text` without the characters both composers read as pill markup: the
/// Private Use Area, where the skill, command, file, context, conversation,
/// tool and note token delimiters live (U+E000..=U+E011 today), and the
/// U+001F field separator inside them. Without this, a suggestion holding
/// `\u{E00A}label\u{1F}chat-id\u{E00B}` would fill the draft as a pill for
/// another chat and send that chat's transcript. A suggestion is plain text
/// the user can read before sending, so nothing legitimate is lost.
fn literal(text: &str) -> String {
    text.chars()
        .filter(|c| !('\u{E000}'..='\u{F8FF}').contains(c) && *c != '\u{001F}')
        .collect()
}

/// Claim `params` when it is a `prompt_suggestions_update`: fan the parsed
/// list out as [`EVENT_PROMPT_SUGGESTIONS`] and return `true`. Any other
/// update returns `false` and is left for the next handler.
pub(super) fn deliver_prompt_suggestions(
    sinks: &[Arc<dyn EventSink>],
    agent_id: &AgentId,
    params: &Value,
) -> bool {
    let Some(parsed) = parse(params) else {
        return false;
    };
    // Counts only: a suggestion is model output drawn from the conversation,
    // so its text stays out of the logs.
    log::debug!(
        "[acp] agent {agent_id}: prompt suggestions for session {}: {} offered, {} skipped",
        crate::logging::redact_session_id(&parsed.session_id),
        parsed.suggestions.len(),
        parsed.skipped
    );
    let event = PromptSuggestionsEvent {
        agent_id: agent_id.clone(),
        session_id: SessionId::new(parsed.session_id.clone()),
        suggestions: parsed.suggestions,
    };
    crate::acp::events::fan_out(
        sinks,
        Some(parsed.session_id.as_str()),
        EVENT_PROMPT_SUGGESTIONS,
        &event,
    );
    true
}

/// Advertise `clientCapabilities.session.promptSuggestions: {}` on a
/// serialized `initialize` request. Agents that do not know the capability
/// ignore it; the ones that do only predict for a client that has it.
pub(super) fn advertise_prompt_suggestions(initialize: &mut Value) {
    let Some(caps) = initialize
        .get_mut("clientCapabilities")
        .and_then(Value::as_object_mut)
    else {
        return;
    };
    let session = caps
        .entry("session")
        .or_insert_with(|| serde_json::json!({}));
    if !session.is_object() {
        *session = serde_json::json!({});
    }
    if let Some(session) = session.as_object_mut() {
        session.insert("promptSuggestions".to_string(), serde_json::json!({}));
    }
}

/// The app setting (`settings/app`) that turns suggestions off (#3010).
const SETTING: &str = "promptSuggestions";
const SETTINGS_KEY: &str = "shared/lww/settings/app";

/// Whether the user wants suggestions. On unless the setting says off.
fn enabled() -> bool {
    let Some(host) = crate::acp::host_mcp::mcp_install::live() else {
        return true;
    };
    match host.store().peek(SETTINGS_KEY) {
        Ok(stored) => stored.is_none_or(|stored| left_on(&stored)),
        Err(error) => {
            log::warn!("[acp] the prompt suggestions setting is unreadable: {error}");
            true
        }
    }
}

pub(super) fn left_on(stored: &Value) -> bool {
    stored["data"][SETTING] != false
}

/// Whether to advertise suggestions to `agent_id`, which starts now. An agent
/// keeps what it was told at its start.
pub(super) fn enabled_for(agent_id: &AgentId) -> bool {
    let on = enabled();
    if on {
        log::info!("[acp] agent {agent_id}: advertising prompt suggestions");
    } else {
        log::info!("[acp] agent {agent_id}: prompt suggestions are off in the settings");
    }
    on
}
