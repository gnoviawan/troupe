//! What the crew says in the messenger by itself.

use chrono::{Local, TimeZone};

use super::routing::Nobody;
use super::{Command, Unreadable};

/// Stands in the talk before anything is written there.
pub(super) const ABOUT: &str = "Your Troupe crew. It answers while your computer is on. \
     Only the person who connected it can write here.";

/// The menu beside the field.
pub(super) const MENU: &[(Command, &str)] = &[
    (Command::Stop, "Stop what your crew does for you here"),
    (Command::Crew, "Who is on your crew"),
];

/// The last message, when the person ended the connection in Troupe.
pub(super) const FAREWELL: &str = "This is not connected any more.";

/// So many names are told.
pub(super) const MAX_NAMES: usize = 6;

/// The first message, to the one who said hello.
pub(super) fn greeting(person: &str, crew: &[String]) -> String {
    let hi = match person.split_whitespace().next() {
        Some(first) => format!("Hi {first}"),
        None => "Hi".to_string(),
    };
    let Some(someone) = crew.first() else {
        return format!("{hi}, this is your crew. Nobody is on it yet. Hire somebody in Troupe.");
    };
    format!(
        "{hi}, this is your crew: {}. Begin with a name, like this: {someone}, what came in today?",
        names(crew)
    )
}

/// "Mia, Leo and Bima", or the first ones "and 4 more".
fn names(crew: &[String]) -> String {
    let (shown, last) = match crew {
        [] => return String::new(),
        [only] => return only.clone(),
        [shown @ .., last] if crew.len() <= MAX_NAMES => (shown, last.clone()),
        _ => (
            &crew[..MAX_NAMES],
            format!("{} more", crew.len() - MAX_NAMES),
        ),
    };
    format!("{} and {last}", shown.join(", "))
}

/// The question for whom a message is. There may be `more` than have a button.
pub(super) fn for_whom(more: bool) -> &'static str {
    if more {
        "For whom is this? If it is for somebody else, write the name."
    } else {
        "For whom is this?"
    }
}

/// Stands where [`for_whom`] was asked, once that is answered.
pub(super) fn is_for(who: &str) -> String {
    format!("This is for {who}.")
}

/// Why nobody gets a message.
pub(super) fn nobody(why: &Nobody) -> String {
    match why {
        Nobody::KeepsToItself(group) => {
            format!("{group} keeps to itself. Write there in Troupe.")
        }
        Nobody::Left(Some(name)) => format!("{name} is not on your crew any more."),
        Nobody::Left(None) => "This teammate is not on your crew any more.".to_string(),
        Nobody::GroupIsGone => "This group is not there any more.".to_string(),
        Nobody::EmptyGroup(group) => format!("Nobody is in {group}."),
        Nobody::NoCrew => "Nobody is on your crew yet. Hire somebody in Troupe.".to_string(),
    }
}

/// A message, or a part of one, that `who` gets nothing of.
pub(super) fn cannot_read(who: &str, what: Unreadable) -> String {
    let does = match what {
        Unreadable::Voice => "listen to",
        Unreadable::Video => "watch",
        Unreadable::Other => "read",
    };
    format!("{who} can't {does} this yet. Please write it.")
}

pub(super) const FILE_TOO_BIG: &str = "This file is too big. Up to 10 MB works.";
pub(super) const FILE_IS_GONE: &str = "This file could not be fetched. Please send it again.";

/// `who` waits for the person, and so does what they wrote. `is_above` when
/// what was asked stands in this talk.
pub(super) fn waits_for_answer(who: &str, is_above: bool) -> String {
    let what = if is_above {
        "above"
    } else {
        "to something else"
    };
    format!("{who} waits for your answer {what}. This comes after it.")
}

/// The AI of `who` reached its limit, until `at` (epoch ms).
pub(super) fn can_go_on(who: &str, at: u64, now: i64) -> String {
    let local = |ms: i64| Local.timestamp_millis_opt(ms).single();
    let at = i64::try_from(at).ok().and_then(local);
    let Some(at) = at else {
        return format!("{who} is at a limit now. This comes after it.");
    };
    let is_today = local(now).is_some_and(|now| now.date_naive() == at.date_naive());
    let format = if is_today { "%H:%M" } else { "%H:%M on %-d %B" };
    format!("{who} can go on at {}.", at.format(format))
}

pub(super) fn did_not_work(who: &str) -> String {
    format!("That didn't work. Look at {who}'s chat in Troupe.")
}

pub(super) fn did_not_work_in(group: &str) -> String {
    format!("That didn't work. Look at {group} in Troupe.")
}

/// The AI of `who` can't ask first, and has to in a turn from here.
pub(super) fn cannot_ask(who: &str) -> String {
    format!("{who} can't ask first with this AI. Write to {who} in Troupe.")
}

/// The host stopped in the middle of a turn.
pub(super) fn was_cut_off(who: &str) -> String {
    format!("Troupe was started again while {who} worked. Ask again if you still need it.")
}

/// A changed message that was handed over already.
pub(super) fn was_read_before(who: &str) -> String {
    format!("{who} already read the first version. Write the change as a new message.")
}

/// So many messages waited a day for `who`, if that was known.
pub(super) fn gave_up(who: Option<&str>, count: usize) -> String {
    let what = match count {
        1 => "a message of yours".to_string(),
        count => format!("{count} messages of yours"),
    };
    let again = if count == 1 { "it" } else { "them" };
    let why = match who {
        Some(who) => format!("{who} did not get to {what} for a day."),
        None => format!("Nobody got {what} for a day, because it was not clear for whom."),
    };
    format!("{why} Write {again} again if you still need {again}.")
}

pub(super) const TOO_MANY: &str =
    "That is a lot at once. Your crew reads the first ones. Write the rest again later.";

/// What [`Command::Stop`] did: these stopped, and so many messages that waited
/// for them will not be read.
pub(super) fn stopped(who: &[String], dropped: usize) -> String {
    if who.is_empty() {
        return "Nobody does anything for you here right now.".to_string();
    }
    let stopped = format!("{} stopped.", names(who));
    match dropped {
        0 => stopped,
        1 => format!("{stopped} One message that waited will not be read."),
        count => format!("{stopped} {count} messages that waited will not be read."),
    }
}

/// Somebody in the answer to [`Command::Crew`].
pub(super) struct Mate {
    pub name: String,
    pub title: String,
    pub does: &'static str,
}

pub(super) const IS_FREE: &str = "free";
pub(super) const IS_AT_WORK: &str = "at work";
pub(super) const IS_PAUSED: &str = "paused";
pub(super) const WAITS_FOR_YOU: &str = "waits for your answer";
pub(super) const AT_LIMIT: &str = "waits until the AI can go on";

/// So many teammates are listed.
const MAX_LINES: usize = 30;

/// Who is there and what they do, and the groups that can be written to.
pub(super) fn crew(mates: &[Mate], groups: &[String]) -> String {
    if mates.is_empty() {
        return nobody(&Nobody::NoCrew);
    }
    let line = |mate: &Mate| match mate.title.trim() {
        "" => format!("{}: {}", mate.name, mate.does),
        title => format!("{} ({title}): {}", mate.name, mate.does),
    };
    let mut lines: Vec<String> = mates.iter().take(MAX_LINES).map(line).collect();
    if let Some(more @ 1..) = mates.len().checked_sub(MAX_LINES) {
        lines.push(format!("and {more} more"));
    }
    if !groups.is_empty() {
        lines.push(format!("Groups: {}", names(groups)));
    }
    lines.join("\n")
}

/// The end of a message whose question is over, and the notice on a late press.
pub(super) const NOT_WAITING: &str = "No longer waiting.";
/// Under a request that takes only a no here, and the notice on a yes that does
/// not count here any more.
pub(super) const OPEN_TROUPE: &str = "To say yes, open Troupe.";
/// Under what cannot be answered here at all.
pub(super) const ANSWER_IN_TROUPE: &str = "To answer, open Troupe.";
/// On the button with the link.
pub(super) const TO_TROUPE: &str = "Open Troupe";

/// Somebody waits in a group that keeps to itself. Nothing says who or for what.
pub(super) const IN_PRIVATE: &str =
    "Somebody needs you in a group that keeps to itself. Open Troupe.";
/// Instead of what was told of a group before it began to keep to itself.
pub(super) const NOW_PRIVATE: &str = "The group of this keeps to itself now.";
/// Somebody waits, and the host cannot tell whether a group that keeps to itself
/// is part of it.
pub(super) const SOMEBODY: &str = "Somebody on your crew needs you. Open Troupe.";

/// Under a request that does not stand there whole.
pub(super) const NOT_ALL: &str = "This is not all of it.";
/// Instead of a request or a question with something like a password in it.
pub(super) const HOLDS_SECRET: &str =
    "needs your answer. There is something like a password in it, so read it in Troupe.";
/// A question with fields, and an app that a teammate wants.
pub(super) const ASKS_WITH_FORM: &str = "has a question with fields to fill in.";
pub(super) const WANTS_APP: &str = "wants to add an app.";

/// Under a question that takes the person's own words.
pub(super) fn own_words(has_answers: bool) -> &'static str {
    if has_answers {
        "Or just write your answer."
    } else {
        "Just write your answer."
    }
}

/// So many more findings than stand there.
pub(super) fn more_findings(count: usize) -> String {
    let thing = if count == 1 { "thing" } else { "things" };
    format!("And {count} more {thing} to look at.")
}

/// The teammate `who` where they work for `group`.
pub(super) fn who_in(who: &str, group: &str) -> String {
    format!("{who} in {group}")
}

/// The end of a question that was answered here.
pub(super) fn answered(with: &str) -> String {
    format!("You answered: {with}")
}

/// Goes behind the outcome of a request that was answered at the computer.
pub(super) const ON_COMPUTER: &str = " · on your computer";

#[cfg(test)]
#[path = "words_tests.rs"]
mod tests;
