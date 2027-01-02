//! What the turns of a group say while they run. The host sends it in small pieces and saves it
//! nowhere: when a turn ends, its entry has the whole answer.

use std::collections::BTreeMap;

use serde_json::Value;

/// The words so far, by turn.
type Words = BTreeMap<String, String>;

/// What came, and what shows: the same, until the words stand still for a while.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Live {
    came: Words,
    still: Option<Words>,
    /// The turns in the order in which their first words came.
    began: Vec<String>,
}

impl Live {
    /// All words there are now, with the state of a watch. An older host has none.
    pub fn newest(&mut self, state: &Value) {
        self.came.clear();
        self.changed(state);
        self.began.retain(|turn| self.came.contains_key(turn));
    }

    /// What was said since. Each piece takes the place of everything from `from` on.
    pub fn changed(&mut self, delta: &Value) {
        let pieces = delta.get("live").and_then(Value::as_array);
        for piece in pieces.into_iter().flatten() {
            let Some(turn) = piece.get("turnId").and_then(Value::as_str) else { continue };
            let from = piece.get("from").and_then(Value::as_u64).unwrap_or(0);
            let words = self.came.entry(turn.to_owned()).or_default();
            match place(words, from) {
                Some(at) => {
                    words.truncate(at);
                    words.push_str(piece.get("text").and_then(Value::as_str).unwrap_or_default());
                }
                // A piece before it is missing. The next state has them all.
                None => words.clear(),
            }
            if !words.trim().is_empty() && !self.began.iter().any(|one| one == turn) {
                self.began.push(turn.to_owned());
            }
        }
    }

    pub fn keep(&mut self, runs: impl Fn(&str) -> bool) {
        for words in [Some(&mut self.came), self.still.as_mut()].into_iter().flatten() {
            words.retain(|turn, _| runs(turn));
        }
        self.began.retain(|turn| runs(turn));
    }

    /// Show the words as they are now until this is called with false, whatever comes. True when
    /// other words show than before.
    pub fn stand_still(&mut self, still: bool) -> bool {
        if still {
            self.still.get_or_insert_with(|| self.came.clone());
            return false;
        }
        self.still.take().is_some_and(|shown| shown != self.came)
    }

    #[must_use]
    pub fn stands_still(&self) -> bool {
        self.still.is_some()
    }

    fn shown(&self) -> &Words {
        self.still.as_ref().unwrap_or(&self.came)
    }

    #[must_use]
    pub fn of(&self, turn: &str) -> Option<&str> {
        said(self.shown(), turn)
    }

    /// How many others began to write before this turn did.
    #[must_use]
    pub fn began(&self, turn: &str) -> usize {
        self.began.iter().position(|one| one == turn).unwrap_or(self.began.len())
    }

    /// Words came, shown or not.
    #[must_use]
    pub fn came(&self, turn: &str) -> bool {
        said(&self.came, turn).is_some()
    }

    /// Words came that do not show.
    #[must_use]
    pub fn holds(&self, turn: &str) -> bool {
        self.shown().get(turn) != self.came.get(turn)
    }

    /// The turn said something, also when that does not count any more.
    #[must_use]
    pub fn spoke(&self, turn: &str) -> bool {
        self.shown().contains_key(turn)
    }
}

fn said<'a>(words: &'a Words, turn: &str) -> Option<&'a str> {
    words.get(turn).map(String::as_str).filter(|words| !words.trim().is_empty())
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
