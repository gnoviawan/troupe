//! Formulas in a card, written in TeX. rune-kit draws them off the UI thread in a sandbox, so one
//! shows its source until its picture is ready, and keeps showing it when TeX cannot read it.
//! Everywhere else a reply's `$` stays text, as in the React client ([`as_text`]).

use rune::{Color, El, TextStyle, col, text};
use rune_kit::Markdown;
use theme::Tokens;

use super::markdown_style;
use crate::type_::MONO_XS;

/// `rune_kit::math::may_have_math`, which looks at every byte for the name of a fence: here only
/// at those that can be in one.
pub(super) fn may_have_any(src: &str) -> bool {
    let bytes = src.as_bytes();
    if memchr::memchr2_iter(b'$', b'\\', bytes).any(|at| bytes[at] == b'$' || matches!(bytes.get(at + 1), Some(b'(' | b'['))) {
        return true;
    }
    let is = |at: Option<usize>, word: &[u8]| at.and_then(|at| bytes.get(at..at + word.len())).is_some_and(|found| found.eq_ignore_ascii_case(word));
    (memchr::memmem::find(bytes, b"```").is_some() || memchr::memmem::find(bytes, b"~~~").is_some())
        && (memchr::memchr2_iter(b'x', b'X', bytes).any(|at| is(at.checked_sub(4), b"latex"))
            || memchr::memchr2_iter(b'm', b'M', bytes).any(|at| is(Some(at), b"math")))
}

/// `md` with no formula drawn. Costs the kit's memo of the document, so only for one that may
/// hold a formula.
pub(super) fn as_text(md: Markdown) -> Markdown {
    md.math_renderer(|_, _| None).inline_math_renderer(|_, _| None)
}

/// `md` with its formulas drawn, one that is not ready standing as its source rather than as a
/// code card.
pub(super) fn drawn(md: Markdown, quiet: Color) -> Markdown {
    let source = move |tex: &str, _: &rune_kit::markdown::FenceContext<'_>| {
        Some(col().w_full().min_w(0.0).py(4.0).child(text(tex.trim().to_owned()).font(MONO_XS).color(quiet).wrap()))
    };
    md.fence_placeholder("math", source).fence_placeholder("latex", source)
}

/// The formula `tex` on its own line, or `inline` at the size of the text around it.
pub(super) fn formula(t: &'static Tokens, tex: &str, inline: bool, font: TextStyle, ink: Color) -> Option<El> {
    let tex = repaired(tex);
    let tex = tex.trim();
    if tex.is_empty() {
        return None;
    }
    let src = match (inline, tex.contains('$')) {
        (false, _) => super::cards::fence("math", tex),
        // The kit misses a `\(` that starts a paragraph, so that one is for a formula that holds a `$`.
        (true, true) => format!("\\({}\\)", unmarked(tex)),
        (true, false) => format!("${}$", unmarked(tex).trim_end()),
    };
    let style = markdown_style(t).body_font(font).text(ink);
    let out = drawn(Markdown::new(src), t.colors.muted_foreground).selectable(true).render(&style);
    Some(if inline { out.w_fit() } else { out })
}

/// `tex` on one line, with spaces TeX ignores where Markdown would read emphasis, a link or HTML.
fn unmarked(tex: &str) -> String {
    let mut out = String::with_capacity(tex.len() + 8);
    let mut before = ' ';
    for c in tex.chars() {
        let c = if c.is_whitespace() { ' ' } else { c };
        if matches!(c, '*' | '_' | '~') && !matches!(before, ' ' | '\\') {
            out.push(' ');
        }
        out.push(c);
        if matches!(c, ']' | '<' | '&') {
            out.push(' ');
        }
        before = c;
    }
    out
}

/// The commands whose first letter a string's `\t`, `\n` or `\r` swallows.
const COMMANDS: &[&str] = &[
    "times", "theta", "tau", "text", "to", "tan", "tanh", "top", "triangle", "tilde", "tfrac", "textbf", "textit", "textrm", "therefore", "nu", "ne", "neq", "nabla", "not", "neg",
    "ni", "notin", "nleq", "ngeq", "nmid", "nexists", "nearrow", "nwarrow", "natural", "rho", "right", "rangle", "rightarrow", "rfloor", "rceil", "rvert", "rVert",
];

/// Whether `letter` and the letters `rest` starts with name a command.
fn commands(letter: char, rest: &str) -> bool {
    let word = &rest[..rest.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(rest.len())];
    COMMANDS.iter().any(|c| c.strip_prefix(letter) == Some(word))
}

/// `tex` with the commands put back that a program written with one backslash lost: its string
/// reads `\frac` as a form feed and "rac", and `\times` as a tab and "imes".
fn repaired(tex: &str) -> String {
    let broken = tex.contains(['\u{c}', '\u{8}']) || tex.match_indices('\t').any(|(at, _)| commands('t', &tex[at + 1..]));
    let tex = tex.replace('\u{c}', "\\f").replace('\u{8}', "\\b");
    let mut out = String::with_capacity(tex.len() + 8);
    for (at, c) in tex.char_indices() {
        let before = &tex[..at];
        let row = || before.trim_end_matches([' ', '\t']).ends_with("\\\\");
        // A line break after `\\\\` is a real one, and so is one in a formula that lost nothing else.
        let lost = match c {
            '\t' => Some('t'),
            '\n' if !row() && (broken || before.is_empty() || before.ends_with([' ', '\t'])) => Some('n'),
            '\r' if !row() => Some('r'),
            _ => None,
        };
        match lost.filter(|letter| commands(*letter, &tex[at + 1..])) {
            Some(letter) => out.extend(['\\', letter]),
            None => out.push(c),
        }
    }
    out
}

#[cfg(test)]
#[path = "formulas_tests.rs"]
mod tests;
