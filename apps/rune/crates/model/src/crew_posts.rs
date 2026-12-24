//! What the host writes in a member's own chat to start a turn: a routine's run, a message in a
//! group, a hand-off and its answers, an idea the person started. The message's id says who wrote it, never its text: a
//! person can type "From Nina" too.

use crate::acp::older_band::{SpliceOrigin, splice_origin};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Routine,
    Group,
    /// "From Nina · Shop team", "Replies · Raka, Bima", and what else the crew's own turns say.
    HandOff,
    /// An idea the person started. Its words can be the person's own by then.
    Idea,
    /// The chat went on by itself after a limit: on another account, or once the limit reset.
    Notice,
    /// News from the member's sub-agents.
    SubAgents,
}

impl Kind {
    /// The kind in a word. None where the post's own line says it.
    #[must_use]
    pub fn word(self) -> Option<&'static str> {
        match self {
            Kind::Routine => Some("Routine"),
            Kind::Group => Some("Group"),
            Kind::Idea => Some("Idea"),
            Kind::HandOff | Kind::Notice | Kind::SubAgents => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Post<'a> {
    pub kind: Kind,
    /// The routine or the group, or a hand-off's first line.
    pub name: &'a str,
    /// What is under it.
    pub body: &'a str,
}

/// Whether the host wrote the message with this id. An edited approval and a sentence for a new
/// routine go through the host too, but they are the person's own words.
#[must_use]
pub fn by_host(id: &str) -> bool {
    let origin = splice_origin(id);
    let id = own_id(id, origin.as_ref());
    let of = |host: &str, person: &str| id.starts_with(host) && !id.starts_with(person);
    // `idea-<ideaId>`, and `idea-<ideaId>-<n>` after n starts that were stopped.
    of("turn:crew-", "turn:crew-edit-") || of("turn:routine-", "turn:routine-ask-") || id.starts_with("turn:idea-")
}

/// The id a message had when it was written: an agent switch puts a prefix on it.
fn own_id<'a>(id: &'a str, origin: Option<&'a SpliceOrigin>) -> &'a str {
    origin.map_or(id, |origin| &origin.original_id)
}

fn is_notice(id: &str) -> bool {
    ["turn:claude-limit-", "turn:codex-limit-", "turn:antigravity-limit-"].iter().any(|start| id.starts_with(start))
}

/// Whether the message with this id must not go again as the person's own words: the host's post,
/// and in a member's chat also its notice after a limit. An ordinary chat keeps Retry and ArrowUp
/// on the notice, which only asks the agent to go on.
#[must_use]
pub fn not_typed(id: &str, member_chat: bool) -> bool {
    let origin = splice_origin(id);
    by_host(id) || member_chat && is_notice(own_id(id, origin.as_ref()))
}

/// The host's own word that the chat went on after a limit, which can be in any chat.
#[must_use]
pub fn notice<'a>(id: &str, text: &'a str) -> Option<Post<'a>> {
    let origin = splice_origin(id);
    if !is_notice(own_id(id, origin.as_ref())) {
        return None;
    }
    // "Troupe moved this chat from Claude account Work to Home because Work reached its limit."
    let text = text.trim();
    let (name, body) = text.split_once(" because ").map_or((text, ""), |(name, _)| (name, text));
    (!name.is_empty()).then_some(Post { kind: Kind::Notice, name, body })
}

/// The host's post in the message `id` with this text. None for a person's.
#[must_use]
pub fn read<'a>(id: &str, text: &'a str) -> Option<Post<'a>> {
    if !by_host(id) {
        return None;
    }
    if let Some((name, body)) = crate::crew_routines::chat_marker(text) {
        return Some(Post { kind: Kind::Routine, name, body });
    }
    if let Some((name, body)) = crate::crew_rooms::chat_marker(text) {
        return Some(Post { kind: Kind::Group, name, body });
    }
    if let Some((name, body)) = crate::crew_initiative::chat_marker(text) {
        return Some(Post { kind: Kind::Idea, name, body });
    }
    let (name, body) = text.trim().split_once('\n').unwrap_or((text.trim(), ""));
    (!name.is_empty()).then_some(Post { kind: Kind::HandOff, name: name.trim(), body: body.trim() })
}

#[cfg(test)]
#[path = "crew_posts_tests.rs"]
mod tests;
