//! What the turns of a group say while they run. The host sends it in small pieces and saves it
//! nowhere: when a turn ends, its entry has the whole answer.

use std::collections::BTreeMap;

use serde_json::Value;

/// The words so far.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Words {
    by_turn: BTreeMap<String, String>,
    /// The turns with words, in the order in which those began to come. A turn whose words all went,
    /// because its member used a tool, begins anew with the next ones: what is new comes under what
    /// somebody else wrote meanwhile.
    began: Vec<String>,
}

impl Words {
    fn keep(&mut self, runs: impl Fn(&str) -> bool) {
        self.by_turn.retain(|turn, _| runs(turn));
        self.began.retain(|turn| runs(turn));
    }
}

/// What came, and what shows: the same, until the words stand still for a while.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Live {
    came: Words,
    still: Option<Words>,
}

impl Live {
    /// All words there are now, with the state of a watch. An older host has none.
    pub fn newest(&mut self, state: &Value) {
        self.came.by_turn.clear();
        self.changed(state);
        let Words { by_turn, began } = &mut self.came;
        began.retain(|turn| by_turn.contains_key(turn));
    }

    /// What was said since. Each piece takes the place of everything from `from` on.
    pub fn changed(&mut self, delta: &Value) {
        let Words { by_turn, began } = &mut self.came;
        let pieces = delta.get("live").and_then(Value::as_array);
        for piece in pieces.into_iter().flatten() {
            let Some(turn) = piece.get("turnId").and_then(Value::as_str) else { continue };
            let from = piece.get("from").and_then(Value::as_u64).unwrap_or(0);
            let words = by_turn.entry(turn.to_owned()).or_default();
            let goes_on = from > 0 || words.trim().is_empty();
            match place(words, from) {
                Some(at) => {
                    words.truncate(at);
                    words.push_str(piece.get("text").and_then(Value::as_str).unwrap_or_default());
                }
                // A piece before it is missing. The next state has them all.
                None => words.clear(),
            }
            if !goes_on || words.trim().is_empty() {
                began.retain(|one| one != turn);
            }
            if !words.trim().is_empty() && !began.iter().any(|one| one == turn) {
                began.push(turn.to_owned());
            }
        }
    }

    pub fn keep(&mut self, runs: impl Fn(&str) -> bool) {
        for words in [Some(&mut self.came), self.still.as_mut()].into_iter().flatten() {
            words.keep(&runs);
        }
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

    /// How many others began to write what shows before this turn did.
    #[must_use]
    pub fn began(&self, turn: &str) -> usize {
        let began = &self.shown().began;
        began.iter().position(|one| one == turn).unwrap_or(began.len())
    }

    /// Words came, shown or not.
    #[must_use]
    pub fn came(&self, turn: &str) -> bool {
        said(&self.came, turn).is_some()
    }

    /// Words came that do not show.
    #[must_use]
    pub fn holds(&self, turn: &str) -> bool {
        self.shown().by_turn.get(turn) != self.came.by_turn.get(turn)
    }

    /// The turn said something, also when that does not count any more.
    #[must_use]
    pub fn spoke(&self, turn: &str) -> bool {
        self.shown().by_turn.contains_key(turn)
    }
}

fn said<'a>(words: &'a Words, turn: &str) -> Option<&'a str> {
    words.by_turn.get(turn).map(String::as_str).filter(|words| !words.trim().is_empty())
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
