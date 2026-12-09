//! Fold ranges for the code editor's gutter (`foldGutter` in `use-codemirror.ts`).
//!
//! A span starts on the line that opens it. That line stays on screen. The lines after it,
//! through the line that closes it, are the ones a fold hides. Bracket spans are `{ }`,
//! `[ ]` and `( )` that run past their opening line, plus a block comment. Braces inside
//! a string, a template, or a comment are not brackets. A line that ends with `:` and whose
//! following lines are indented further is an indent span, the fold Python and YAML get
//! from their language support.

use std::collections::HashSet;

use crate::{Rope, line_len};

/// Which comments and quotes a language uses while scanning folds.
/// JavaScript private names (`#field`) are not comments, so `#` is a comment
/// only for Python and YAML.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lex {
    hash_line: bool,
    /// Rust: a `'` is a char literal (`'x'`, `'\n'`) or a lifetime, never a string
    /// that runs to a later `'`.
    char_quote: bool,
    /// A line that ends with `:` folds the indented lines under it. Python and YAML only.
    colon: bool,
}

impl Lex {
    /// `//`, `/* */`, and a `'` that closes on the same line.
    #[must_use]
    pub const fn c_like() -> Self {
        Self {
            hash_line: false,
            char_quote: false,
            colon: false,
        }
    }

    /// Comment and quote rules for a [`crate::highlight::language_for_path`] name.
    #[must_use]
    pub fn for_language(lang: Option<&str>) -> Self {
        match lang {
            Some("python" | "yaml") => Self {
                hash_line: true,
                char_quote: false,
                colon: true,
            },
            Some("rust") => Self {
                hash_line: false,
                char_quote: true,
                colon: false,
            },
            _ => Self::c_like(),
        }
    }
}

/// A foldable region. `start` is the opening line (kept). Lines `start + 1..end` hide.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, Copy)]
enum Mode {
    Code,
    LineComment,
    Block { start: usize },
    Quote(char),
    Template,
}

/// What an opener on the bracket stack is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Open {
    Bracket(char),
    /// `${` inside a template: the matching `}` returns to the template.
    Interp,
}

struct Mark {
    line: usize,
    kind: Open,
}

/// The foldable regions of `text`, innermost first when several open on one line.
#[must_use]
pub fn spans(text: &Rope) -> Vec<Span> {
    spans_with(text, Lex::c_like())
}

/// [`spans`] for `lex`'s comments and quotes.
#[must_use]
pub fn spans_with(text: &Rope, lex: Lex) -> Vec<Span> {
    let n = text.len_lines();
    let mut lines = Vec::with_capacity(n);
    for i in 0..n {
        let start = text.line_to_char(i);
        lines.push(text.slice(start..start + line_len(text, i)).to_string());
    }
    let mut out = brackets(&lines, lex);
    if lex.colon {
        out.extend(indents(&lines, &out));
    }
    out.sort_by_key(|s| (s.start, s.end));
    out.dedup();
    out
}

/// The region the gutter marks on `line`: the innermost span that opens there.
#[must_use]
pub fn opening(spans: &[Span], line: usize) -> Option<Span> {
    spans
        .iter()
        .filter(|s| s.start == line)
        .min_by_key(|s| s.end - s.start)
        .copied()
}

/// Whether a closed gutter marker hides `line`.
///
/// The marker closes only the span [`opening`] shows for that line. A longer span
/// that starts on the same line stays open.
#[must_use]
pub fn hidden(spans: &[Span], closed: &std::collections::BTreeSet<usize>, line: usize) -> bool {
    closed.iter().any(|start| {
        opening(spans, *start).is_some_and(|span| line > span.start && line < span.end)
    })
}

fn brackets(lines: &[String], lex: Lex) -> Vec<Span> {
    let mut out = Vec::new();
    let mut mode = Mode::Code;
    let mut stack: Vec<Mark> = Vec::new();
    for (line_no, line) in lines.iter().enumerate() {
        let chars: Vec<char> = line.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            let ch = chars[i];
            match mode {
                Mode::LineComment => break,
                Mode::Block { start } => {
                    if ch == '*' && chars.get(i + 1) == Some(&'/') {
                        if line_no > start {
                            out.push(Span {
                                start,
                                end: line_no + 1,
                            });
                        }
                        mode = Mode::Code;
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
                Mode::Quote(q) => {
                    if ch == '\\' {
                        i += 2;
                    } else {
                        if ch == q {
                            mode = Mode::Code;
                        }
                        i += 1;
                    }
                }
                Mode::Template => {
                    if ch == '\\' {
                        i += 2;
                    } else if ch == '`' {
                        mode = Mode::Code;
                        i += 1;
                    } else if ch == '$' && chars.get(i + 1) == Some(&'{') {
                        stack.push(Mark {
                            line: line_no,
                            kind: Open::Interp,
                        });
                        mode = Mode::Code;
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
                Mode::Code => {
                    if ch == '/' && chars.get(i + 1) == Some(&'/') {
                        mode = Mode::LineComment;
                        break;
                    }
                    if lex.hash_line && ch == '#' {
                        mode = Mode::LineComment;
                        break;
                    }
                    if ch == '/' && chars.get(i + 1) == Some(&'*') {
                        mode = Mode::Block { start: line_no };
                        i += 2;
                        continue;
                    }
                    if ch == '\'' {
                        // A `'` with no mate on this line is a lifetime (`'a`) or an
                        // apostrophe (`don't`), not a string. A closed `'...'` is skipped.
                        // Rust lifetimes are not a string even when another `'` is later
                        // on the line (`S<'a> { x: &'a`).
                        i = if lex.char_quote {
                            skip_char_or_lifetime(&chars, i)
                        } else {
                            closing_quote(&chars, i).map(|end| end + 1).unwrap_or(i + 1)
                        };
                        continue;
                    }
                    if ch == '"' || ch == '`' {
                        mode = if ch == '`' {
                            Mode::Template
                        } else {
                            Mode::Quote(ch)
                        };
                        i += 1;
                        continue;
                    }
                    if matches!(ch, '{' | '[' | '(') {
                        stack.push(Mark {
                            line: line_no,
                            kind: Open::Bracket(ch),
                        });
                    } else if let Some(want) = closer(ch)
                        && stack.last().is_some_and(|top| match top.kind {
                            Open::Interp => ch == '}',
                            Open::Bracket(open) => open == want,
                        })
                    {
                        let top = stack.pop().expect("the closer matches the opener");
                        let spans_lines = line_no > top.line;
                        if matches!(top.kind, Open::Interp) {
                            mode = Mode::Template;
                        }
                        if spans_lines {
                            out.push(Span {
                                start: top.line,
                                end: line_no + 1,
                            });
                        }
                    }
                    i += 1;
                }
            }
        }
        if matches!(mode, Mode::LineComment | Mode::Quote('"')) {
            // `"` does not cross a line. A template and a block comment do.
            mode = Mode::Code;
        }
    }
    out
}

/// Past a Rust char literal (`'x'`, `'\n'`), or one past a lifetime tick.
fn skip_char_or_lifetime(chars: &[char], open: usize) -> usize {
    let Some(&next) = chars.get(open + 1) else {
        return open + 1;
    };
    if next == '\\' {
        if chars.get(open + 2).is_some_and(|c| *c != '\n') && chars.get(open + 3) == Some(&'\'') {
            return open + 4;
        }
        return open + 1;
    }
    if next != '\'' && chars.get(open + 2) == Some(&'\'') {
        return open + 3;
    }
    open + 1
}

/// The closing `chars[open]` on this line, if one exists. Escaped quotes do not close it.
fn closing_quote(chars: &[char], open: usize) -> Option<usize> {
    let quote = chars[open];
    let mut i = open + 1;
    while i < chars.len() {
        if chars[i] == '\\' {
            i += 2;
            continue;
        }
        if chars[i] == quote {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn closer(ch: char) -> Option<char> {
    match ch {
        '}' => Some('{'),
        ']' => Some('['),
        ')' => Some('('),
        _ => None,
    }
}

fn indent_of(line: &str) -> Option<usize> {
    if line.trim().is_empty() {
        return None;
    }
    let mut n = 0;
    for c in line.chars() {
        match c {
            ' ' => n += 1,
            '\t' => n += 2,
            _ => break,
        }
    }
    Some(n)
}

/// A line that ends with `:` folds the indented lines under it (Python, YAML).
fn indents(lines: &[String], brackets: &[Span]) -> Vec<Span> {
    let open_lines: HashSet<usize> = brackets.iter().map(|s| s.start).collect();
    let mut out = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        if !line.trim_end().ends_with(':') || open_lines.contains(&i) {
            continue;
        }
        let Some(ind) = indent_of(line) else { continue };
        let mut k = i + 1;
        while k < lines.len() && indent_of(&lines[k]).is_none() {
            k += 1;
        }
        let Some(next) = lines.get(k).and_then(|l| indent_of(l)) else {
            continue;
        };
        if next <= ind {
            continue;
        }
        let mut end = k + 1;
        k += 1;
        while k < lines.len() {
            match indent_of(&lines[k]) {
                Some(d) if d > ind => end = k + 1,
                Some(_) => break,
                None => {}
            }
            k += 1;
        }
        if end > i + 1 {
            out.push(Span { start: i, end });
        }
    }
    out
}
