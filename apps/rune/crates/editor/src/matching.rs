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

/// How a `'` is read. A second apostrophe on the line is not enough: that pairs
/// two Rust lifetimes, or `don't` with `it's`, and hides the brackets between them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Apos {
    /// A `'` starts a string when another `'` closes it on this line.
    String,
    /// A `'` starts a string only for a char literal, `'x'` or `'\x'`.
    Char,
    /// A `'` is an apostrophe. It never starts a string.
    Skip,
}

/// Which comments a language uses outside strings. JavaScript private names (`#field`)
/// are not comments, so `#` is a comment only for languages that use it that way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lex {
    hash_line: bool,
    slash_line: bool,
    block: bool,
    apos: Apos,
}

impl Lex {
    /// `//` and `/* */`, as in TypeScript, JavaScript and Rust.
    #[must_use]
    pub const fn c_like() -> Self {
        Self {
            hash_line: false,
            slash_line: true,
            block: true,
            apos: Apos::String,
        }
    }

    /// No comments. Markdown, HTML, JSON and plain text use this, so `//` in a URL
    /// stays in the code zone and the brackets around it still match.
    #[must_use]
    pub const fn plain() -> Self {
        Self {
            hash_line: false,
            slash_line: false,
            block: false,
            apos: Apos::Skip,
        }
    }

    /// The comment syntax for a [`highlight::bracket_language`] name.
    /// `None`, markdown, HTML and JSON have no comments. SCSS has `//` line comments.
    /// CSS has block comments only.
    #[must_use]
    pub fn for_language(lang: Option<&str>) -> Self {
        match lang {
            Some("python" | "yaml") => Self {
                hash_line: true,
                slash_line: false,
                block: false,
                apos: Apos::String,
            },
            Some("css") => Self {
                hash_line: false,
                slash_line: false,
                block: true,
                apos: Apos::String,
            },
            Some("scss") => Self {
                hash_line: false,
                slash_line: true,
                block: true,
                apos: Apos::String,
            },
            Some("rust") => Self {
                hash_line: false,
                slash_line: true,
                block: true,
                apos: Apos::Char,
            },
            Some("markdown" | "html" | "json") | None => Self::plain(),
            _ => Self::c_like(),
        }
    }
}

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
/// `text` must start at the beginning of the file so a block comment that opened
/// earlier is still a comment. The scan itself stays within [`SCAN`] characters.
#[must_use]
pub fn bracket(text: &str, head: usize) -> Option<Bracket> {
    bracket_with(text, head, Lex::c_like())
}

/// [`bracket`] for `lex`'s comment syntax.
#[must_use]
pub fn bracket_with(text: &str, head: usize, lex: Lex) -> Option<Bracket> {
    let chars: Vec<char> = text.chars().collect();
    let head = head.min(chars.len());
    let zones = zones(&chars, lex);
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

/// Whether a `'` at `open` starts a string for `lex`.
fn apos_opens(chars: &[char], open: usize, lex: Lex) -> bool {
    match lex.apos {
        Apos::Skip => false,
        Apos::String => quote_closes_on_line(chars, open),
        Apos::Char => is_char_literal(chars, open),
    }
}

/// `'x'` or `'\x'` (`'\n'`, `'\''`, `'\\'`), closed before the next line break.
fn is_char_literal(chars: &[char], open: usize) -> bool {
    let Some(&next) = chars.get(open + 1) else {
        return false;
    };
    if next == '\n' || next == '\'' {
        return false;
    }
    if next == '\\' {
        let Some(&esc) = chars.get(open + 2) else {
            return false;
        };
        if esc == '\n' {
            return false;
        }
        return chars.get(open + 3) == Some(&'\'');
    }
    chars.get(open + 2) == Some(&'\'')
}

/// Whether `chars[open]` has an unescaped mate before the next line break.
fn quote_closes_on_line(chars: &[char], open: usize) -> bool {
    let quote = chars[open];
    let mut i = open + 1;
    while i < chars.len() && chars[i] != '\n' {
        if chars[i] == '\\' {
            i += 2;
            continue;
        }
        if chars[i] == quote {
            return true;
        }
        i += 1;
    }
    false
}

fn kind(ch: char) -> Option<(usize, bool)> {
    PAIRS.find(ch).map(|i| (i, i % 2 == 1))
}

fn zones(chars: &[char], lex: Lex) -> Vec<Zone> {
    let mut out = vec![Zone::Code; chars.len()];
    let mut stack = vec![Zone::Code];
    let mut i = 0;
    while i < chars.len() {
        let zone = *stack.last().unwrap_or(&Zone::Code);
        out[i] = zone;
        match zone {
            Zone::Code => {
                if lex.slash_line && chars[i] == '/' && chars.get(i + 1) == Some(&'/') {
                    stack.push(Zone::Line);
                } else if lex.block && chars[i] == '/' && chars.get(i + 1) == Some(&'*') {
                    stack.push(Zone::Block);
                } else if lex.hash_line && chars[i] == '#' {
                    stack.push(Zone::Line);
                } else if chars[i] == '\'' && !apos_opens(chars, i, lex) {
                    // A lifetime, or an apostrophe that is not a char literal.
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
