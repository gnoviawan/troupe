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

/// Whether something in the message is somebody else's: forwarded, or what it replies to.
#[must_use]
pub fn quotes(text: &str) -> bool {
    text.lines().any(|line| line.starts_with('>'))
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
