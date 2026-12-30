//! What differs between two readings of MEMORY.md, and one difference put
//! back or taken out.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::crew::memory::{line_text, note};
use crate::crew::secrets::contains_secret;

/// The characters of a note that go to a client.
const MAX_SAID: usize = 500;

/// One line of MEMORY.md that is a note.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Line {
    /// The line without its end. `None` once a host that restarted no longer
    /// knows it: a line that looks like a secret is never saved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) raw: Option<String>,
    pub(super) digest: String,
}

impl Line {
    pub(super) fn of(raw: &str) -> Self {
        Self {
            raw: Some(raw.to_string()),
            digest: digest(raw),
        }
    }

    pub(super) fn is_secret(&self) -> bool {
        let raw = self.raw.as_deref();
        raw.is_none_or(|raw| contains_secret(&note(raw).text))
    }

    /// Whether both have the same words. An agent may have written the date anew.
    pub(super) fn says(&self, other: &Self) -> bool {
        match (&self.raw, &other.raw) {
            (Some(raw), Some(other)) => note(raw).text == note(other).text,
            _ => !self.digest.is_empty() && self.digest == other.digest,
        }
    }

    /// What it is the very same line by: its digest, or the id that is written
    /// in it together with its words. An agent may have written the date anew.
    pub(super) fn is_by(&self) -> impl Iterator<Item = String> {
        let digest = Some(self.digest.clone()).filter(|digest| !digest.is_empty());
        let named = self.raw.as_deref().and_then(|raw| {
            let found = note(raw);
            found.added_at?;
            Some(format!("id {} words {}", found.id, words(raw)))
        });
        digest.into_iter().chain(named)
    }

    /// The same, and its words alone. Another line can have those too.
    pub(super) fn known_by(&self) -> impl Iterator<Item = String> {
        let raw = self.raw.as_deref();
        let words = raw.map(|raw| format!("words {}", words(raw)));
        self.is_by().chain(words)
    }

    /// The words as a person reads them.
    pub(super) fn said(&self) -> Option<String> {
        let words = words(self.raw.as_deref()?);
        Some(words.chars().take(MAX_SAID).collect())
    }
}

/// The words of a line, whatever list mark, id and date it has.
pub(super) fn words(raw: &str) -> String {
    let text = note(raw).text;
    let text = text.trim();
    let marks = ["- ", "* ", "+ "];
    let text = marks
        .iter()
        .find_map(|mark| text.strip_prefix(mark))
        .unwrap_or(text);
    text.trim_start().to_string()
}

pub(super) fn digest(raw: &str) -> String {
    format!("{:x}", Sha256::digest(raw.as_bytes()))
}

/// One note that is not in both readings as it was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Change {
    pub(super) before: Option<Line>,
    pub(super) after: Option<Line>,
    /// The id of the line above it, where it is or was. `None` at the top.
    pub(super) below: Option<String>,
}

/// The lines a person would call notes: no headings and no rules.
pub(super) fn is_note(line: &str) -> bool {
    let line = line.trim();
    !line.starts_with('#') && line.chars().any(char::is_alphanumeric)
}

pub(super) fn lines(text: &str) -> Vec<&str> {
    let lines = text.split_inclusive('\n').map(line_text);
    lines.filter(|line| !line.trim().is_empty()).collect()
}

/// What a line is known by: the id that is written in it, and its words. Two
/// that have one of them in common are the same note.
pub(super) fn names(raw: &str) -> Vec<String> {
    let found = note(raw);
    let id = found.added_at.map(|_| format!("id {}", found.id));
    let words = Line::of(raw).said().map(|words| format!("words {words}"));
    id.into_iter().chain(words).collect()
}

/// The id of the line above the one at `at`.
pub(super) fn above(lines: &[&str], at: usize) -> Option<String> {
    Some(note(lines[at.checked_sub(1)?]).id)
}

/// What became of `was`, which is `now` by now: what is gone, changed and new,
/// in the order of the file. A note that only moved is no change.
pub(super) fn changes(was: &str, now: &str) -> Vec<Change> {
    let (was, now) = (lines(was), lines(now));
    let mut left: HashMap<&str, usize> = HashMap::new();
    for line in &was {
        *left.entry(*line).or_default() += 1;
    }
    let mut new = Vec::new();
    for (at, line) in now.iter().enumerate() {
        match left.get_mut(line).filter(|count| **count > 0) {
            Some(count) => *count -= 1,
            None => new.push(at),
        }
    }
    // Of a line that was there more than once, the last ones went.
    let mut gone = Vec::new();
    for (at, line) in was.iter().enumerate().rev() {
        if let Some(count) = left.get_mut(line).filter(|count| **count > 0) {
            *count -= 1;
            gone.push(at);
        }
    }
    gone.reverse();
    // Only the id that is written in a line is the same under other words.
    let mut under: HashMap<String, usize> = HashMap::new();
    for at in new.iter().rev() {
        let found = note(now[*at]);
        if found.added_at.is_some() {
            under.insert(found.id, *at);
        }
    }
    let mut taken = HashSet::new();
    let mut changes = Vec::new();
    for at in gone {
        let old = was[at];
        let known = note(old);
        let after = under.remove(&known.id).map(|at| {
            taken.insert(at);
            now[at]
        });
        if after.is_some_and(|after| note(after).text == known.text) || !is_note(old) {
            continue;
        }
        changes.push(Change {
            before: Some(Line::of(old)),
            after: after.map(Line::of),
            below: above(&was, at),
        });
    }
    let is_new = |at: &usize| !taken.contains(at) && is_note(now[*at]);
    let added = new.into_iter().filter(is_new);
    changes.extend(added.map(|at| Change {
        before: None,
        after: Some(Line::of(now[at])),
        below: above(&now, at),
    }));
    changes
}

/// `text` with `from` replaced by `to`. Without `from`, `to` goes below the
/// line `below`, or to the end when that is gone. `None` when `from` is not
/// there as it was, or when a note like `to` is there already.
pub(super) fn swapped(
    text: &str,
    from: Option<&Line>,
    to: Option<&str>,
    below: Option<&str>,
) -> Option<String> {
    let mut segments: Vec<String> = text.split_inclusive('\n').map(str::to_string).collect();
    if let Some(from) = from {
        let is_it = |segment: &String| digest(line_text(segment)) == from.digest;
        let at = segments.iter().rposition(is_it)?;
        let end = segments[at][line_text(&segments[at]).len()..].to_string();
        match to {
            Some(to) => segments[at] = format!("{to}{end}"),
            None => {
                segments.remove(at);
            }
        }
        return Some(segments.concat());
    }
    let to = to?;
    let id = note(to).id;
    let ids: Vec<String> = segments
        .iter()
        .map(|line| note(line_text(line)).id)
        .collect();
    if ids.contains(&id) {
        return None;
    }
    let at = match below {
        None => 0,
        Some(below) => {
            let above = ids.iter().rposition(|id| id == below);
            above.map_or(segments.len(), |above| above + 1)
        }
    };
    let end = if text.contains("\r\n") { "\r\n" } else { "\n" };
    if at > 0 && !segments[at - 1].ends_with('\n') {
        segments[at - 1].push_str(end);
    }
    segments.insert(at, format!("{to}{end}"));
    Some(segments.concat())
}

#[cfg(test)]
#[path = "lines_tests.rs"]
mod tests;
