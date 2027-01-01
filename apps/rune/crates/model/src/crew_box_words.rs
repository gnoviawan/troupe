//! The line under a message box: who gets the words, and what they wait for.

use crate::crew_hearing::{who, Hears};
use crate::crew_room_words::name_list;

/// What a press on "+" says in a group, and a file that is pasted or dropped there.
pub const ONLY_WORDS: &str = "Only words can be sent to a group for now.";

/// Whom to write to when nobody would get the message.
pub const NAME_SOMEBODY: &str = "Write @ and a name.";

/// The buttons for the last message to a group, and for its words once they are back.
pub const TAKE_BACK: &str = "Take it back";
pub const STOP_AND_EDIT: &str = "Stop and edit";
pub const ADD_BACK: &str = "Add to your message";
pub const LEAVE_OUT: &str = "Leave this out";

/// A message went out twice, and between the two somebody took it back.
pub const TAKEN_ELSEWHERE: &str =
    "This was taken back on another device. Send it again if you want it there.";

/// Why the last message stays in the group. `read_by` are those who have it; nobody when the
/// computer cannot take one back.
#[must_use]
pub fn stays(read_by: &[&str]) -> String {
    let has = match read_by {
        [] => return "It stays in the group.".to_owned(),
        [_] => "has",
        _ => "have",
    };
    let who = who(read_by);
    format!("{who} {has} read it already. It stays in the group.")
}

/// The same in short, for a phone where that takes more than its one line.
#[must_use]
pub fn stays_short(read_by: &[&str]) -> String {
    match read_by {
        [] => stays(read_by),
        _ => format!("{} read it, so it stays", who(read_by)),
    }
}

/// What a teammate's chat does with a message sent now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chat {
    Ready,
    /// The teammate works.
    Busy,
    /// A question or a request waits for the person.
    NeedsYou,
    Closed,
    /// It opens again, and long enough to say so.
    Opening,
}

/// Under a teammate's box.
#[must_use]
pub fn chat(name: &str, chat: Chat) -> String {
    match chat {
        Chat::Ready => format!("Goes to {name}"),
        Chat::Busy => format!("{name} is working. What you send waits."),
        Chat::NeedsYou => format!("{name} needs you first. What you send waits."),
        Chat::Closed => format!("{name}'s chat was closed. Write to go on."),
        Chat::Opening => format!("Opening {name}'s chat. What you send waits."),
    }
}

/// The same in short, for either kind of chat.
#[must_use]
pub fn chat_short(name: &str, state: Chat) -> String {
    match state {
        Chat::Ready => chat(name, state),
        Chat::Busy => format!("Waits until {name} is done"),
        Chat::NeedsYou => format!("{name} needs you first"),
        Chat::Closed => "Closed. Write to go on.".to_owned(),
        Chat::Opening => "Opening. What you send waits.".to_owned(),
    }
}

/// The same under a chat that is not the one they have with the person, such as a routine's.
#[must_use]
pub fn other_chat(name: &str, state: Chat) -> String {
    match state {
        Chat::Ready => format!("Goes to {name}, in this chat"),
        Chat::Closed => "This chat was closed. Write to go on.".to_owned(),
        Chat::Opening => "Opening this chat. What you send waits.".to_owned(),
        Chat::Busy | Chat::NeedsYou => chat(name, state),
    }
}

/// Under a group's box. `named` are the people the draft names, else `hears` says who gets it. `busy`
/// are those of them who work now. Where everybody hears it they only read it after that.
#[must_use]
pub fn group(named: &[&str], hears: Hears<'_>, busy: &[&str], paused: bool) -> String {
    let goes = match (named, hears) {
        ([], Hears::Nobody) => return format!("Nobody gets this yet. {NAME_SOMEBODY}"),
        ([], Hears::Everyone) => "Everyone reads it, and whoever it fits answers".to_owned(),
        ([], Hears::Lead(lead)) => format!("{lead} picks who answers"),
        _ => format!("Goes to {}", name_list(named)),
    };
    let heard = is_heard(named, hears);
    let wait = match busy {
        [] => None,
        [one] if heard => Some(format!("{one} is busy and reads it after that.")),
        [one] => Some(format!("{one} is busy and gets to it after that.")),
        more if heard => Some(format!("{} are busy and read it after that.", who(more))),
        more => Some(format!(
            "{} are busy and get to it after that.",
            who(more)
        )),
    };
    let paused = paused.then(|| "While your crew is paused, nobody passes work on.".to_owned());
    let more: Vec<String> = wait.into_iter().chain(paused).collect();
    if more.is_empty() {
        goes
    } else {
        format!("{goes}. {}", more.join(" "))
    }
}

/// The same in short: what the words wait for goes before who gets them, whom the draft names.
#[must_use]
pub fn group_short(named: &[&str], hears: Hears<'_>, busy: &[&str], paused: bool) -> String {
    if named.is_empty() && hears == Hears::Nobody {
        return NAME_SOMEBODY.to_owned();
    }
    match busy {
        [] if is_heard(named, hears) => "Everyone reads it".to_owned(),
        [one] if is_heard(named, hears) => format!("{one} reads it later"),
        more if is_heard(named, hears) => format!("{} read it later", who(more)),
        [] if paused => "Paused, nobody passes it on".to_owned(),
        [] => group(named, hears, busy, paused),
        [one] => format!("{one} gets it later"),
        more => format!("{} get it later", who(more)),
    }
}

/// Everybody reads the message, and nobody has to answer it.
fn is_heard(named: &[&str], hears: Hears<'_>) -> bool {
    named.is_empty() && hears == Hears::Everyone
}

#[cfg(test)]
#[path = "crew_box_words_tests.rs"]
mod tests;
