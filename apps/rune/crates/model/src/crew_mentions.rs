//! `@Name` in a group: what a message being written sends, and where a written one names a
//! member. The host takes ids; the text carries the names as a person reads them.

use std::ops::Range;

use crate::crew::CrewMemberView;

/// The link a named member is drawn from in a member's Markdown.
pub const SCHEME: &str = "troupe-member:";

/// Each `@Name` in `text`, with the member it names: the longest name that fits, whole.
#[must_use]
pub fn find<'a>(text: &str, members: &[&'a CrewMemberView]) -> Vec<(Range<usize>, &'a CrewMemberView)> {
    let mut out = Vec::new();
    let mut end = 0;
    for (at, _) in text.match_indices('@') {
        let inside_word = text[..at].chars().next_back().is_some_and(char::is_alphanumeric);
        if at < end || inside_word {
            continue;
        }
        let rest = &text[at + 1..];
        let named = members.iter().filter(|m| !m.name.is_empty() && starts_with(rest, &m.name));
        let Some(member) = named.max_by_key(|m| m.name.len()) else { continue };
        end = at + 1 + member.name.len();
        out.push((at..end, *member));
    }
    out
}

/// Whether `text` starts with `name`, in any case, and the name ends there.
fn starts_with(text: &str, name: &str) -> bool {
    let Some((start, rest)) = text.split_at_checked(name.len()) else { return false };
    start.eq_ignore_ascii_case(name) && !rest.chars().next().is_some_and(|c| c.is_alphanumeric() || c == '_')
}

/// A person's message as it is shown: each name without its "@", and where the names are.
#[must_use]
pub fn shown<'a>(text: &str, members: &[&'a CrewMemberView]) -> (String, Vec<(Range<usize>, &'a CrewMemberView)>) {
    let mut out = String::with_capacity(text.len());
    let mut chips = Vec::new();
    let mut from = 0;
    for (range, member) in find(text, members) {
        out.push_str(&text[from..range.start]);
        let start = out.len();
        out.push_str(&member.name);
        chips.push((start..out.len(), member));
        from = range.end;
    }
    out.push_str(&text[from..]);
    (out, chips)
}

/// What a written message sends: its text with "@" before each picked name, and the ids of who
/// it names, in the order they come. `picked` are the field's chips. A group member's name typed
/// in full counts too.
#[must_use]
pub fn message(text: &str, picked: &[(Range<usize>, String)], group: &[&CrewMemberView]) -> (String, Vec<String>) {
    let mut out = String::with_capacity(text.len() + picked.len());
    let mut named: Vec<(usize, String)> = Vec::new();
    let mut from = 0;
    for (range, id) in picked.iter().filter(|(range, _)| range.end <= text.len()) {
        if range.start < from {
            continue;
        }
        out.push_str(&text[from..range.start]);
        named.push((out.len(), id.clone()));
        out.push('@');
        out.push_str(&text[range.clone()]);
        from = range.end;
    }
    out.push_str(&text[from..]);
    for (range, member) in find(&out, group) {
        if named.iter().all(|(at, _)| *at != range.start) {
            named.push((range.start, member.id.clone()));
        }
    }
    named.sort_by_key(|(at, _)| *at);
    let mut ids: Vec<String> = Vec::new();
    for (_, id) in named {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    (out.trim().to_owned(), ids)
}

/// A member's Markdown with each `@Name` as a link of [`SCHEME`]. Code and links stay as they are.
#[must_use]
pub fn linked(markdown: &str, members: &[&CrewMemberView]) -> String {
    if !markdown.contains('@') {
        return markdown.to_owned();
    }
    let plain = |c: char| !matches!(c, '[' | ']' | '\\' | '<' | '>' | '`' | '*' | '_');
    let members: Vec<&CrewMemberView> = members.iter().copied().filter(|m| m.name.chars().all(plain)).collect();
    let mut out = String::with_capacity(markdown.len() + 64);
    let mut fence: Option<&str> = None;
    for line in markdown.split_inclusive('\n') {
        let start = line.trim_start();
        let mark = ["```", "~~~"].into_iter().find(|mark| start.starts_with(*mark));
        match (fence, mark) {
            (Some(open), Some(mark)) if open == mark => fence = None,
            (None, Some(mark)) => fence = Some(mark),
            (None, None) if !line.starts_with("    ") && !line.starts_with('\t') => {
                link_line(line, &members, &mut out);
                continue;
            }
            _ => {}
        }
        out.push_str(line);
    }
    out
}

fn link_line(line: &str, members: &[&CrewMemberView], out: &mut String) {
    let mut from = 0;
    for (range, member) in find(line, members) {
        // Inside inline code, or inside a link's text or target.
        let before = &line[..range.start];
        let code = before.matches('`').count() % 2 == 1;
        let link = before.rfind(['[', '(', '<']).is_some_and(|open| {
            let close = match before.as_bytes()[open] {
                b'[' => ']',
                b'(' => ')',
                _ => '>',
            };
            let target = before.as_bytes()[open] != b'(' || before[..open].ends_with(']');
            target && !before[open..].contains(close)
        });
        if code || link {
            continue;
        }
        out.push_str(&line[from..range.start]);
        out.push_str(&format!("[{}]({SCHEME}{})", member.name, member.id));
        from = range.end;
    }
    out.push_str(&line[from..]);
}

#[cfg(test)]
#[path = "crew_mentions_tests.rs"]
mod tests;
