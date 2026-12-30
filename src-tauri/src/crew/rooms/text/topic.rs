//! What a member's chat is told that begins a new topic: that there was
//! something before, and the last of it in short quotes.

use super::look_back::speaker;
use super::{flat, without_quotes};
use crate::crew::rooms::store::By;
use crate::crew::secrets::contains_secret;
use crate::crew::turns::escape_troupe_tags;

/// The tag of the block.
const BLOCK: &str = "troupe-new-topic";
/// One quote, in characters.
const MAX_QUOTE: usize = 200;

/// The hidden block for the first turn of a topic, and for each one that is told
/// everything again. `last` is what was said last before it, the oldest first.
/// It is quoted and never summed up, and without it the topic begins as well.
#[must_use]
pub fn topic_block(last: &[(By, &str)]) -> String {
    let quotes: Vec<String> = last.iter().filter_map(quote).collect();
    let quotes = if quotes.is_empty() {
        String::new()
    } else {
        format!(
            "The last of what was said before it:\n{}\n",
            quotes.join("\n")
        )
    };
    format!(
        "<{BLOCK}>\nThe user began a new topic, and this chat is for it. What was said before it \
         is over: do not bring it up and do not go on with it, unless the user asks for it. Then \
         look up what was said with crew_look_back. Your role, notes, skills and files are as \
         they were. Commands you had left running were stopped.\n{quotes}The user does not see this block.\n</{BLOCK}>"
    )
}

/// `The user wrote: "Is it paid?"`, on one line that cannot end its own
/// quotation marks. `None` when nothing was said.
fn quote((by, words): &(By, &str)) -> Option<String> {
    let who = speaker(by);
    if contains_secret(words) {
        return Some(format!(
            "{who}: (left out, because it may hold a password or a key)"
        ));
    }
    let words = match by {
        By::User => flat(&without_quotes(words)),
        By::Itself | By::Routine | By::Teammate(_) => flat(words),
    };
    let short: String = words.chars().take(MAX_QUOTE).collect();
    let more = if short.len() < words.len() { "…" } else { "" };
    let short = escape_troupe_tags(&short.replace('"', "'"));
    (!short.is_empty()).then(|| format!("{who}: \"{short}{more}\""))
}

#[cfg(test)]
#[path = "topic_tests.rs"]
mod tests;
