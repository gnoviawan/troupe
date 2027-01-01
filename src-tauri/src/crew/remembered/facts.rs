//! The numbers, dates and addresses in a text, and its words. While a member
//! tidies its notes, a note may only get those that stand in others: the first
//! always, the words where some of them may be a group's ([`super::change`]).
//!
//! It compares what is written, not what it means: "2 pm" is not "14:00". So a
//! refusal can be wrong, and then the member writes the words as they stand.
//! Number words, months and days are known in English and Indonesian. Whatever
//! else is made up is seen under the answer, and has Undo.

use std::collections::BTreeSet;

use crate::crew::addresses::{addresses, is_unseen};
use crate::crew::check::is_currency;

/// Words that are a number, one space between two, as in the lists below. Without
/// "first" and "second", which are no number more often: "ask Nina first".
const NUMBERS: &str = "\
    zero one two three four five six seven eight nine ten eleven twelve thirteen fourteen \
    fifteen sixteen seventeen eighteen nineteen twenty thirty forty fifty sixty seventy eighty \
    ninety third fourth fifth sixth seventh eighth ninth tenth half quarter dozen twice double \
    triple nol satu dua tiga empat lima enam tujuh delapan sembilan sepuluh sebelas seratus \
    seribu sejuta kedua ketiga keempat kelima keenam ketujuh kedelapan kesembilan kesepuluh \
    setengah separuh seperempat lusin selusin belas puluh ratus";

/// Words that say what a number counts. The number beside one belongs to it: "5
/// weeks" is not in "5 days, and 2 weeks off".
const UNITS: &str = "\
    hundred thousand million billion percent minute hour day week month year weekend noon \
    midnight am pm tomorrow yesterday ribu rb juta jt miliar milyar persen menit jam hari minggu \
    bulan tahun besok lusa kemarin pagi sore malam";

const MONTHS_AND_DAYS: &str = "\
    january february march april may june july august september october november december monday \
    tuesday wednesday thursday friday saturday sunday";
const IN_INDONESIAN: &str = "\
    januari februari maret mei juni juli agustus agu oktober okt desember des senin selasa rabu \
    kamis jumat jum'at jum’at sabtu";
/// Short names of days and months that are other words too when they are small.
const ALSO_WORDS: &str = "mar may mon wed sat sun jan";

/// Signs that stand beside a number too, with a space between.
const SIGNS: &str = "$€£¥₹₩฿₫₱₽₺₪₴₦%°";

/// Whether each number, date and address of `new` stands in one of `notes`.
pub(super) fn are_in(new: &str, notes: impl Iterator<Item = impl AsRef<str>>) -> bool {
    let known: BTreeSet<String> = notes.flat_map(|note| facts(note.as_ref())).collect();
    facts(new).is_subset(&known)
}

/// The first word of `new` that stands in none of `notes`. It has to be the same
/// word: "raises" is not "raise". Where no spaces are between words, all that
/// stands between two signs is one.
pub(super) fn new_word(new: &str, notes: impl Iterator<Item = impl AsRef<str>>) -> Option<String> {
    let known: BTreeSet<String> = notes.flat_map(|note| all_words(note.as_ref())).collect();
    let mut words = all_words(new).into_iter();
    words.find(|word| !known.contains(word))
}

fn all_words(text: &str) -> Vec<String> {
    let text: String = text.chars().filter(|c| !is_unseen(*c)).collect();
    let text = text.to_lowercase();
    let words = text.split(|c: char| !c.is_alphanumeric());
    words
        .filter(|word| !word.is_empty())
        .map(str::to_string)
        .collect()
}

/// The numbers, dates and addresses in one note.
fn facts(text: &str) -> BTreeSet<String> {
    let mut found: BTreeSet<String> = addresses(text);
    let text: String = text.chars().filter(|c| !is_unseen(*c)).collect();
    let chunks = text.split(is_between);
    let mut words = Vec::new();
    for chunk in chunks {
        words.extend(Word::all_in(chunk));
        // In "March 5, 9 am" the comma ends what is beside the 5.
        if chunk.ends_with([',', ';', ':', '.', '!', '?']) {
            words.push(Word::Other);
        }
    }
    for (at, word) in words.iter().enumerate() {
        match word {
            Word::Other => {}
            Word::Number(number) => {
                found.insert(number.clone());
            }
            Word::Unit(unit) => {
                // "I am" is no time, "9 am" is.
                if unit != "am" {
                    found.insert(unit.clone());
                }
                let before = at.checked_sub(1).and_then(|at| words.get(at));
                for beside in before.into_iter().chain(words.get(at + 1)) {
                    if let Word::Number(number) = beside {
                        found.insert(format!("{number} {unit}"));
                    }
                }
            }
        }
    }
    found
}

fn has(list: &str, word: &str) -> bool {
    list.split(' ').any(|one| one == word)
}

fn is_between(c: char) -> bool {
    c.is_whitespace() || "()[]{}<>\"“”«»„|;*`".contains(c)
}

enum Word {
    Number(String),
    Unit(String),
    Other,
}

impl Word {
    /// What stands between two spaces is one number, or some words.
    fn all_in(chunk: &str) -> Vec<Self> {
        if chunk.chars().any(char::is_numeric) {
            // A sign that says something of a number stays: "$5", "-5", "10%".
            let is_edge = |c: char| ".,:!?'’‘…_/\\".contains(c);
            let number = chunk.trim_matches(is_edge).to_lowercase();
            return vec![Self::Number(number)];
        }
        if chunk.chars().any(char::is_alphabetic) {
            let is_in_word = |c: char| c.is_alphabetic() || matches!(c, '\'' | '’');
            let words = chunk.split(|c: char| !is_in_word(c));
            return words
                .map(|word| word.trim_matches(['\'', '’']))
                .filter(|word| !word.is_empty())
                .map(Self::of)
                .collect();
        }
        let signs = chunk.chars().filter(|c| SIGNS.contains(*c));
        signs.map(|sign| Self::Unit(sign.to_string())).collect()
    }

    fn of(raw: &str) -> Self {
        let word = raw.to_lowercase();
        let one = word.strip_suffix('s').unwrap_or(&word);
        let is_in = |list: &str| has(list, &word) || has(list, one);
        if is_in(NUMBERS) {
            Self::Number(one.to_string())
        } else if let Some(named) = month_or_day(raw, &word, one) {
            Self::Unit(named)
        } else if is_in(UNITS) || is_currency(&word) {
            Self::Unit(one.to_string())
        } else {
            Self::Other
        }
    }
}

/// The same for "Fri", "Fridays" and "friday". `word` is `raw` in small letters,
/// and `one` is without the "s" of many.
fn month_or_day(raw: &str, word: &str, one: &str) -> Option<String> {
    if has(IN_INDONESIAN, word) {
        return Some(word.to_string());
    }
    if has(ALSO_WORDS, one) && !raw.starts_with(char::is_uppercase) {
        return None;
    }
    let is_short_for = |name: &&str| one.len() >= 3 && name.starts_with(one);
    let name = MONTHS_AND_DAYS.split(' ').find(is_short_for)?;
    Some(name.to_string())
}

#[cfg(test)]
#[path = "facts_tests.rs"]
mod tests;
