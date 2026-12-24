//! The patch behind staging or unstaging one hunk. A client sends the text, and `git apply`
//! changes whichever files a text names, so this is the security boundary: the headers git
//! reads are written here, from the path the client asked for, and only hunk lines are passed on.

use super::commands::is_safe_relative_path;

/// The hunks of `patch` under headers that name `path` and nothing else.
///
/// The client's own headers are checked, not used. Git ends an unquoted name at a tab and cuts
/// a trailing timestamp off it, so checking the name here and letting git read it again could
/// give two answers. A quoted name has one reading.
pub(super) fn patch_for_file(path: &str, patch: &str) -> Result<String, String> {
    validate_hunk_patch_paths(path, patch)?;
    let hunks: String = patch
        .split_inclusive('\n')
        .skip_while(|line| !line.starts_with("@@"))
        .collect();
    let name = quoted(path);
    Ok(format!("--- \"a/{name}\"\n+++ \"b/{name}\"\n{hunks}"))
}

/// `path` as it goes between git's double quotes.
fn quoted(path: &str) -> String {
    path.chars()
        .map(|c| match c {
            '"' | '\\' => format!("\\{c}"),
            c if c.is_ascii_control() => format!("\\{:03o}", u32::from(c)),
            c => c.to_string(),
        })
        .collect()
}

/// Validate that a unified-diff fragment is hunks of the expected safe relative path, with
/// both its `--- ` and `+++ ` headers.
///
/// Every other line must be a hunk line as git sees it. `git apply` also acts on `diff --git`
/// sections, which change modes, rename, create and delete files without any `--- ` line, and
/// it looks for the next file after any line that can't be part of a hunk.
///
/// A hunk *body* line can look like a header (deleting `-- comment` gives `--- comment`), so
/// the body is walked by the counts its `@@` line declares. A `--- ` or `+++ ` line after that
/// is a header again, and is refused if it names another path.
pub(super) fn validate_hunk_patch_paths(expected_path: &str, patch: &str) -> Result<(), String> {
    // Git reads a name up to a NUL, so one in the path would name another file.
    if expected_path.contains('\0') || !is_safe_relative_path(expected_path) {
        return Err(format!(
            "Refusing hunk patch for unsafe path: {expected_path}"
        ));
    }
    let mut found_from = false;
    let mut found_to = false;
    // How many body lines the last `@@` line still allows on each side.
    let mut old_left: usize = 0;
    let mut new_left: usize = 0;

    // Not `lines()`: it would hide the `\r` of a line that holds nothing else.
    for line in patch.split('\n') {
        if line.starts_with("@@") {
            (old_left, new_left) = parse_hunk_budget(line)
                .ok_or_else(|| format!("Hunk patch has an unreadable hunk header: {line:?}"))?;
            continue;
        }
        let header = if old_left > 0 || new_left > 0 {
            None
        } else if let Some(name) = line.strip_prefix("--- ") {
            found_from = true;
            Some(name)
        } else if let Some(name) = line.strip_prefix("+++ ") {
            found_to = true;
            Some(name)
        } else {
            None
        };
        if let Some(name) = header {
            // `<prefix>/<path>[<tab><timestamp>]`. Git writes the tab alone after a name with a
            // space in it. The path itself may hold a tab.
            let name = strip_first_path_component(name.strip_suffix('\r').unwrap_or(name));
            let after = name.strip_prefix(expected_path);
            if !after.is_some_and(|after| after.is_empty() || after.starts_with('\t')) {
                return Err(format!(
                    "Hunk patch path '{name}' does not match expected '{expected_path}'"
                ));
            }
            continue;
        }
        match line.chars().next() {
            // An empty line is an empty context line.
            Some(' ') | None => {
                old_left = old_left.saturating_sub(1);
                new_left = new_left.saturating_sub(1);
            }
            Some('-') => old_left = old_left.saturating_sub(1),
            Some('+') => new_left = new_left.saturating_sub(1),
            Some('\\') => {}
            _ => return Err(format!("Hunk patch has a line outside its hunks: {line:?}")),
        }
    }
    if !(found_from && found_to) {
        return Err("Hunk patch is missing its --- or +++ header".to_string());
    }
    Ok(())
}

/// Parse `@@ -oldStart[,oldCount] +newStart[,newCount] @@` into the number
/// of old/new body lines the hunk declares. Omitted counts default to 1
/// (unified-diff spec).
fn parse_hunk_budget(header: &str) -> Option<(usize, usize)> {
    let after = header.strip_prefix("@@ ")?;
    let core = after.split("@@").next()?.trim();
    let mut parts = core.split_whitespace();
    let old = parts.next()?.strip_prefix('-')?;
    let new = parts.next()?.strip_prefix('+')?;
    let count_of = |range: &str| -> Option<usize> {
        let count = range.split_once(',').map_or("1", |(_, count)| count);
        count.parse::<usize>().ok()
    };
    Some((count_of(old)?, count_of(new)?))
}

/// Strip the first path component, mirroring `git apply -p1`.
/// `a/foo.txt` -> `foo.txt`; `foo.txt` (no separator) is returned as-is.
fn strip_first_path_component(s: &str) -> &str {
    match s.find('/') {
        Some(idx) => &s[idx + 1..],
        None => s,
    }
}
