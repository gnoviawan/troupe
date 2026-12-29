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
#[must_use]
pub fn is_elsewhere(message: &ChatMessage) -> bool {
    message.rest.contains_key(KEY)
}

/// A run of lines of a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    Typed(String),
    /// Somebody else's words: forwarded, or what the message answers. Without the sign that begins
    /// each line of a quote.
    Quoted(String),
}

/// All the words of `text`, with each quote by itself. What stands between two parts keeps its
/// distance, so blank lines around one are not in it.
#[must_use]
pub fn parts(text: &str) -> Vec<Part> {
    let mut parts: Vec<(bool, Vec<&str>)> = Vec::new();
    for line in text.split('\n') {
        let quoted = line.strip_prefix('>');
        let line = quoted.map_or(line, |line| line.strip_prefix(' ').unwrap_or(line));
        match parts.last_mut() {
            Some((is_quote, lines)) if *is_quote == quoted.is_some() => lines.push(line),
            _ => parts.push((quoted.is_some(), vec![line])),
        }
    }
    let parts = parts.into_iter().map(|(is_quote, lines)| (is_quote, lines.join("\n").trim_matches('\n').to_owned()));
    let parts = parts.filter(|(_, words)| !words.is_empty());
    parts.map(|(is_quote, words)| if is_quote { Part::Quoted(words) } else { Part::Typed(words) }).collect()
}

#[cfg(test)]
#[path = "crew_via_tests.rs"]
mod tests;
