//! What the turns of a group say while they run. The host sends it in small pieces and saves it
//! nowhere: when a turn ends, its entry has the whole answer.

use std::collections::BTreeMap;

use serde_json::Value;

/// The words so far, by turn.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Live(BTreeMap<String, String>);

impl Live {
    /// All words there are now, with the state of a watch. An older host has none.
    pub fn newest(&mut self, state: &Value) {
        self.0.clear();
        self.changed(state);
    }

    /// What was said since. Each piece takes the place of everything from `from` on.
    pub fn changed(&mut self, delta: &Value) {
        let pieces = delta.get("live").and_then(Value::as_array);
        for piece in pieces.into_iter().flatten() {
            let Some(turn) = piece.get("turnId").and_then(Value::as_str) else { continue };
            let from = piece.get("from").and_then(Value::as_u64).unwrap_or(0);
            let words = self.0.entry(turn.to_owned()).or_default();
            match place(words, from) {
                Some(at) => {
                    words.truncate(at);
                    words.push_str(piece.get("text").and_then(Value::as_str).unwrap_or_default());
                }
                // A piece before it is missing. The next state has them all.
                None => words.clear(),
            }
        }
    }

    pub fn keep(&mut self, runs: impl Fn(&str) -> bool) {
        self.0.retain(|turn, _| runs(turn));
    }

    #[must_use]
    pub fn of(&self, turn: &str) -> Option<&str> {
        self.0.get(turn).map(String::as_str).filter(|words| !words.trim().is_empty())
    }

    /// The turn said something, also when that does not count any more.
    #[must_use]
    pub fn spoke(&self, turn: &str) -> bool {
        self.0.contains_key(turn)
    }
}

/// Where the UTF-16 unit `unit` of `words` is, in bytes.
fn place(words: &str, unit: u64) -> Option<usize> {
    let mut left = usize::try_from(unit).ok()?;
    for (at, c) in words.char_indices() {
        if left == 0 {
            return Some(at);
        }
        left = left.checked_sub(c.len_utf16())?;
    }
    (left == 0).then_some(words.len())
}

#[cfg(test)]
#[path = "crew_live_tests.rs"]
mod tests;
