//! The line under a message box: who gets the words, and what they wait for.

use crate::crew_room_words::name_list;

/// What a press on "+" says in a group, and a file that is pasted or dropped there.
pub const ONLY_WORDS: &str = "Only words can be sent to a group for now.";

/// Whom to write to when nobody would get the message.
pub const NAME_SOMEBODY: &str = "Write @ and a name.";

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

/// Under a group's box. `named` are the people the draft names, else `lead` picks. `busy` are
/// those of them who work now.
#[must_use]
pub fn group(named: &[&str], lead: Option<&str>, busy: &[&str], paused: bool) -> String {
    let who = match (named, lead) {
        ([], None) => return format!("Nobody gets this yet. {NAME_SOMEBODY}"),
        ([], Some(lead)) => format!("{lead} picks who answers"),
        _ => format!("Goes to {}", name_list(named)),
    };
    let wait = match busy {
        [] => None,
        [one] => Some(format!("{one} is busy and gets to it after that.")),
        more => Some(format!(
            "{} are busy and get to it after that.",
            name_list(more)
        )),
    };
    let paused = paused.then(|| "While your crew is paused, nobody passes work on.".to_owned());
    let more: Vec<String> = wait.into_iter().chain(paused).collect();
    if more.is_empty() {
        who
    } else {
        format!("{who}. {}", more.join(" "))
    }
}

#[cfg(test)]
#[path = "crew_box_words_tests.rs"]
mod tests;
