//! What the host writes in a member's own chat to start a turn: a routine's run, a message in a
//! group, a hand-off and its answers. The message's id says who wrote it, never its text: a
//! person can type "From Nina" too.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Routine,
    Group,
    /// "From Nina · Shop team", "Replies · Raka, Bima", and what else the crew's own turns say.
    HandOff,
}

impl Kind {
    /// The kind in a word. None where the post's own line says it.
    #[must_use]
    pub fn word(self) -> Option<&'static str> {
        match self {
            Kind::Routine => Some("Routine"),
            Kind::Group => Some("Group"),
            Kind::HandOff => None,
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
    let of = |host: &str, person: &str| id.starts_with(host) && !id.starts_with(person);
    of("turn:crew-", "turn:crew-edit-") || of("turn:routine-", "turn:routine-ask-")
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
    let (name, body) = text.trim().split_once('\n').unwrap_or((text.trim(), ""));
    (!name.is_empty()).then_some(Post { kind: Kind::HandOff, name: name.trim(), body: body.trim() })
}

#[cfg(test)]
#[path = "crew_posts_tests.rs"]
mod tests;
