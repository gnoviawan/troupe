//! What a member's chat is told that begins a new topic: that there was
//! something before, and the last of it in short quotes.

use super::look_back::speaker;
use super::{asked_for, flat};
use crate::crew::rooms::store::By;
use crate::crew::secrets::contains_secret;
use crate::crew::turns::escape_troupe_tags;

/// The tag of the block.
const BLOCK: &str = "troupe-new-topic";
/// One quote, in characters.
const MAX_QUOTE: usize = 200;

/// How far a topic is when its chat is told of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Topic {
    /// Nobody wrote in it before this turn.
    Begins,
    /// Its chat is told everything again: after a stop, a turn that failed, a
    /// restart, or many turns.
    GoesOn,
}

/// The hidden block for a turn that is told of its topic. `last` is what was said
/// last before it, the oldest first. It is quoted and never summed up, and
/// without it the topic begins as well.
#[must_use]
pub fn topic_block(topic: Topic, last: &[(By, &str)]) -> String {
    let quotes: Vec<String> = last.iter().filter_map(quote).collect();
    let quotes = if quotes.is_empty() {
        String::new()
    } else {
        format!(
            "The last of what was said before this topic:\n{}\n",
            quotes.join("\n")
        )
    };
    let what = match topic {
        Topic::Begins => {
            "The user began a new topic, and this chat is for it. What was said before it is \
             over: do not bring it up and do not go on with it, unless the user asks for it. \
             Then look up what was said with crew_look_back. Your role, notes, skills and files \
             are as they were. Commands you had left running were stopped."
        }
        Topic::GoesOn => {
            "This chat is for a topic that the user began earlier. All that was said and done \
             in the topic counts, so go on with it. The talk before the topic was about \
             something else: bring it up only when the user asks for it, and look up then what \
             was said with crew_look_back."
        }
    };
    format!("<{BLOCK}>\n{what}\n{quotes}The user does not see this block.\n</{BLOCK}>")
}

/// `The user wrote: "Is it paid?"`, on one line that cannot end its own
/// quotation marks. `None` when nothing was said.
fn quote((by, words): &(By, &str)) -> Option<String> {
    if words.trim().is_empty() {
        return None;
    }
    let who = speaker(by);
    if contains_secret(words) {
        return Some(format!(
            "{who}: (left out, because it may hold a password or a key)"
        ));
    }
    let quoted = |words: &str| {
        let words = flat(words);
        let short: String = words.chars().take(MAX_QUOTE).collect();
        let more = if short.len() < words.len() { "…" } else { "" };
        let short = escape_troupe_tags(&short.replace('"', "'"));
        format!("\"{short}{more}\"")
    };
    let said = match by {
        By::User | By::Card => asked_for(words, quoted),
        By::Itself | By::Button | By::Routine | By::Teammate(_) => quoted(words),
    };
    Some(format!("{who}: {said}"))
}

#[cfg(test)]
#[path = "topic_tests.rs"]
mod tests;
