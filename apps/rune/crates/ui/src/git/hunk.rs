//! Per-hunk stage and unstage actions (`GitDiffView`'s `HunkActionBar`): the patch of
//! exactly one displayed hunk, the line its control hangs under in `rune-kit`'s diff view,
//! and the small bordered button React draws on the hunk header.

use rune::{El, row, text};
use rune_kit::diff::{DiffMode, DiffState, FileDiff, Hunk, Line, LineKind, LineRef, Side};
use theme::Tokens;

use crate::type_::TEXT_XS_MEDIUM;

/// One hunk action in a file diff: where its annotation attaches and the patch pressing it sends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HunkAction {
    pub file: usize,
    pub hunk: usize,
    pub at: LineRef,
    pub patch: String,
}

/// `buildHunkPatches`: one self-contained patch per hunk of `file`, in diff order. Binary
/// files have no hunks, so they get no action. The patch text comes from the raw diff, never
/// rebuilt from display lines, so a click acts on exactly the hunk captured with it.
pub fn actions(diff: &str, files: &[FileDiff], path: &str) -> Vec<HunkAction> {
    let raw = raw_patches(diff, path);
    let mut out = Vec::new();
    let mut raw_index = 0;
    for (file, diff) in files.iter().enumerate() {
        // `rune-kit` cuts the spaces off the end of a name.
        let shown = diff.new_path.as_deref().or(diff.old_path.as_deref());
        let file_matches = shown.is_some_and(|shown| shown == path || shown == path.trim_end());
        for (hunk, lines) in diff.hunks.iter().enumerate() {
            let patch = file_matches.then(|| raw.get(raw_index).cloned()).flatten();
            if file_matches {
                raw_index += 1;
            }
            let Some(first) = lines.lines.first() else {
                continue;
            };
            let at = first
                .new
                .map(|line| LineRef::new(Side::New, line))
                .or_else(|| first.old.map(|line| LineRef::new(Side::Old, line)));
            let (Some(at), Some(patch)) = (at, patch) else {
                continue;
            };
            out.push(HunkAction { file, hunk, at, patch });
        }
    }
    out
}

struct RawHunk {
    header: String,
    body: Vec<String>,
    old_left: u32,
    new_left: u32,
}

impl RawHunk {
    fn patch(&self, path: &str) -> String {
        format!("--- a/{path}\n+++ b/{path}\n{}\n{}\n", self.header, self.body.join("\n"))
    }
}

/// The patch of every hunk in `diff`, with React's structural rule: the `@@` counts are the
/// body budget, so a removed `-- comment` line (written `--- comment`) is body, not a header.
fn raw_patches(diff: &str, path: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current: Option<RawHunk> = None;
    let mut pending_path = path.to_owned();
    for line in diff.split('\n') {
        if current.as_ref().is_some_and(|h| h.old_left > 0 || h.new_left > 0 || line.starts_with('\\')) {
            let h = current.as_mut().expect("a hunk while its body is open");
            if line.starts_with(' ') {
                h.body.push(line.to_owned());
                h.old_left = h.old_left.saturating_sub(1);
                h.new_left = h.new_left.saturating_sub(1);
                continue;
            }
            if line.starts_with('-') {
                h.body.push(line.to_owned());
                h.old_left = h.old_left.saturating_sub(1);
                continue;
            }
            if line.starts_with('+') {
                h.body.push(line.to_owned());
                h.new_left = h.new_left.saturating_sub(1);
                continue;
            }
            if line.starts_with('\\') {
                h.body.push(line.to_owned());
                continue;
            }
            if let Some(h) = current.take() {
                out.push(h.patch(path));
            }
            continue;
        }
        if line.starts_with("@@") {
            if let Some(h) = current.take() {
                out.push(h.patch(path));
            }
            current = (pending_path == path).then(|| budget(line)).flatten().map(|(old_left, new_left)| RawHunk {
                header: line.to_owned(),
                body: Vec::new(),
                old_left,
                new_left,
            });
            continue;
        }
        if line.starts_with("diff ") {
            if let Some(h) = current.take() {
                out.push(h.patch(path));
            }
            pending_path = path.to_owned();
            continue;
        }
        if let Some(rest) = line.strip_prefix("+++ ") {
            if let Some(h) = current.take() {
                out.push(h.patch(path));
            }
            pending_path = header_path(rest);
            continue;
        }
        if line.starts_with("--- ") && let Some(h) = current.take() {
            out.push(h.patch(path));
        }
    }
    if let Some(h) = current.take() {
        out.push(h.patch(path));
    }
    out
}

/// The path a `---`/`+++` header names. Git terminates a bare path containing spaces with
/// a tab, and C-quotes non-ASCII bytes inside double quotes.
fn header_path(rest: &str) -> String {
    let rest = rest.strip_suffix('\r').unwrap_or(rest);
    let rest = rest.strip_suffix('\t').unwrap_or(rest);
    strip_prefix(&unquote(rest))
}

/// A path as git writes it: bare, or in double quotes with C escapes (octal bytes for
/// non-ASCII).
fn unquote(p: &str) -> String {
    let Some(inner) = p.strip_prefix('"').and_then(|s| s.strip_suffix('"')) else { return p.to_owned() };
    let mut bytes = Vec::new();
    let mut it = inner.bytes().peekable();
    while let Some(c) = it.next() {
        if c != b'\\' {
            bytes.push(c);
            continue;
        }
        match it.next() {
            Some(b'a') => bytes.push(0x07),
            Some(b'b') => bytes.push(0x08),
            Some(b'v') => bytes.push(0x0b),
            Some(b'f') => bytes.push(0x0c),
            Some(b'n') => bytes.push(b'\n'),
            Some(b't') => bytes.push(b'\t'),
            Some(b'r') => bytes.push(b'\r'),
            Some(d @ b'0'..=b'7') => {
                let mut v = u32::from(d - b'0');
                for _ in 0..2 {
                    match it.peek() {
                        Some(&e @ b'0'..=b'7') => {
                            v = v * 8 + u32::from(e - b'0');
                            it.next();
                        }
                        _ => break,
                    }
                }
                bytes.push(v as u8);
            }
            Some(other) => bytes.push(other),
            None => bytes.push(b'\\'),
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn strip_prefix(p: &str) -> String {
    match p.get(..2) {
        Some("a/" | "b/") => p[2..].to_owned(),
        _ => p.to_owned(),
    }
}

/// `@@ -oldStart,oldCount +newStart,newCount @@`; an omitted count means one.
fn budget(header: &str) -> Option<(u32, u32)> {
    let rest = header.strip_prefix("@@ -")?;
    let (ranges, _) = rest.split_once(" @@")?;
    let (old, new) = ranges.split_once(" +")?;
    let range = |r: &str| match r.split_once(',') {
        Some((_, count)) => count.parse().ok(),
        None => r.parse::<u32>().ok().map(|_| 1),
    };
    Some((range(old)?, range(new)?))
}

/// React's hunk button: small, bordered, uppercase. `label` is the exact accessible label
/// React gives it; `shown` is its visible text.
pub fn button(t: &Tokens, label: &str, shown: &str, disabled: bool) -> El {
    let c = &t.colors;
    let shown = shown.to_uppercase();
    let font = TEXT_XS_MEDIUM.tracking(0.4);
    let mut b = row()
        .role("button")
        .label(label.to_owned())
        .help(label.to_owned())
        .h(20.0)
        .px(6.0)
        .center()
        .radius(6.0)
        .border(1.0, c.border)
        .fill(c.background)
        .focusable(!disabled)
        .disabled(disabled)
        .focus_ring(2.0, 0.0, c.focus_ring);
    if disabled {
        return b
            .opacity(0.4)
            .child(text(shown).font(font).color(c.muted_foreground));
    }
    b = b
        .hover(c.foreground.alpha(0.03))
        .press(c.foreground.alpha(0.06))
        .hover_group();
    b.child(
        text(shown)
            .font(font)
            .color(c.muted_foreground)
            .group_color(c.foreground),
    )
}

/// The gutter selection's changed lines in one hunk (`selectedCountByHunk`) and the patch
/// that stages or unstages only them (`buildLinePatch`). `patch` is `None` when git could
/// not apply it safely.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selected {
    pub count: usize,
    pub patch: Option<String>,
}

/// The selected lines of `action`'s hunk, or `None` when none of its added or removed lines
/// is selected. Only the inline layout selects lines, as React's `SplitDiff` has no line
/// selection: a split view's row selection would stage lines it never highlighted.
pub fn selected(view: &DiffState, action: &HunkAction, path: &str, staged: bool) -> Option<Selected> {
    let selection = view.selection().filter(|s| s.file == action.file && view.mode() == DiffMode::Unified)?;
    let hunks = &view.files().get(action.file)?.hunks;
    let lines: Vec<&Line> = hunks.iter().flat_map(|h| &h.lines).collect();
    let locate = |at: LineRef| lines.iter().position(|line| line.number(at.side) == Some(at.line));
    let (a, b) = (locate(selection.start)?, locate(selection.end)?);
    let offset: usize = hunks.iter().take(action.hunk).map(|h| h.lines.len()).sum();
    let h = hunks.get(action.hunk)?;
    let picked: Vec<bool> = (0..h.lines.len()).map(|i| (a.min(b)..=a.max(b)).contains(&(offset + i))).collect();
    let count = h.lines.iter().zip(&picked).filter(|(line, picked)| **picked && line.kind != LineKind::Context).count();
    (count > 0).then(|| Selected { count, patch: line_patch(h, &action.patch, &picked, path, staged) })
}

/// One hunk's patch keeping only the `picked` changes, written from the raw hunk so carriage
/// returns survive. A removal left out becomes context when staging (the index still has it)
/// and drops when unstaging; an addition left out drops when staging and becomes context
/// when unstaging. `None` when a line ending without a line break would be followed by
/// another line on the same side, which no patch can say.
///
/// The shown lines are not in the raw order: `rune-kit` moves added lines among the removed
/// ones of a change so that similar lines pair up. Each kind keeps its own order, so a shown
/// line is the next raw line with its marker, and the patch follows the shown order.
fn line_patch(h: &Hunk, raw: &str, picked: &[bool], path: &str, staged: bool) -> Option<String> {
    let mut body_lines: Vec<(&str, bool)> = Vec::new();
    for line in raw.split('\n').skip(3).filter(|line| !line.is_empty()) {
        match (line.starts_with('\\'), body_lines.last_mut()) {
            (true, Some(last)) => last.1 = true,
            _ => body_lines.push((line, false)),
        }
    }
    let of_kind = |kind: char| body_lines.iter().filter(move |(line, _)| line.starts_with(kind));
    let (mut context, mut removed, mut added) = (of_kind(' '), of_kind('-'), of_kind('+'));
    let raw_line = |line: &Line| match line.kind {
        LineKind::Context => context.next(),
        LineKind::Removed => removed.next(),
        LineKind::Added => added.next(),
    };
    let shown: Option<Vec<&(&str, bool)>> = h.lines.iter().map(raw_line).collect();
    let Some(shown) = shown.filter(|shown| shown.len() == body_lines.len() && shown.len() == picked.len()) else {
        log::warn!("[git] a hunk's lines do not match its patch; no partial patch");
        return None;
    };
    let (mut old, mut new) = (0, 0);
    let (mut old_ended, mut new_ended) = (false, false);
    let mut body = String::new();
    for (&&(line, no_newline), &picked) in shown.iter().zip(picked) {
        let (marker, text) = line.split_at(1);
        let prefix = match (marker, picked, staged) {
            (" ", _, _) => ' ',
            ("-", true, _) => '-',
            ("-", false, true) | ("+", false, false) => continue,
            ("-", false, false) | ("+", false, true) => ' ',
            ("+", true, _) => '+',
            _ => return None,
        };
        let (on_old, on_new) = (prefix != '+', prefix != '-');
        if (on_old && old_ended) || (on_new && new_ended) {
            return None;
        }
        old += u32::from(on_old);
        new += u32::from(on_new);
        old_ended |= on_old && no_newline;
        new_ended |= on_new && no_newline;
        body.push(prefix);
        body.push_str(text);
        body.push('\n');
        if no_newline {
            body.push_str("\\ No newline at end of file\n");
        }
    }
    Some(format!("--- a/{path}\n+++ b/{path}\n@@ -{},{old} +{},{new} @@\n{body}", h.old_start, h.new_start))
}

#[cfg(test)]
mod tests;
#[cfg(all(test, unix))]
mod apply_props_tests;
#[cfg(test)]
mod apply_tests;
