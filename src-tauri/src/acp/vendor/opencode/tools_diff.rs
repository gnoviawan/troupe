//! OpenCode sends the whole file on both sides of a diff. A large one becomes
//! one diff per changed region, and `locations[n].line` says where the n-th
//! starts, as Claude Agent ACP sends them.

use std::collections::HashMap;

use serde_json::{json, Value};

use super::super::{list, text};

/// A side longer than this is trimmed. The client cuts at 64 KiB.
const SIDE: usize = 48 * 1024;
/// All diffs of one call together. The client drops content past 256 KiB.
const TOTAL: usize = 160 * 1024;
const RESERVE: usize = 8 * 1024;
/// The client keeps this many locations.
const MAX_HUNKS: usize = 32;
const CONTEXT: usize = 3;
const MAX_CELLS: usize = 1_000_000;
const MAX_DEPTH: usize = 24;

/// Lines `old.0..old.1` became lines `new.0..new.1`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Change {
    old: (usize, usize),
    new: (usize, usize),
}

impl Change {
    fn removed(&self) -> usize {
        self.old.1 - self.old.0
    }
    fn added(&self) -> usize {
        self.new.1 - self.new.0
    }
}

fn lines(text: &str) -> Vec<&str> {
    text.split_inclusive('\n').collect()
}

fn changes(a: &[&str], b: &[&str]) -> Vec<Change> {
    let mut out = Vec::new();
    range(a, b, Change { old: (0, a.len()), new: (0, b.len()) }, 0, &mut out);
    out
}

fn range(a: &[&str], b: &[&str], mut at: Change, depth: usize, out: &mut Vec<Change>) {
    while at.old.0 < at.old.1 && at.new.0 < at.new.1 && a[at.old.0] == b[at.new.0] {
        at.old.0 += 1;
        at.new.0 += 1;
    }
    while at.old.1 > at.old.0 && at.new.1 > at.new.0 && a[at.old.1 - 1] == b[at.new.1 - 1] {
        at.old.1 -= 1;
        at.new.1 -= 1;
    }
    let (m, n) = (at.removed(), at.added());
    if m == 0 && n == 0 {
        return;
    }
    if m == 0 || n == 0 {
        out.push(at);
    } else if m.saturating_mul(n) <= MAX_CELLS {
        exact(a, b, at, out);
    } else if depth < MAX_DEPTH {
        anchored(a, b, at, depth, out);
    } else {
        out.push(at);
    }
}

fn exact(a: &[&str], b: &[&str], at: Change, out: &mut Vec<Change>) {
    let (m, n) = (at.removed(), at.added());
    let (x, y) = (&a[at.old.0..at.old.1], &b[at.new.0..at.new.1]);
    let w = n + 1;
    let mut table = vec![0u32; (m + 1) * w];
    for i in (0..m).rev() {
        for j in (0..n).rev() {
            table[i * w + j] = if x[i] == y[j] {
                table[(i + 1) * w + j + 1] + 1
            } else {
                table[(i + 1) * w + j].max(table[i * w + j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut from = (0, 0);
    let mut close = |(i, j): (usize, usize), from: (usize, usize)| {
        if (i, j) != from {
            out.push(Change {
                old: (at.old.0 + from.0, at.old.0 + i),
                new: (at.new.0 + from.1, at.new.0 + j),
            });
        }
    };
    while i < m && j < n {
        if x[i] == y[j] {
            close((i, j), from);
            i += 1;
            j += 1;
            from = (i, j);
        } else if table[(i + 1) * w + j] >= table[i * w + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    close((m, n), from);
}

/// Split at lines that occur once on each side.
fn anchored(a: &[&str], b: &[&str], at: Change, depth: usize, out: &mut Vec<Change>) {
    let mut seen: HashMap<&str, (u32, u32, usize)> = HashMap::new();
    for line in &a[at.old.0..at.old.1] {
        seen.entry(line).or_default().0 += 1;
    }
    for (j, line) in b.iter().enumerate().take(at.new.1).skip(at.new.0) {
        if let Some(entry) = seen.get_mut(line) {
            entry.1 += 1;
            entry.2 = j;
        }
    }
    let mut from = (at.old.0, at.new.0);
    let mut any = false;
    for (i, line) in a.iter().enumerate().take(at.old.1).skip(at.old.0) {
        let Some(&(1, 1, j)) = seen.get(line) else { continue };
        if j < from.1 {
            continue;
        }
        any = true;
        range(a, b, Change { old: (from.0, i), new: (from.1, j) }, depth + 1, out);
        from = (i + 1, j + 1);
    }
    if any {
        range(a, b, Change { old: (from.0, at.old.1), new: (from.1, at.new.1) }, depth + 1, out);
    } else {
        out.push(at);
    }
}

/// Changes with their context, joined where the context meets. At most
/// `limit` regions: the closest ones join first.
fn regions(changes: &[Change], old: usize, new: usize, limit: usize) -> Vec<Change> {
    let gap = |k: usize| changes[k + 1].old.0 - changes[k].old.1;
    let mut gaps: Vec<usize> = (0..changes.len().saturating_sub(1)).collect();
    gaps.sort_by_key(|&k| std::cmp::Reverse(gap(k)));
    let mut split = vec![false; changes.len()];
    for &k in gaps.iter().take(limit.saturating_sub(1)) {
        split[k] = gap(k) > 2 * CONTEXT;
    }
    let mut out: Vec<Change> = Vec::new();
    for (k, change) in changes.iter().enumerate() {
        match out.last_mut() {
            Some(last) if !split[k - 1] => {
                last.old.1 = change.old.1;
                last.new.1 = change.new.1;
            }
            _ => out.push(*change),
        }
    }
    for region in &mut out {
        let before = CONTEXT.min(region.old.0).min(region.new.0);
        let after = CONTEXT.min(old - region.old.1).min(new - region.new.1);
        region.old = (region.old.0 - before, region.old.1 + after);
        region.new = (region.new.0 - before, region.new.1 + after);
    }
    out
}

/// The lines joined, cut at a line end past `max`. `true` when cut.
fn joined(lines: &[&str], max: usize) -> (String, bool) {
    let mut out = String::new();
    for line in lines {
        if out.len() + line.len() > max {
            if out.is_empty() {
                let mut end = max;
                while !line.is_char_boundary(end) {
                    end -= 1;
                }
                out.push_str(&line[..end]);
            }
            return (out, true);
        }
        out.push_str(line);
    }
    (out, false)
}

fn is_diff(item: &Value) -> bool {
    text(item, "type") == Some("diff")
}

fn sides(item: &Value) -> (Option<&str>, &str) {
    (item["oldText"].as_str(), item["newText"].as_str().unwrap_or_default())
}

/// What trimming left out.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Cut {
    pub added: usize,
    pub removed: usize,
}

/// Trim the diffs of `call` when they are large. Returns the counts of the
/// whole change when even the trimmed diffs had to be cut.
pub(super) fn trim(call: &mut Value) -> Option<Cut> {
    let content = list(call, "content");
    let diffs: Vec<&Value> = content.iter().filter(|item| is_diff(item)).collect();
    let size = |item: &&Value| {
        let (old, new) = sides(item);
        old.map_or(0, str::len) + new.len()
    };
    let large = diffs.iter().any(|item| {
        let (old, new) = sides(item);
        old.map_or(0, str::len) > SIDE || new.len() > SIDE
    });
    if diffs.is_empty() || !(large || diffs.iter().map(size).sum::<usize>() > TOTAL) {
        return None;
    }
    let count = diffs.len();
    let mut spare = MAX_HUNKS.saturating_sub(count);
    let mut room = TOTAL;
    let mut whole = Cut { added: 0, removed: 0 };
    let mut cut = false;
    let mut kept = Vec::new();
    let mut locations = Vec::new();
    let mut paths: Vec<String> = Vec::new();
    let mut left = count;
    for item in content {
        if !is_diff(item) {
            kept.push(item.clone());
            continue;
        }
        let path = item["path"].as_str().unwrap_or_default();
        paths.push(path.to_string());
        let (old, new) = sides(item);
        // Each later file keeps a little; this one may take the rest.
        left -= 1;
        let share = room.saturating_sub(left * RESERVE).max(room / (left + 1));
        let (a, b) = (lines(old.unwrap_or_default()), lines(new));
        let found = changes(&a, &b);
        whole.added += found.iter().map(Change::added).sum::<usize>();
        whole.removed += found.iter().map(Change::removed).sum::<usize>();
        let mut spent = 0;
        if found.is_empty() {
            let (shown, _) = joined(&b, 2048);
            spent += 2 * shown.len();
            kept.push(json!({ "type": "diff", "path": path, "oldText": old.map(|_| shown.clone()), "newText": shown }));
            locations.push(json!({ "path": path, "line": 1 }));
        }
        let one_sided = a.is_empty() || b.is_empty();
        let parts = regions(&found, a.len(), b.len(), spare + 1);
        spare = spare.saturating_sub(parts.len().saturating_sub(1));
        for (n, region) in parts.into_iter().enumerate() {
            let free = share.saturating_sub(spent);
            let max = SIDE.min(if one_sided { free } else { free / 2 });
            if max < 64 && n > 0 {
                cut = true;
                break;
            }
            let (before, cut_before) = joined(&a[region.old.0..region.old.1], max);
            let (after, cut_after) = joined(&b[region.new.0..region.new.1], max);
            cut |= cut_before || cut_after;
            spent += before.len() + after.len();
            kept.push(json!({ "type": "diff", "path": path, "oldText": old.map(|_| before), "newText": after }));
            locations.push(json!({ "path": path, "line": region.new.0 + 1 }));
        }
        room = room.saturating_sub(spent);
    }
    // Files the call names without a diff stay named.
    for location in list(call, "locations") {
        if text(location, "path").is_some_and(|p| !paths.iter().any(|path| path == p)) {
            locations.push(location.clone());
        }
    }
    log::debug!("[acp-opencode] trimmed {count} large diff(s) to {} region(s)", locations.len());
    call["content"] = Value::Array(kept);
    call["locations"] = Value::Array(locations);
    cut.then_some(whole)
}

#[cfg(test)]
#[path = "tools_diff_tests.rs"]
mod tests;
