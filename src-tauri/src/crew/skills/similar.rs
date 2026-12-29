//! Whether two texts are about the same, by the words they share.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use troupe_protocol::ws::CrewSkillText;

/// The words in `text` that say something: those of four letters or more.
pub(super) fn long_words(text: &str) -> BTreeSet<String> {
    let text = text.to_lowercase();
    let words = text.split(|c: char| !c.is_alphanumeric());
    let long = words.filter(|word| word.chars().count() > 3);
    long.map(str::to_string).collect()
}

fn words_of(skill: &CrewSkillText) -> BTreeSet<String> {
    long_words(&format!("{} {}", skill.name, skill.when))
}

/// Whether half or more of the words of the one with fewer are in both.
fn share_half<T: Ord>(one: &BTreeSet<T>, other: &BTreeSet<T>) -> bool {
    let fewest = one.len().min(other.len());
    fewest > 0 && one.intersection(other).count() * 2 >= fewest
}

/// Whether two skills are nearly the same.
pub(super) fn is_like(one: &CrewSkillText, other: &CrewSkillText) -> bool {
    share_half(&words_of(one), &words_of(other))
}

/// A new skill that a person took back. Its words go after a day, and it is
/// still known for as long as one like it asks first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TakenBack {
    /// The change that was taken back.
    pub(super) change_id: String,
    pub(super) at: u64,
    /// A number for each of its words, another one in each change.
    words: BTreeSet<u32>,
}

impl TakenBack {
    pub(super) fn new(change_id: &str, skill: &CrewSkillText, at: u64) -> Self {
        Self {
            change_id: change_id.to_string(),
            at,
            words: numbers(change_id, skill),
        }
    }

    pub(super) fn is_like(&self, skill: &CrewSkillText) -> bool {
        share_half(&self.words, &numbers(&self.change_id, skill))
    }
}

fn numbers(change_id: &str, skill: &CrewSkillText) -> BTreeSet<u32> {
    let number = |word: String| {
        let hash = Sha256::digest(format!("{change_id} {word}"));
        u32::from_be_bytes([hash[0], hash[1], hash[2], hash[3]])
    };
    words_of(skill).into_iter().map(number).collect()
}
