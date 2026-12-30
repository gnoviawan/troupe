//! The words beside an amount on a page, to know a line again. Nothing here says
//! what a word means.

/// Letters and digits, in lower case, a space between the words.
pub(super) fn plain(text: &str) -> String {
    joined(text.split(|c: char| !c.is_alphanumeric())).to_lowercase()
}

/// Those of `words`, as [`plain`] has them, that have no digit.
pub(super) fn without_numbers(words: &str) -> String {
    let has_digit = |word: &&str| word.contains(|c: char| c.is_numeric());
    joined(words.split(' ').filter(|word| !has_digit(word)))
}

/// Those of `words` that are there.
pub(super) fn joined<'a>(words: impl Iterator<Item = &'a str>) -> String {
    let words: Vec<&str> = words.filter(|word| !word.is_empty()).collect();
    words.join(" ")
}

/// Whether one of the two stands in the other, word by word, or they differ only
/// in a number.
pub(super) fn are_like(one: &str, other: &str) -> bool {
    let is_in = |one: &str, other: &str| format!(" {other} ").contains(&format!(" {one} "));
    let words = without_numbers(one);
    !one.is_empty() && !other.is_empty() && (is_in(one, other) || is_in(other, one))
        || !words.is_empty() && words == without_numbers(other)
}
