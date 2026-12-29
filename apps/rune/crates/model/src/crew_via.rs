//! Where a person wrote a message that they did not write in Troupe.

use serde_json::Value;

use crate::acp::types::{ChatMessage, Object};

/// Where a message keeps it.
const KEY: &str = "via";

pub(crate) fn keep(rest: &mut Object, via: Option<Value>) {
    if let Some(via) = via.filter(Value::is_string) {
        rest.insert(KEY.to_owned(), via);
    }
}

/// "from Telegram". None for a message written in Troupe, and for a messenger this app does not
/// know yet.
#[must_use]
pub fn words(via: Option<&str>) -> Option<&'static str> {
    (via? == "telegram").then_some("from Telegram")
}

#[must_use]
pub fn of(message: &ChatMessage) -> Option<&'static str> {
    words(message.rest.get(KEY)?.as_str())
}

/// Whether it was not written in Troupe, also when this app does not know where.
pub(crate) fn is_elsewhere(message: &ChatMessage) -> bool {
    message.rest.contains_key(KEY)
}

/// Whether something in the message is somebody else's: forwarded, or what it replies to.
#[must_use]
pub fn quotes(text: &str) -> bool {
    text.lines().any(|line| line.starts_with('>'))
}

/// Markdown that leaves out nothing of `text`. In Markdown a comment, the target of a link or a cell
/// too many is not drawn, and what a person looks at has to be all that the teammate read.
#[must_use]
pub fn with_all_words(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut after = text.chars().skip(1);
    for c in text.chars() {
        let next = after.next();
        // Three of the last begin a block of code, and what stands beside them is not drawn.
        if matches!(c, '\\' | '<' | '[' | ']' | '`' | '$' | '|') || c == '~' && next == Some('~') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// The Markdown that draws each line on a line of its own, as the phone shows it. Markdown alone
/// makes one line of a list of beans.
#[must_use]
pub fn as_written(text: &str) -> String {
    text.replace('\n', "  \n")
}

#[cfg(test)]
#[path = "crew_via_tests.rs"]
mod tests;
