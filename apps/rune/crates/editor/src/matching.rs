//! Bracket matching and selection-match ranges, as CodeMirror's `bracketMatching()` and
//! `highlightSelectionMatches()` draw them in `use-codemirror.ts`.
//!
//! An empty caret next to `()[]{}` highlights that bracket and the one it matches. A bracket
//! with no mate is highlighted on its own. A selection of 1 to 200 characters highlights the
//! other copies of that text. More than 100 copies highlights none. Strings, line comments
//! and block comments are their own zones, so a bracket in code does not match one inside them.

use std::ops::Range;

const PAIRS: &str = "()[]{}";
const SCAN: usize = 10_000;
const MAX_QUERY: usize = 200;
const MAX_COPIES: usize = 100;

/// The bracket next to the caret, and its mate when the scan finds one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bracket {
    pub at: Range<usize>,
    pub mate: Option<Range<usize>>,
    pub matched: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Zone {
    Code,
    Line,
    Block,
    Str(char),
}

/// The bracket CodeMirror would highlight for an empty caret at `head` (a char offset).
#[must_use]
pub fn bracket(text: &str, head: usize) -> Option<Bracket> {
    let chars: Vec<char> = text.chars().collect();
    let head = head.min(chars.len());
    let zones = zones(&chars);
    let mut tries: Vec<(usize, i32)> = Vec::new();
    if head > 0 {
        tries.push((head - 1, -1));
        tries.push((head - 1, 1));
    }
    if head < chars.len() {
        tries.push((head, 1));
        tries.push((head, -1));
    }
    tries
        .into_iter()
        .find_map(|(at, dir)| scan(&chars, &zones, at, dir))
}

/// Other copies of `text[from..to]`, in char offsets. Empty when the selection is empty,
/// longer than 200 characters, or has more than 100 other copies.
#[must_use]
pub fn copies(text: &str, from: usize, to: usize) -> Vec<Range<usize>> {
    if from >= to {
        return Vec::new();
    }
    let chars: Vec<char> = text.chars().collect();
    let (from, to) = (from.min(chars.len()), to.min(chars.len()));
    if from >= to {
        return Vec::new();
    }
    let query: String = chars[from..to].iter().collect();
    copies_in(text, &query, Some(from..to))
}

/// Copies of `query` in `haystack`. `skip` is the selection, in `haystack` char offsets,
/// and is not itself a copy. `None` when the selection is outside `haystack`.
#[must_use]
pub fn copies_in(haystack: &str, query: &str, skip: Option<Range<usize>>) -> Vec<Range<usize>> {
    let chars: Vec<char> = haystack.chars().collect();
    let query: Vec<char> = query.chars().collect();
    let len = query.len();
    if len == 0 || len > MAX_QUERY {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut i = 0;
    while i + len <= chars.len() {
        if chars[i..i + len] == query[..] {
            let selected = skip
                .as_ref()
                .is_some_and(|skip| i == skip.start && i + len == skip.end);
            if !selected {
                out.push(i..i + len);
                if out.len() > MAX_COPIES {
                    return Vec::new();
                }
            }
            i += len;
        } else {
            i += 1;
        }
    }
    out
}

fn scan(chars: &[char], zones: &[Zone], at: usize, dir: i32) -> Option<Bracket> {
    let (index, closer) = kind(chars.get(at).copied()?)?;
    if (dir > 0) == closer {
        return None;
    }
    let zone = zones[at];
    let mut depth = 1usize;
    let mut i = at as isize;
    for _ in 0..SCAN {
        i += dir as isize;
        if i < 0 || i as usize >= chars.len() {
            break;
        }
        let i = i as usize;
        if zones[i] != zone {
            continue;
        }
        let Some((found, found_closer)) = kind(chars[i]) else {
            continue;
        };
        let same_way = found_closer == closer;
        if same_way {
            depth += 1;
        } else if depth == 1 {
            let matched = found / 2 == index / 2;
            return Some(Bracket {
                at: at..at + 1,
                mate: Some(i..i + 1),
                matched,
            });
        } else {
            depth -= 1;
        }
    }
    Some(Bracket {
        at: at..at + 1,
        mate: None,
        matched: false,
    })
}

fn kind(ch: char) -> Option<(usize, bool)> {
    PAIRS.find(ch).map(|i| (i, i % 2 == 1))
}

fn zones(chars: &[char]) -> Vec<Zone> {
    let mut out = vec![Zone::Code; chars.len()];
    let mut stack = vec![Zone::Code];
    let mut i = 0;
    while i < chars.len() {
        let zone = *stack.last().unwrap_or(&Zone::Code);
        out[i] = zone;
        match zone {
            Zone::Code => {
                if chars[i] == '/' && chars.get(i + 1) == Some(&'/') {
                    stack.push(Zone::Line);
                } else if chars[i] == '/' && chars.get(i + 1) == Some(&'*') {
                    stack.push(Zone::Block);
                } else if matches!(chars[i], '\'' | '"' | '`') {
                    stack.push(Zone::Str(chars[i]));
                }
            }
            Zone::Line => {
                if chars[i] == '\n' {
                    stack.pop();
                }
            }
            Zone::Block => {
                if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
                    if i + 1 < out.len() {
                        out[i + 1] = Zone::Block;
                    }
                    stack.pop();
                    i += 1;
                }
            }
            Zone::Str(quote) => {
                if chars[i] == '\\' {
                    if i + 1 < out.len() {
                        out[i + 1] = Zone::Str(quote);
                    }
                    i += 1;
                } else if chars[i] == quote {
                    stack.pop();
                }
            }
        }
        i += 1;
    }
    out
}
