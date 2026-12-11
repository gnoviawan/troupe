//! Checklists in a note body (`lib/thread-notes/note-markdown.ts`): `- [ ] item`,
//! `- [x] item` and the shorthand `[] item` lines, split from the prose around them so the
//! card can draw live checkboxes, and toggled in place by line index.

/// One checklist line: done or not, its line index in the body, and the item's text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckItem {
    pub checked: bool,
    pub line: usize,
    pub text: String,
}

/// A run of the body: prose (rendered as Markdown) or consecutive checklist lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoteSegment {
    Prose(String),
    Checklist(Vec<CheckItem>),
}

/// `CHECK_RE` (`^(\s*(?:[-*+]\s+)?)\[( |x|X)?\](?:\s+(.*))?$`): the prefix's byte length, the
/// mark, and the item text.
fn check_line(line: &str) -> Option<(usize, bool, &str)> {
    let indent = line.len() - line.trim_start().len();
    let mut rest = &line[indent..];
    if let Some(after) = rest.strip_prefix(['-', '*', '+']) {
        let gap = after.len() - after.trim_start().len();
        if gap == 0 {
            return None;
        }
        rest = &after[gap..];
    }
    let prefix = line.len() - rest.len();
    let rest = rest.strip_prefix('[')?;
    let (checked, rest) = match rest.as_bytes().first() {
        Some(b' ') => (false, &rest[1..]),
        Some(b'x' | b'X') => (true, &rest[1..]),
        _ => (false, rest),
    };
    let rest = rest.strip_prefix(']')?;
    if rest.is_empty() {
        return Some((prefix, checked, ""));
    }
    let item = rest.trim_start();
    if item.len() == rest.len() {
        return None;
    }
    Some((prefix, checked, item))
}

/// `FENCE_RE`: a line opening (or closing) a fenced code block, and its marker run.
fn fence(line: &str) -> Option<&str> {
    let t = line.trim_start();
    let ch = t.chars().next().filter(|c| *c == '`' || *c == '~')?;
    let run = t.len() - t.trim_start_matches(ch).len();
    (run >= 3).then(|| &t[..run])
}

/// Splits `source` into prose and checklist runs. Lines inside fenced code stay prose.
#[must_use]
pub fn note_segments(source: &str) -> Vec<NoteSegment> {
    let source = source.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = Vec::new();
    let mut prose: Vec<&str> = Vec::new();
    let mut items: Vec<CheckItem> = Vec::new();
    let mut open: Option<String> = None;
    for (line_no, line) in source.split('\n').enumerate() {
        if let Some(marker) = &open {
            if fence(line).is_some_and(|run| run.starts_with(&marker[..1]) && run.len() >= marker.len() && line.trim() == run) {
                open = None;
            }
            prose.push(line);
            continue;
        }
        if let Some((_, checked, text)) = check_line(line) {
            if !prose.is_empty() {
                out.push(NoteSegment::Prose(prose.join("\n")));
                prose.clear();
            }
            items.push(CheckItem { checked, line: line_no, text: text.to_owned() });
            continue;
        }
        if !items.is_empty() {
            out.push(NoteSegment::Checklist(std::mem::take(&mut items)));
        }
        if let Some(run) = fence(line) {
            open = Some(run.to_owned());
        }
        prose.push(line);
    }
    if !items.is_empty() {
        out.push(NoteSegment::Checklist(items));
    }
    if prose.iter().any(|l| !l.trim().is_empty()) {
        out.push(NoteSegment::Prose(prose.join("\n")));
    }
    out.retain(|s| !matches!(s, NoteSegment::Prose(p) if p.trim().is_empty()));
    out
}

/// `toggleChecklistLine`: flips the checklist item on `line`; anything else is unchanged.
#[must_use]
/// Lines are counted as `note_segments` counts them (CRLF, CR or LF), and each line break is
/// kept as it was.
pub fn toggle_checklist_line(source: &str, line: usize) -> String {
    let mut start = 0;
    let mut n = 0;
    let bytes = source.as_bytes();
    let mut i = 0;
    let mut range = None;
    while i <= bytes.len() {
        let end = i == bytes.len() || bytes[i] == b'\n' || bytes[i] == b'\r';
        if end {
            if n == line {
                range = Some((start, i));
                break;
            }
            n += 1;
            if i + 1 < bytes.len() && bytes[i] == b'\r' && bytes[i + 1] == b'\n' {
                i += 1;
            }
            start = i + 1;
        }
        i += 1;
    }
    let Some((from, to)) = range else { return source.to_owned() };
    let current = &source[from..to];
    let Some((prefix, checked, _)) = check_line(current) else { return source.to_owned() };
    let Some(close) = current[prefix..].find(']').map(|at| prefix + at) else { return source.to_owned() };
    format!("{}{}[{}]{}{}", &source[..from], &current[..prefix], if checked { ' ' } else { 'x' }, &current[close + 1..], &source[to..])
}

#[cfg(test)]
#[path = "note_markdown_tests.rs"]
mod tests;
