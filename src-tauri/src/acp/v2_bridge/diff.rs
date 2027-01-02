//! A v2 `diff` item as v1 content. v1 wants the old and the new text, v2 sends
//! a git patch, so each hunk becomes one v1 diff of the lines it shows.

use serde_json::{json, Value};

const NO_FILE: &str = "/dev/null";

/// The v1 content items of one v2 diff item. A change without a text patch
/// (a rename, a binary file) becomes a line of text.
pub(super) fn to_v1(item: &Value) -> Vec<Value> {
    let hunks = match &item["patch"] {
        patch if patch["format"] == "git_patch" => {
            hunks(patch["text"].as_str().unwrap_or_default())
        }
        _ => Vec::new(),
    };
    let meta = item.get("_meta").filter(|meta| meta.is_object());
    let mut out: Vec<Value> = hunks
        .iter()
        .map(|hunk| {
            let mut diff = json!({
                "type": "diff",
                "path": hunk.path,
                "oldText": hunk.old,
                "newText": hunk.new,
            });
            if let Some(meta) = meta {
                diff["_meta"] = meta.clone();
            }
            diff
        })
        .collect();
    for change in item["changes"].as_array().into_iter().flatten() {
        let Some(path) = change["path"].as_str() else {
            continue;
        };
        if hunks.iter().any(|hunk| hunk.path == path) {
            continue;
        }
        let from = change["oldPath"].as_str().unwrap_or("another path");
        let text = match change["operation"].as_str() {
            Some("add") => format!("Added {path}"),
            Some("delete") => format!("Deleted {path}"),
            Some("move") => format!("Moved {from} to {path}"),
            Some("copy") => format!("Copied {from} to {path}"),
            _ => format!("Changed {path}"),
        };
        out.push(json!({ "type": "content", "content": { "type": "text", "text": text } }));
    }
    out
}

#[derive(Debug, PartialEq)]
pub(super) struct Hunk {
    pub(super) path: String,
    /// `None` for a file that did not exist.
    pub(super) old: Option<String>,
    pub(super) new: String,
}

pub(super) fn hunks(patch: &str) -> Vec<Hunk> {
    let mut hunks = Vec::new();
    let (mut before, mut after) = (String::new(), String::new());
    let mut lines = patch.split_inclusive('\n').peekable();
    while let Some(line) = lines.next() {
        if let Some(path) = line.strip_prefix("--- ") {
            before = path_of(path);
        } else if let Some(path) = line.strip_prefix("+++ ") {
            after = path_of(path);
        } else if let Some((mut old_left, mut new_left)) = counts(line) {
            let (mut old, mut new) = (String::new(), String::new());
            // Counted, because a removed line can look like a file header.
            while old_left > 0 || new_left > 0 {
                let Some(line) = lines.next() else { break };
                let (mark, text) = line.split_at(line.chars().next().map_or(0, char::len_utf8));
                match mark {
                    "-" => {
                        old.push_str(text);
                        old_left = old_left.saturating_sub(1);
                    }
                    "+" => {
                        new.push_str(text);
                        new_left = new_left.saturating_sub(1);
                    }
                    "\\" => {}
                    _ => {
                        // Some tools leave the mark off an empty line.
                        let text = if mark == " " { text } else { line };
                        old.push_str(text);
                        new.push_str(text);
                        old_left = old_left.saturating_sub(1);
                        new_left = new_left.saturating_sub(1);
                    }
                }
                if lines.peek().is_some_and(|next| next.starts_with('\\')) {
                    lines.next();
                    // "\ No newline at end of file" speaks of the line above.
                    for side in match mark {
                        "-" => vec![&mut old],
                        "+" => vec![&mut new],
                        _ => vec![&mut old, &mut new],
                    } {
                        if side.ends_with('\n') {
                            side.pop();
                        }
                    }
                }
            }
            let path = if after == NO_FILE { &before } else { &after };
            hunks.push(Hunk {
                path: path.clone(),
                old: (before != NO_FILE).then_some(old),
                new,
            });
        }
    }
    hunks
}

/// The line counts of `@@ -a,b +c,d @@`; a count left out is one.
fn counts(line: &str) -> Option<(usize, usize)> {
    let (ranges, _) = line.strip_prefix("@@ -")?.split_once(" @@")?;
    let (old, new) = ranges.split_once(" +")?;
    let count = |range: &str| match range.split_once(',') {
        Some((_, count)) => count.parse().ok(),
        None => Some(1),
    };
    Some((count(old)?, count(new)?))
}

/// The path of a `---` or `+++` line, without git's quotes.
fn path_of(line: &str) -> String {
    let line = line.trim_end_matches(['\n', '\r']);
    // Git ends a path with a space in it with a tab.
    let line = line.strip_suffix('\t').unwrap_or(line);
    let Some(quoted) = line
        .strip_prefix('"')
        .and_then(|line| line.strip_suffix('"'))
    else {
        return line.to_owned();
    };
    let mut bytes = Vec::with_capacity(quoted.len());
    let mut rest = quoted.bytes();
    while let Some(byte) = rest.next() {
        if byte != b'\\' {
            bytes.push(byte);
            continue;
        }
        match rest.next() {
            Some(b'n') => bytes.push(b'\n'),
            Some(b't') => bytes.push(b'\t'),
            Some(b'r') => bytes.push(b'\r'),
            Some(b'a') => bytes.push(7),
            Some(b'b') => bytes.push(8),
            Some(b'v') => bytes.push(11),
            Some(b'f') => bytes.push(12),
            Some(digit @ b'0'..=b'3') => {
                let octal = rest
                    .by_ref()
                    .take(2)
                    .fold(u32::from(digit - b'0'), |sum, next| {
                        sum * 8 + u32::from(next.wrapping_sub(b'0') & 7)
                    });
                bytes.push(octal as u8);
            }
            Some(other) => bytes.push(other),
            None => {}
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}
