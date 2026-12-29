//! Which words of a draft are new since the person last had it before them.
//!
//! A word is what stands between two spaces, with its commas and quotes, because that is what a
//! person sees change. Chinese, Japanese, Thai and a few others have no spaces between words, so
//! there a word is a whole run up to the next space or full stop.
//!
//! What is not marked was in the earlier text letter for letter. That is what a person relies on who
//! reads only the marks, so nothing here is guessed to be the same.

use std::collections::HashMap;
use std::ops::Range;

/// The words of both texts multiplied, so about the steps it takes. Two drafts of 8 KB in a
/// language with spaces have half of it. Comparing more says nothing and does not go on for long.
const MOST_STEPS: usize = 4_000_000;
/// So many words in a row that stand somewhere else now were moved. Fewer may be another matter in
/// the new place, such as an amount.
const MOVED: usize = 4;

/// What is different in a draft.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Changed {
    /// The same words in the same order.
    Nothing,
    Words(Words),
    /// More than half of the words are new, so marks would not help.
    NewText,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Words {
    /// Where the new words stand, as bytes of the new text and in its order. Neighbours on one line
    /// are one place.
    pub marks: Vec<Range<usize>>,
    /// How many words are in `marks`.
    pub new: usize,
    /// How many went away without a new one in their place.
    pub gone: usize,
    /// Some words stand somewhere else now. They are not in `marks`.
    pub moved: bool,
    /// It counts runs and not words.
    pub in_runs: bool,
}

impl Changed {
    /// The line over the text. None when it has nothing to say.
    #[must_use]
    pub fn says(&self) -> Option<String> {
        let words = match self {
            Self::Nothing => return None,
            Self::NewText => return Some("This is a new text.".to_owned()),
            Self::Words(words) => words,
        };
        let count = |many: usize| {
            let what = if words.in_runs { "part" } else { "word" };
            format!("{many} {what}{}", if many == 1 { "" } else { "s" })
        };
        let gone = format!(
            "{} {} gone",
            count(words.gone),
            if words.gone == 1 { "is" } else { "are" }
        );
        let what = match (words.new, words.gone) {
            (0, 0) => "only the order".to_owned(),
            (new, 0) => count(new),
            (0, _) => gone,
            (new, _) => format!("{}, and {gone}", count(new)),
        };
        Some(format!("Changed since you looked: {what}."))
    }
}

/// What is different in `now`, which was `before`. None when they are too long to compare.
///
/// The work ends after about [`MOST_STEPS`], some milliseconds. It is still too much for every
/// frame, so keep what it says as long as the two texts are the same.
#[must_use]
pub fn changed(before: &str, now: &str) -> Option<Changed> {
    let (old, new) = (words_of(before), words_of(now));
    let mut numbers = HashMap::new();
    let mut numbered = |words: &[Word<'_>]| -> Vec<usize> {
        let number = |word: &Word<'_>| {
            let next = numbers.len();
            *numbers.entry(word.text.to_owned()).or_insert(next)
        };
        words.iter().map(number).collect()
    };
    let (old_ids, new_ids) = (numbered(&old), numbered(&new));
    if old_ids == new_ids {
        return Some(Changed::Nothing);
    }
    // Before the long way: words that were nowhere are new whatever their order.
    let mut left = vec![0_usize; numbers.len()];
    for id in &old_ids {
        left[*id] += 1;
    }
    let unknown = new.iter().zip(&new_ids).filter(|(_, id)| {
        let is_new = left[**id] == 0;
        left[**id] = left[**id].saturating_sub(1);
        is_new
    });
    if is_most(unknown.map(|(word, _)| word), &new) {
        return Some(Changed::NewText);
    }
    let mut fates = Fates::of(&old_ids, &new_ids)?;
    let moved = fates.find_moved(&old_ids, &new_ids);
    let is_new = |at: &usize| fates.new[*at] == Fate::Alone;
    let new_words: Vec<usize> = (0..new.len()).filter(is_new).collect();
    if is_most(new_words.iter().map(|at| &new[*at]), &new) {
        return Some(Changed::NewText);
    }
    Some(Changed::Words(Words {
        marks: marks(now, &new, &new_words),
        new: new_words.len(),
        gone: fates.gone(&old_ids, &new_ids),
        moved,
        in_runs: new.iter().any(|word| word.is_run),
    }))
}

/// The places of the words `at`, with neighbours on one line in one.
fn marks(text: &str, words: &[Word<'_>], at: &[usize]) -> Vec<Range<usize>> {
    let mut marks: Vec<Range<usize>> = Vec::new();
    let mut last = None;
    for &at in at {
        let place = &words[at].place;
        let is_next = last.is_some_and(|last: usize| last + 1 == at);
        last = Some(at);
        match marks.last_mut() {
            Some(mark) if is_next && !text[mark.end..place.start].contains(['\n', '\r']) => {
                mark.end = place.end
            }
            _ => marks.push(place.clone()),
        }
    }
    marks
}

struct Word<'a> {
    text: &'a str,
    place: Range<usize>,
    /// It is a run of words without spaces between them.
    is_run: bool,
}

impl Word<'_> {
    /// About how many words it is, so that one long run does not count as little as "a".
    fn weight(&self) -> usize {
        if self.is_run {
            self.text.chars().count().div_ceil(2)
        } else {
            1
        }
    }
}

/// Whether `some` are more than half of `all`.
fn is_most<'a>(some: impl Iterator<Item = &'a Word<'a>>, all: &[Word<'_>]) -> bool {
    let all: usize = all.iter().map(Word::weight).sum();
    some.map(Word::weight).sum::<usize>() * 2 > all
}

fn words_of(text: &str) -> Vec<Word<'_>> {
    let mut words = Vec::new();
    let mut start = 0;
    let mut is_run = false;
    let mut is_after_stop = false;
    let word = move |place: Range<usize>, is_run: bool| Word {
        text: &text[place.clone()],
        place,
        is_run,
    };
    for (at, c) in text.char_indices() {
        let is_stop = ends_a_part(c);
        if c.is_whitespace() || (is_run && is_after_stop && !is_stop) {
            if start < at {
                words.push(word(start..at, is_run));
            }
            is_run = false;
            start = if c.is_whitespace() {
                at + c.len_utf8()
            } else {
                at
            };
        }
        is_run |= has_no_spaces(c);
        is_after_stop = is_stop;
    }
    if start < text.len() {
        words.push(word(start..text.len(), is_run));
    }
    words
}

/// Whether `c` is a letter of a language that has no spaces between its words.
fn has_no_spaces(c: char) -> bool {
    matches!(
        c,
        // Thai, Lao, Tibetan, Burmese, Khmer
        '\u{0E00}'..='\u{0FFF}' | '\u{1000}'..='\u{109F}' | '\u{1780}'..='\u{17FF}'
        // Kana, and what Chinese and Japanese are written with. Korean has spaces.
        | '\u{3041}'..='\u{30FF}' | '\u{3400}'..='\u{4DBF}' | '\u{4E00}'..='\u{9FFF}'
        | '\u{F900}'..='\u{FAFF}' | '\u{20000}'..='\u{323AF}'
    )
}

/// Whether a part of a sentence ends with `c` in Chinese and Japanese.
fn ends_a_part(c: char) -> bool {
    matches!(
        c,
        '。' | '、' | '，' | '！' | '？' | '；' | '：' | '．' | '｡' | '､'
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Fate {
    /// It is in both texts, in the same order as the others that stayed.
    Stayed,
    /// It is in both, somewhere else.
    Moved,
    /// It is in this text only.
    Alone,
}

/// What became of each word of the two texts.
struct Fates {
    old: Vec<Fate>,
    new: Vec<Fate>,
}

impl Fates {
    /// As many words as can stay. None when finding them takes too long.
    fn of(old: &[usize], new: &[usize]) -> Option<Self> {
        let is_same = |(one, other): &(&usize, &usize)| one == other;
        let start = old.iter().zip(new).take_while(is_same).count();
        let (old_rest, new_rest) = (&old[start..], &new[start..]);
        let end = old_rest
            .iter()
            .rev()
            .zip(new_rest.iter().rev())
            .take_while(is_same)
            .count();
        let mut fates = Self {
            old: vec![Fate::Stayed; old.len()],
            new: vec![Fate::Stayed; new.len()],
        };
        let (old, new) = (
            &old_rest[..old_rest.len() - end],
            &new_rest[..new_rest.len() - end],
        );
        let steps = old
            .len()
            .checked_mul(new.len())
            .filter(|steps| *steps <= MOST_STEPS)?;
        fates.old[start..start + old.len()].fill(Fate::Alone);
        fates.new[start..start + new.len()].fill(Fate::Alone);

        // From the end: how many stay after word `i` of the old and `j` of the new text. Only the
        // way to go is kept for each pair.
        let mut skips_old = vec![false; steps];
        let mut after = vec![0_u32; new.len() + 1];
        for i in (0..old.len()).rev() {
            let mut diagonal = 0;
            for j in (0..new.len()).rev() {
                let below = after[j];
                skips_old[i * new.len() + j] = below >= after[j + 1];
                after[j] = if old[i] == new[j] {
                    diagonal + 1
                } else {
                    below.max(after[j + 1])
                };
                diagonal = below;
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < old.len() && j < new.len() {
            if old[i] == new[j] {
                fates.old[start + i] = Fate::Stayed;
                fates.new[start + j] = Fate::Stayed;
                i += 1;
                j += 1;
            } else if skips_old[i * new.len() + j] {
                i += 1;
            } else {
                j += 1;
            }
        }
        Some(fates)
    }

    /// Finds what only stands somewhere else. Answers whether there is any.
    fn find_moved(&mut self, old: &[usize], new: &[usize]) -> bool {
        let is_alone = |fates: &[Fate]| fates.iter().all(|fate| *fate == Fate::Alone);
        let mut places: HashMap<&[usize], Vec<usize>> = HashMap::new();
        for (at, words) in old.windows(MOVED).enumerate().rev() {
            if is_alone(&self.old[at..at + MOVED]) {
                places.entry(words).or_default().push(at);
            }
        }
        let mut any = false;
        let mut to = 0;
        while to + MOVED <= new.len() {
            let mut from = None;
            if is_alone(&self.new[to..to + MOVED])
                && let Some(places) = places.get_mut(&new[to..to + MOVED])
            {
                while let Some(at) = places.pop() {
                    if is_alone(&self.old[at..at + MOVED]) {
                        from = Some(at);
                        break;
                    }
                }
            }
            let Some(mut from) = from else {
                to += 1;
                continue;
            };
            any = true;
            while from < old.len() && to < new.len() && old[from] == new[to] {
                if self.old[from] != Fate::Alone || self.new[to] != Fate::Alone {
                    break;
                }
                self.old[from] = Fate::Moved;
                self.new[to] = Fate::Moved;
                from += 1;
                to += 1;
            }
        }
        any
    }

    /// How many old words are nowhere in the new text and have no new one in their place.
    fn gone(mut self, old: &[usize], new: &[usize]) -> usize {
        // One that is marked in another place is still there.
        let mut marked: HashMap<usize, usize> = HashMap::new();
        for (id, _) in new
            .iter()
            .zip(&self.new)
            .filter(|(_, fate)| **fate == Fate::Alone)
        {
            *marked.entry(*id).or_default() += 1;
        }
        for (id, fate) in old
            .iter()
            .zip(&mut self.old)
            .filter(|(_, fate)| **fate == Fate::Alone)
        {
            if let Some(left) = marked.get_mut(id).filter(|left| **left > 0) {
                *left -= 1;
                *fate = Fate::Moved;
            }
        }
        let count = |between: &[Fate]| between.iter().filter(|fate| **fate == Fate::Alone).count();
        // As many words stayed in the one as in the other.
        let old = self.old.split(|fate| *fate == Fate::Stayed);
        let new = self.new.split(|fate| *fate == Fate::Stayed);
        old.zip(new)
            .map(|(old, new)| count(old).saturating_sub(count(new)))
            .sum()
    }
}

#[cfg(test)]
#[path = "changed_tests.rs"]
mod tests;
