//! Whether two texts are about the same, by the words they share.

use std::collections::HashSet;

use troupe_protocol::ws::CrewSkillText;

/// The words in `text` that say something: those of four letters or more.
pub(super) fn long_words(text: &str) -> HashSet<String> {
    let text = text.to_lowercase();
    let words = text.split(|c: char| !c.is_alphanumeric());
    let long = words.filter(|word| word.chars().count() > 3);
    long.map(str::to_string).collect()
}

/// Whether two skills are nearly the same: half or more of the words of the
/// one with fewer are in both.
pub(super) fn is_like(one: &CrewSkillText, other: &CrewSkillText) -> bool {
    let words = |text: &CrewSkillText| long_words(&format!("{} {}", text.name, text.when));
    let (one, other) = (words(one), words(other));
    let fewest = one.len().min(other.len());
    fewest > 0 && one.intersection(&other).count() * 2 >= fewest
}
