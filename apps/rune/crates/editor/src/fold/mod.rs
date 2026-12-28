//! Fold ranges for the code editor's gutter (`foldGutter` in `use-codemirror.ts`).
//!
//! A span starts on the line that opens it. That line stays on screen. The lines after it,
//! through the line that closes it, are the ones a fold hides. CodeMirror takes them from each
//! language's syntax tree. Here [`code`] reads brackets, comments, strings, JSX and Python's
//! blocks, [`markup`] HTML's elements, and [`outline`] Markdown's sections and YAML's keys.

mod code;
mod markup;
mod outline;
#[cfg(test)]
mod recorded_tests;
#[cfg(test)]
mod tests;

use crate::highlight::language_for_path;
use crate::{Rope, line_len};

/// How a language is read while scanning folds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lex {
    /// Any language with brackets, `//` and `/* */`.
    CLike,
    /// JavaScript and TypeScript, which have regular expressions; `jsx` for tags too.
    Script { jsx: bool },
    Css,
    /// A `'` is a char literal (`'x'`) or a lifetime. A string can go over lines.
    Rust,
    /// `#` comments, and a line that ends with `:` opens a block.
    Python,
    Yaml,
    Markdown,
    Html,
}

impl Lex {
    #[must_use]
    pub const fn c_like() -> Self {
        Self::CLike
    }

    /// The rules for the file at `path`.
    #[must_use]
    pub fn for_path(path: &str) -> Self {
        let lower = path.to_ascii_lowercase();
        match language_for_path(path) {
            Some("javascript" | "typescript") => Self::Script { jsx: !lower.ends_with(".ts") },
            lang => Self::for_language(lang),
        }
    }

    /// The rules for a [`crate::highlight::language_for_path`] name.
    #[must_use]
    pub fn for_language(lang: Option<&str>) -> Self {
        match lang {
            Some("python") => Self::Python,
            Some("yaml") => Self::Yaml,
            Some("rust") => Self::Rust,
            Some("css") => Self::Css,
            Some("html") => Self::Html,
            Some("markdown") => Self::Markdown,
            Some("javascript" | "typescript") => Self::Script { jsx: false },
            _ => Self::CLike,
        }
    }
}

/// A foldable region. `start` is the opening line (kept). Lines `start + 1..end` hide.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

/// The foldable regions of `text`, innermost first when several open on one line.
#[must_use]
pub fn spans(text: &Rope) -> Vec<Span> {
    spans_with(text, Lex::c_like())
}

/// [`spans`] by `lex`'s rules.
#[must_use]
pub fn spans_with(text: &Rope, lex: Lex) -> Vec<Span> {
    let mut out = match lex {
        Lex::Markdown => outline::markdown(&text.to_string()),
        Lex::Yaml => {
            let lines: Vec<String> = (0..text.len_lines())
                .map(|i| {
                    let start = text.line_to_char(i);
                    text.slice(start..start + line_len(text, i)).to_string()
                })
                .collect();
            outline::yaml(&lines)
        }
        Lex::Html => markup::html(&text.chars().collect::<Vec<_>>()),
        _ => code::scan(&text.chars().collect::<Vec<_>>(), lex, 0),
    };
    out.sort_by_key(|s| (s.start, s.end));
    out.dedup();
    out
}

/// The region the gutter marks on `line`: the innermost span that opens there.
#[must_use]
pub fn opening(spans: &[Span], line: usize) -> Option<Span> {
    let first = spans.partition_point(|s| s.start < line);
    spans.get(first).filter(|s| s.start == line).copied()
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
