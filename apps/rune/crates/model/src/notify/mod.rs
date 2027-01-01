//! System notifications: when a chat needs the user, a turn finished, a terminal went quiet
//! after a long run, or a terminal's process exited. Port of `lib/agent-chat-notify.ts`,
//! `lib/terminal-idle-notify.ts`, `lib/chat-notify.ts`' text rule and the decisions in
//! `hooks/use-agent-chat-notification.ts`, `use-terminal-idle-notification.ts` and
//! `use-terminal-exit-notification.ts`.
//!
//! The model decides; the app reads the state into a [`chat::Snapshot`], feeds terminal output
//! and exits in, and delivers each [`Notice`] (the desktop notify service, or the browser's
//! Notification API). Times are seconds on the caller's clock.
//!
//! React mounts `useChatNotifications` (#853) beside `useAgentChatNotification` (#865), so a
//! finished turn there can ping twice, once without the settings gate. Rune keeps the one
//! the `notifyOn*` settings gate.

pub mod chat;
pub mod terminal;
#[cfg(test)]
mod tests;

/// The longest title or body a notification shows (`MAX_NOTIFICATION_TEXT_LENGTH`).
pub const MAX_TEXT: usize = 64;

/// What a click on a notification brings forward.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// An agent chat, by session id: it opens in its own project.
    Chat(String),
    /// A terminal, by terminal id: its project shows and its tab is selected.
    Terminal(String),
    /// A group of the crew, by its id: its conversation opens.
    Group(String),
}

impl Target {
    /// The target as one string, for a notification's click payload.
    pub fn encode(&self) -> String {
        match self {
            Target::Chat(id) => format!("chat:{id}"),
            Target::Terminal(id) => format!("terminal:{id}"),
            Target::Group(id) => format!("group:{id}"),
        }
    }

    /// The inverse of [`Target::encode`].
    pub fn decode(text: &str) -> Option<Target> {
        let (kind, id) = text.split_once(':')?;
        if id.is_empty() {
            return None;
        }
        match kind {
            "chat" => Some(Target::Chat(id.to_owned())),
            "terminal" => Some(Target::Terminal(id.to_owned())),
            "group" => Some(Target::Group(id.to_owned())),
            _ => None,
        }
    }
}

/// One system notification to post.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub title: String,
    pub body: String,
    /// What a click focuses; none for a notice a click only brings the window forward for.
    pub target: Option<Target>,
    /// What the computer's push of the same news is called, so a device shows one of the two. None
    /// where the push has no name this app knows.
    pub id: Option<String>,
}

/// `sanitizeNotificationText`: line breaks become spaces, the ends are trimmed, and text
/// longer than `max` characters is cut to `max - 1` and an ellipsis.
pub fn sanitize(text: &str, max: usize) -> String {
    let mut joined = String::with_capacity(text.len());
    let mut in_break = false;
    for ch in text.chars() {
        if ch == '\r' || ch == '\n' {
            if !in_break {
                joined.push(' ');
            }
            in_break = true;
        } else {
            joined.push(ch);
            in_break = false;
        }
    }
    let trimmed = joined.trim();
    // JavaScript counts UTF-16 units; a cut never splits a character here.
    if trimmed.encode_utf16().count() <= max {
        return trimmed.to_owned();
    }
    let mut out = String::new();
    let mut units = 0;
    for ch in trimmed.chars() {
        units += ch.len_utf16();
        if units > max.saturating_sub(1) {
            break;
        }
        out.push(ch);
    }
    out.push('…');
    out
}

/// [`sanitize`] at [`MAX_TEXT`].
pub fn clean(text: &str) -> String {
    sanitize(text, MAX_TEXT)
}
