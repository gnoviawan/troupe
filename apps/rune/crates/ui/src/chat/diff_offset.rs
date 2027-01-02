//! Where a diff sits in its file. Claude Agent ACP sends one diff per hunk and, in
//! `locations[n].line`, the 1-based line that hunk starts at (`toolUpdateFromDiffToolResponse`
//! in its `src/diff.ts`).

use model::acp::types::Object;
use serde_json::Value;

use super::diff::{Kind, Line};

/// The lines to add to a diff's own 1-based numbers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Offset {
    pub old: usize,
    pub new: usize,
}

impl Offset {
    /// The gutter number of `line`: its new-file line, or its old one when it was removed.
    pub fn number(self, line: &Line) -> Option<usize> {
        match (line.new_line, line.old_line) {
            (Some(n), _) => Some(n.saturating_add(self.new)),
            (None, Some(n)) => Some(n.saturating_add(self.old)),
            (None, None) => None,
        }
    }

    pub fn new_line(self, line: usize) -> usize {
        line.saturating_add(self.new)
    }
}

fn is_diff(item: &Value) -> bool {
    item.get("type").and_then(Value::as_str) == Some("diff")
}

fn path(item: &Value) -> &str {
    item.get("path").and_then(Value::as_str).unwrap_or("")
}

fn line(location: &Value) -> Option<usize> {
    location.get("line")?.as_u64().filter(|n| *n > 0).and_then(|n| usize::try_from(n).ok())
}

/// The offset of each diff in `tool`'s content, in order. The n-th diff takes the n-th
/// location when that names the same file. The location gives the new side only; earlier
/// hunks of the same file tell how far the old side has drifted from it.
pub fn offsets(tool: &Object) -> Vec<Offset> {
    let list = |key: &str| tool.get(key).and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    let locations = list("locations");
    let mut drift: Vec<(&str, isize)> = Vec::new();
    list("content")
        .iter()
        .filter(|item| is_diff(item))
        .enumerate()
        .map(|(n, item)| {
            let file = path(item);
            let Some(start) = locations.get(n).filter(|l| !file.is_empty() && path(l) == file).and_then(line) else {
                return Offset::default();
            };
            let new = start - 1;
            let at = drift.iter().position(|(f, _)| *f == file).unwrap_or_else(|| {
                drift.push((file, 0));
                drift.len() - 1
            });
            let old = new.saturating_add_signed(-drift[at].1);
            let lines = super::diff::lines_of(item.get("oldText").and_then(Value::as_str), item.get("newText").and_then(Value::as_str).unwrap_or(""));
            drift[at].1 += lines.iter().map(|l| match l.kind {
                Kind::Added => 1,
                Kind::Removed => -1,
                Kind::Context => 0,
            }).sum::<isize>();
            Offset { old, new }
        })
        .collect()
}

/// The gutter's width: 40 points, wider for numbers past four digits.
pub fn gutter(lines: &[Line], offset: Offset) -> f32 {
    let widest = lines.iter().filter_map(|l| offset.number(l)).max().unwrap_or(0);
    let digits = widest.checked_ilog10().unwrap_or(0) + 1;
    40.0 + 8.0 * digits.saturating_sub(4) as f32
}
