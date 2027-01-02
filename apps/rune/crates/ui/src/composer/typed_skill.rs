//! Skills called by name with `$`: which words after a `$` can name one, and the exact names a
//! draft still holds as text when it is sent. The rules follow T3 Code's composer
//! (`composerTrigger.ts`, `composerInlineTokens.ts`): money is never a skill, nor is code.

use std::ops::Range;

use rune::TextEdit;

use super::doc::{Pill, is_js_space};
use super::field::{is_boundary, pill_id, pill_of};

/// A skill's name: letters, digits and the marks that join them (`plugin:skill`, `gpt-4.1`).
fn is_name_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '-' | '_' | ':' | '.')
}

/// Whether what follows a `$` can still become a skill's name: not `${HOME}` or `$(pwd)`, not
/// money, and not a shell variable. The empty query, a `$` alone, can.
pub(super) fn is_query(query: &str) -> bool {
    query.chars().all(is_name_char) && !is_amount(query) && !is_shell_variable(query)
}

/// `$5`, `$9.99`, `$20k`, `$3bn`, `$5-10`. A name may start with a digit too (`3d-scene`), so a
/// letter that is no unit, or a dash before a letter, makes it one.
fn is_amount(query: &str) -> bool {
    let number = query.trim_start_matches('.');
    if !number.starts_with(|c: char| c.is_ascii_digit()) {
        return false;
    }
    let rest = number.trim_start_matches(|c: char| c.is_ascii_digit() || matches!(c, '.' | '_'));
    let mut after = rest.chars();
    let after = match after.next().map(|c| c.to_ascii_lowercase()) {
        Some('k') => after.as_str(),
        Some('m' | 'b' | 't') => after.as_str().strip_prefix(['n', 'N']).unwrap_or(after.as_str()),
        _ => rest,
    };
    let mut after = after.chars();
    after.next().is_none_or(|c| !c.is_alphanumeric()) && !after.next().is_some_and(char::is_alphabetic)
}

/// `$PATH`, `$AWS_REGION`: capitals throughout. One capital may still start a name.
fn is_shell_variable(query: &str) -> bool {
    query.len() > 1 && query.starts_with(|c: char| c.is_ascii_uppercase() || c == '_') && query.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

/// The `$name` words of `edit` that are text, not pills and not code: each word's range and its
/// name. The punctuation that ends a sentence is not part of either.
fn words(edit: &TextEdit) -> Vec<(Range<usize>, &str)> {
    let text = &edit.text;
    let pills: Vec<Range<usize>> = edit.pills().map(|(range, _)| range).collect();
    let code = code_ranges(text);
    let inside = |ranges: &[Range<usize>], at: usize| ranges.iter().any(|r| r.contains(&at));
    let mut found = Vec::new();
    for (at, _) in text.match_indices('$') {
        if !is_boundary(edit, at) || inside(&pills, at) || inside(&code, at) {
            continue;
        }
        let from = at + 1;
        let stop = pills.iter().map(|r| r.start).filter(|s| *s >= from).min().unwrap_or(text.len());
        let run = &text[from..stop];
        let run = &run[..run.find(|c| !is_name_char(c)).unwrap_or(run.len())];
        let name = run.trim_end_matches(['.', ':']);
        let ends = text[from + run.len()..stop].chars().next().is_none_or(|c| is_js_space(c) || matches!(c, ',' | ';' | '!' | '?' | ')' | ']' | '"' | '\'' | '…' | '’' | '”'));
        if ends && !name.is_empty() && is_query(name) {
            found.push((at..from + name.len(), name));
        }
    }
    found
}

/// Fenced blocks and inline code.
fn code_ranges(text: &str) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    let mut fence: Option<(&str, usize)> = None;
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        let start = at;
        at += line.len();
        let body = line.trim_start();
        if let Some((mark, from)) = fence {
            if body.starts_with(mark) {
                ranges.push(from..at);
                fence = None;
            }
            continue;
        }
        if let Some(mark) = ["```", "~~~"].into_iter().find(|mark| body.starts_with(mark)) {
            fence = Some((mark, start));
            continue;
        }
        let mut from = 0;
        while let Some(open) = line[from..].find('`').map(|n| n + from) {
            let ticks = line[open..].bytes().take_while(|b| *b == b'`').count();
            let body = open + ticks;
            match line[body..].find(&line[open..body]) {
                Some(close) => {
                    let end = body + close + ticks;
                    ranges.push(start + open..start + end);
                    from = end;
                }
                None => from = body,
            }
        }
    }
    // A fence nobody closed runs to the end.
    ranges.extend(fence.map(|(_, from)| from..text.len()));
    ranges
}

/// Whether `at` is in code as it is being typed: also after a backtick its line has not closed.
pub(super) fn in_code(text: &str, at: usize) -> bool {
    if code_ranges(text).iter().any(|r| r.contains(&at)) {
        return true;
    }
    let line = text[..at].rfind('\n').map_or(0, |n| n + 1);
    let closed = code_ranges(&text[line..at]);
    text[line..at].match_indices('`').any(|(tick, _)| !closed.iter().any(|r| r.contains(&tick)))
}

/// The pill of `known` (name, pill) that `name` names: as it is spelled, else in any case.
fn named<'a>(known: &'a [(String, Pill)], name: &str) -> Option<&'a Pill> {
    let same = name.to_lowercase();
    known.iter().find(|(n, _)| n == name).or_else(|| known.iter().find(|(n, _)| n.to_lowercase() == same)).map(|(_, pill)| pill)
}

/// Whether `edit` holds a command pill: a message takes one.
pub fn has_command(edit: &TextEdit) -> bool {
    edit.pills().any(|(_, id)| matches!(pill_of(id), Some(Pill::Command { .. })))
}

/// Whether `edit` holds a `$name` that may be a skill's.
pub fn has_words(edit: &TextEdit) -> bool {
    !words(edit).is_empty()
}

/// Turns each `$name` of `known` (name, pill) that is still text into its pill, as one undo
/// step. A command past the message's first stays text. Returns how many there were.
pub fn resolve(edit: &mut TextEdit, known: &[(String, Pill)]) -> usize {
    let mut commands = usize::from(has_command(edit));
    let found: Vec<(Range<usize>, Pill)> = words(edit)
        .into_iter()
        .filter_map(|(range, name)| {
            let pill = named(known, name)?.clone();
            commands += usize::from(matches!(pill, Pill::Command { .. }));
            (commands < 2 || !matches!(pill, Pill::Command { .. })).then_some((range, pill))
        })
        .collect();
    if found.is_empty() {
        return 0;
    }
    edit.undo_group(|e| {
        // From the end, so the ranges before it still hold.
        for (range, pill) in found.iter().rev() {
            e.replace_with_pill(range.clone(), pill_id(pill), &pill.label());
        }
    });
    let end = edit.text.len();
    edit.set_caret(end);
    found.len()
}
