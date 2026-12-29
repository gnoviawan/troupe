//! Where a person wrote a message that they did not write in Troupe, and whose words besides their own
//! are in one.

use serde_json::Value;
pub use troupe_crew_words::quote::{Part, Reply, parts, split};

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
#[must_use]
pub fn is_elsewhere(message: &ChatMessage) -> bool {
    message.rest.contains_key(KEY)
}

#[cfg(test)]
#[path = "crew_via_tests.rs"]
mod tests;
