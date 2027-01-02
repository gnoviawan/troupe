//! Forking a Claude, Codex, OpenCode or Pi chat (`fork_session`): which chats and messages offer it.

use serde_json::Value;

use super::State;
use super::splice::SPLICE_PREFIX;
use super::types::{ChatMessage, Role, SessionStatus};
use crate::composer::doc::{Part, Pill, parse_display};
use crate::notes::{ThreadNote, find_note};
use crate::settings::account_chip::{CLAUDE_CONFIG_ID, CODEX_CONFIG_ID};

/// The key under `capabilities._meta` where the host notes that an agent can fork.
const FORK_META_KEY: &str = "troupe/fork";
pub const PI_CONFIG_ID: &str = "acp-registry:pi-acp";

pub const BUSY: &str = "Wait until this reply finishes.";

/// What an agent offers for forking.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ForkSupport {
    /// It can also fork before one message.
    pub at_message: bool,
}

/// What `capabilities` advertise.
#[must_use]
pub fn fork_support(capabilities: &Value) -> Option<ForkSupport> {
    let fork = capabilities.get("_meta")?.get(FORK_META_KEY)?;
    let says = |key: &str| fork.get(key).and_then(Value::as_bool) == Some(true);
    says("supported").then(|| ForkSupport { at_message: says("atMessage") })
}

/// The messages of one chat that a fork can start before.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ForkPoints {
    /// The index of the first message that has history of this chat before it.
    from: usize,
    /// Turns whose prompt the host does not hold.
    unheld: Vec<String>,
}

impl ForkPoints {
    /// Whether a fork can start before `message`, the chat's message at `index`.
    #[must_use]
    pub fn offers(&self, index: usize, message: &ChatMessage) -> bool {
        index >= self.from
            && super::queries::own_prompt(message)
            && held_id(message)
            && !message.id.strip_prefix("turn:").is_some_and(|turn| self.unheld.iter().any(|u| u == turn))
    }
}

fn held_id(message: &ChatMessage) -> bool {
    message.id.starts_with("turn:") || message.id.starts_with("user:seq-")
}

/// The text of `message` for the composer of its fork. A note belongs to the chat it was
/// written in, so its pill becomes the note's text.
#[must_use]
pub fn fork_draft(message: &ChatMessage, notes: &[ThreadNote]) -> String {
    let text: String = message
        .blocks
        .iter()
        .filter(|block| block.get("type").and_then(Value::as_str) == Some("text"))
        .filter_map(|block| block.get("text").and_then(Value::as_str))
        .collect();
    let text = super::transcript::strip_handoff_preamble(&text).unwrap_or_default();
    if !text.contains(crate::composer::doc::NOTE_START) {
        return text;
    }
    let mut doc = parse_display(&text);
    for part in &mut doc.parts {
        let Part::Pill(Pill::Note { title, note_id }) = part else { continue };
        let body = match find_note(notes, note_id) {
            Some(note) if note.excerpt.is_some() && !note.comment.trim().is_empty() => format!("{}\n\n{}", note.body(), note.comment),
            Some(note) => note.body().to_owned(),
            None => title.clone(),
        };
        *part = match crate::composer::wire::create_context(&body, None) {
            Some(context) => Part::Pill(Pill::Context { text: context.text, language: context.language }),
            None => Part::Text(String::new()),
        };
    }
    doc.display_text()
}

impl State {
    fn capabilities_of(&self, agent_id: &str) -> Option<&Value> {
        self.agents.get(agent_id)?.get("capabilities").filter(|caps| caps.is_object())
    }

    /// What forking the chat offers. Its own agent's capabilities decide, else those of
    /// another agent of `config_id`. With none known, a Claude, Codex, OpenCode or Pi chat offers it and the host
    /// asks the agent.
    #[must_use]
    pub fn fork_support(&self, session_id: &str, config_id: Option<&str>) -> Option<ForkSupport> {
        if super::launch_failed::is_launch_placeholder(session_id)
            || self.is_failed_launch(session_id)
            || self.book.ephemeral_sessions.contains(session_id)
            || self.launching_session_ids.contains_key(session_id)
            || self.went_on_elsewhere(session_id)
        {
            return None;
        }
        let own = self.sessions.get(session_id).and_then(|s| self.capabilities_of(&s.agent_id));
        let sibling = || {
            let config = config_id?;
            self.config_to_live_agent
                .iter()
                .filter(|(key, _)| key.split('\0').next() == Some(config))
                .find_map(|(_, agent)| self.capabilities_of(agent.as_str()?))
        };
        match own.or_else(sibling) {
            Some(caps) => fork_support(caps),
            None if matches!(config_id, Some(CLAUDE_CONFIG_ID | CODEX_CONFIG_ID | PI_CONFIG_ID)) => Some(ForkSupport { at_message: true }),
            None => config_id.filter(|config| self.opencode_config(config)).map(|_| ForkSupport { at_message: false }),
        }
    }

    fn went_on_elsewhere(&self, session_id: &str) -> bool {
        self.agent_switches
            .get(session_id)
            .and_then(|switches| switches.last())
            .and_then(|last| last.get("newSessionId")?.as_str())
            .is_some_and(|next| !next.is_empty() && next != session_id)
    }

    /// Why the whole chat cannot be forked now.
    #[must_use]
    pub fn fork_blocked_reason(&self, session_id: &str) -> Option<&'static str> {
        let session = self.sessions.get(session_id)?;
        if self.switches_here(session_id) || self.is_reloading(session_id) || self.is_retrying_crashed(session_id) {
            return Some("This chat is moving to another agent.");
        }
        let queued = session.status == SessionStatus::Active && self.prompt_queues.get(session_id).is_some_and(|queue| !queue.is_empty());
        if session.turn_busy() || queued {
            return Some(BUSY);
        }
        let messages = self.messages.get(session_id).map_or(&[][..], Vec::as_slice);
        let empty = !messages.iter().any(|m| m.role == Role::User && !m.id.starts_with(SPLICE_PREFIX));
        (empty && !self.history_cut(session_id)).then_some("This chat has no messages to fork yet.")
    }

    /// Where a fork of the chat can start.
    #[must_use]
    pub fn fork_points(&self, session_id: &str) -> ForkPoints {
        let messages = self.messages.get(session_id).map_or(&[][..], Vec::as_slice);
        let refused = &self.book.reconcile.refused;
        let mut unheld: Vec<String> = Vec::new();
        if !refused.is_empty() {
            unheld.extend(messages.iter().filter_map(|m| m.id.strip_prefix("turn:")).filter(|t| refused.contains(*t)).map(str::to_owned));
        }
        let own = messages.iter().position(|m| !m.id.starts_with(SPLICE_PREFIX)).unwrap_or(messages.len());
        let from = if own == 0 && self.history_cut(session_id) {
            0
        } else {
            let first = messages[own..].iter().position(|m| {
                m.role == Role::User && !m.id.strip_prefix("turn:").is_some_and(|t| refused.contains(t))
            });
            first.map_or(messages.len(), |first| own + first + 1)
        };
        ForkPoints { from, unheld }
    }

    /// The message `id` of the chat, when a fork can start before it.
    #[must_use]
    pub fn fork_point(&self, session_id: &str, id: &str) -> Option<&ChatMessage> {
        let messages = self.messages.get(session_id)?;
        let index = messages.iter().rposition(|m| m.id == id)?;
        self.fork_points(session_id).offers(index, &messages[index]).then(|| &messages[index])
    }
}

#[cfg(test)]
#[path = "fork_tests.rs"]
mod tests;
