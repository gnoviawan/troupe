//! The whole sentence of a message that a quote was taken from, so that a
//! person sees "Don't put the total on top" and not its last words.

use std::ops::Range;

use super::proof::{bare, plain, stands_in};
use super::words::{says_something, CUT};

/// The sentence in `text` that holds `quote`, or the few it goes over, on one
/// line and with a "…" where something was cut out of the message.
pub(super) fn sentence_with(text: &str, quote: &str) -> Option<String> {
    let sentences = sentences(text);
    let around = around(text, &sentences, quote)?;
    let words: Vec<&str> = text[around].split_whitespace().collect();
    Some(words.join(" ").replace(CUT, "…"))
}

/// `sentence` with at most `most` letters: `quote`, and as much of what stands
/// around it as there is room for. What stands before it says more.
pub(super) fn shortened(sentence: String, quote: &str, most: usize) -> String {
    let count = |text: &str| text.chars().count();
    if count(&sentence) <= most {
        return sentence;
    }
    // A "…" on both sides.
    let most = most - 2;
    let words = words(&sentence);
    let all = around(&sentence, &words, quote).unwrap_or(0..sentence.len());
    let fits = |from: usize, to: usize| count(&sentence[from..to]) <= most;
    let mut first = words.partition_point(|word| word.start < all.start);
    let start = words[first].start;
    let has_room = |word: &Range<usize>| word.end <= all.end && fits(start, word.end);
    let mut end = words.partition_point(|word| word.start < start || has_room(word));
    if end <= first {
        // One word is longer than all there is room for.
        let word: String = sentence[start..].chars().take(most).collect();
        return format!("{word}…");
    }
    while first > 0 && fits(words[first - 1].start, words[end - 1].end) {
        first -= 1;
    }
    while end < words.len() && fits(words[first].start, words[end].end) {
        end += 1;
    }
    let before = if first > 0 { "…" } else { "" };
    let after = if end < words.len() { "…" } else { "" };
    let kept = &sentence[words[first].start..words[end - 1].end];
    format!("{before}{kept}{after}")
}

/// Where the fewest of `parts`, one behind the other in `text`, hold `quote`.
fn around(text: &str, parts: &[Range<usize>], quote: &str) -> Option<Range<usize>> {
    let quote = bare(quote);
    let holds = |part: Range<usize>| stands_in(&plain(&text[part]), &quote);
    let last = parts.partition_point(|part| !holds(0..part.end));
    let end = parts.get(last)?.end;
    let first = parts[..=last].partition_point(|part| holds(part.start..end));
    Some(parts[first.checked_sub(1)?].start..end)
}

fn words(text: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut at = 0;
    for word in text.split_inclusive(char::is_whitespace) {
        found.push(at..at + word.trim_end().len());
        at += word.len();
    }
    found
}

/// A sentence ends at its sign or its line. It goes on when small letters
/// follow, and a line that ends in ":" goes on in the next.
fn sentences(text: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut start = 0;
    for (at, c) in text.char_indices() {
        let end = at + c.len_utf8();
        let goes_on = || {
            let next = text[end..].trim_start().chars().next();
            next.is_some_and(char::is_lowercase)
        };
        let is_end = match c {
            '。' | '！' | '？' => true,
            '.' | '!' | '?' => text[end..].starts_with(char::is_whitespace) && !goes_on(),
            '\n' => {
                let line = &text[start..at];
                says_something(line) && !line.trim_end().ends_with(':') && !goes_on()
            }
            _ => false,
        };
        if is_end {
            found.push(start..end);
            start = end;
        }
    }
    if start < text.len() {
        found.push(start..text.len());
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str, quote: &str) -> String {
        sentence_with(text, quote).unwrap_or_default()
    }

    #[test]
    fn a_quote_is_shown_in_its_whole_sentence() {
        for (text, sentence) in [
            (
                "Thanks. Don't put the total on top! Mail it.",
                "Don't put the total on top!",
            ),
            (
                "Never\nput the total\non top\nMail it",
                "Never put the total on top",
            ),
            (
                "Don't do this:\n\nPut the total on top\nMail it",
                "Don't do this: Put the total on top",
            ),
            (
                "E.g. the list. For Leo, e.g. put the total on top",
                "For Leo, e.g. put the total on top",
            ),
            (
                "Do as in \u{fffc} and put the total on top",
                "Do as in … and put the total on top",
            ),
        ] {
            assert_eq!(found(text, "put the total on top"), sentence, "{text}");
        }
        let two = "Yes. Put it on top. Mail it. Now.";
        assert_eq!(found(two, "it on top. mail it"), "Put it on top. Mail it.");
        assert_eq!(
            found("合計は下。合計は一番上に書いて。", "一番上に書いて"),
            "合計は一番上に書いて。"
        );
        assert_eq!(sentence_with("Mail it", "put the total on top"), None);
    }

    #[test]
    fn what_stands_before_a_quote_is_kept_first() {
        let long = format!(
            "{} never put the total on top {}",
            "so".repeat(20),
            "a b ".repeat(20)
        );
        let short = shortened(long, "put the total on top", 40);
        assert_eq!(short, "…never put the total on top a b a b a b…");
        assert_eq!(
            shortened("Put it on top".to_string(), "it on", 40),
            "Put it on top"
        );
        assert_eq!(
            shortened("a".repeat(50), "a", 10),
            format!("{}…", "a".repeat(8))
        );
    }
}
