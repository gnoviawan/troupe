//! The Markdown outline behind the editor's table of contents (`outline/` in the React
//! client): headings in source order, fenced code skipped, ATX and setext headings read,
//! inline markup reduced to the text the panel shows, and collapse state applied as a tree.

use std::collections::BTreeSet;

use troupe_editor::{Rope, line_len};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heading {
    pub level: u8,
    pub text: String,
    /// Zero-based source line.
    pub line: usize,
    /// Stable collapse key: `level:text:index`, as the React outline keys it.
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub heading: Heading,
    /// One for a top-level visible heading, deeper under its visible parent.
    pub depth: usize,
    /// This heading has a deeper visible child and can collapse.
    pub parent: bool,
    pub collapsed: bool,
    /// Descendants hidden by this row's collapsed state.
    pub hidden: usize,
}

fn lines(text: &Rope) -> Vec<String> {
    (0..text.len_lines())
        .map(|i| {
            let start = text.line_to_char(i);
            text.slice(start..start + line_len(text, i))
                .to_string()
                .trim_end_matches(['\r', '\n'])
                .to_owned()
        })
        .collect()
}

fn fence(line: &str) -> Option<(char, usize)> {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 {
        return None;
    }
    let ch = trimmed.chars().next().filter(|c| *c == '`' || *c == '~')?;
    let run = trimmed.chars().take_while(|c| *c == ch).count();
    (run >= 3).then_some((ch, run))
}

fn atx(line: &str) -> Option<(u8, String)> {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 {
        return None;
    }
    let level = trimmed.chars().take_while(|c| *c == '#').count();
    if !(1..=6).contains(&level) {
        return None;
    }
    let rest = &trimmed[level..];
    if !rest.is_empty() && !rest.starts_with([' ', '\t']) {
        return None;
    }
    let mut text = rest.trim().to_owned();
    // An ATX closing sequence is optional and is preceded by whitespace.
    let closed = text.trim_end();
    let hashes = closed.bytes().rev().take_while(|b| *b == b'#').count();
    if hashes > 0
        && closed.len() > hashes
        && closed.as_bytes().get(closed.len() - hashes - 1).is_some_and(|b| matches!(b, b' ' | b'\t'))
    {
        text = closed[..closed.len() - hashes].trim_end().to_owned();
    }
    Some((level as u8, text))
}

fn setext_underline(line: &str) -> Option<u8> {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 {
        return None;
    }
    let t = trimmed.trim();
    if !t.is_empty() && t.chars().all(|c| c == '=') {
        Some(1)
    } else if !t.is_empty() && t.chars().all(|c| c == '-') {
        Some(2)
    } else {
        None
    }
}

/// Lines taken by a leading YAML front matter block (`---` through a closing `---` or `...`),
/// as React's `splitFrontmatter` reads it. An unclosed block is ordinary Markdown.
fn front_matter_len(lines: &[String]) -> usize {
    if lines.first().map(|l| l.trim_start_matches('\u{feff}')) != Some("---") {
        return 0;
    }
    lines
        .iter()
        .skip(1)
        .position(|l| l == "---" || l == "...")
        .map_or(0, |close| close + 2)
}

/// All headings in `text`, before the panel's depth filter.
#[must_use]
pub fn headings(text: &Rope) -> Vec<Heading> {
    let lines = lines(text);
    let mut out = Vec::new();
    let mut open_fence: Option<(char, usize)> = None;
    let mut previous: Option<(usize, String)> = None;
    let skip = front_matter_len(&lines);
    for (i, line) in lines.iter().enumerate().skip(skip) {
        if let Some((ch, run)) = open_fence {
            let trimmed = line.trim();
            let close_len = trimmed.chars().take_while(|c| *c == ch).count();
            if close_len >= run && trimmed.chars().nth(close_len).is_none() {
                open_fence = None;
            }
            previous = None;
            continue;
        }
        if let Some(f) = fence(line) {
            open_fence = Some(f);
            previous = None;
            continue;
        }
        if let Some((level, text)) = atx(line) {
            if !text.is_empty() {
                out.push((level, text, i));
            }
            previous = None;
            continue;
        }
        if let Some(level) = setext_underline(line)
            && let Some((_, text)) = previous.take()
            && !text.is_empty()
        {
            out.push((level, text, i - 1));
            continue;
        }
        if line.trim().is_empty() || atx(line).is_some() || line.starts_with("    ") {
            previous = None;
        } else {
            previous = Some((i, line.trim().to_owned()));
        }
    }
    let mut seen = std::collections::BTreeMap::<(u8, String), usize>::new();
    out.into_iter()
        .map(|(level, text, line)| {
            let base = (level, text.clone());
            let index = seen.get(&base).copied().unwrap_or(0);
            seen.insert(base, index + 1);
            Heading {
                key: format!("{level}:{text}:{index}"),
                level,
                text,
                line,
            }
        })
        .collect()
}

/// The rows the panel shows at `max_level`, with `collapsed` keys applied. Hidden descendant
/// counts mirror `collapsedHiddenCounts` in the React outline store.
#[must_use]
pub fn rows(all: &[Heading], max_level: u8, collapsed: &BTreeSet<String>) -> Vec<Row> {
    let filtered: Vec<&Heading> = all.iter().filter(|h| h.level <= max_level).collect();
    let min_level = filtered.iter().map(|h| h.level).min().unwrap_or(6);
    let mut out: Vec<Row> = Vec::new();
    // Open ancestors: their level and, when collapsed, their row in `out`. As in React's
    // `buildOutlineModel`, a nested collapsed parent counts only rows its expanded ancestors
    // did not already hide.
    let mut stack: Vec<(u8, Option<usize>)> = Vec::new();
    for (i, h) in filtered.iter().enumerate() {
        while stack.last().is_some_and(|(level, _)| *level >= h.level) {
            stack.pop();
        }
        let parent = filtered.get(i + 1).is_some_and(|next| next.level > h.level);
        if let Some(hidden_by) = stack.iter().find_map(|(_, row)| *row) {
            out[hidden_by].hidden += 1;
            stack.push((h.level, None));
            continue;
        }
        let is_collapsed = parent && collapsed.contains(&h.key);
        out.push(Row {
            heading: (*h).clone(),
            depth: usize::from(h.level.saturating_sub(min_level)) + 1,
            parent,
            collapsed: is_collapsed,
            hidden: 0,
        });
        stack.push((h.level, is_collapsed.then_some(out.len() - 1)));
    }
    out
}

/// `buildOutlineModel`'s `parentKeys`: every heading at or above `max_level` whose next one
/// there is deeper, hidden under a collapsed parent or not ("Collapse all" collapses these).
#[must_use]
pub fn parent_keys(all: &[Heading], max_level: u8) -> Vec<String> {
    let filtered: Vec<&Heading> = all.iter().filter(|h| h.level <= max_level).collect();
    filtered
        .iter()
        .enumerate()
        .filter(|(i, h)| filtered.get(i + 1).is_some_and(|next| next.level > h.level))
        .map(|(_, h)| h.key.clone())
        .collect()
}

/// `formatDepthLabel`: `H1` for level one, `H1–H<n>` beyond it.
#[must_use]
pub fn depth_label(level: u8) -> String {
    if level <= 1 {
        "H1".to_owned()
    } else {
        format!("H1–H{level}")
    }
}

#[cfg(test)]
#[path = "outline_tests.rs"]
mod tests;
