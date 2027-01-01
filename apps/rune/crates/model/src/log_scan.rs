//! Test support, shared with the host's tests: finds log lines in Rust source that name a whole chat or session id.

use std::path::Path;

pub struct Scan {
    /// How many log calls were read.
    pub lines: usize,
    /// `file: call` of each that names a whole id.
    pub whole: Vec<String>,
}

/// Every log call under `root`, tests aside. `names` are variables that hold an id there, besides those that say so.
pub fn whole_ids(root: &Path, names: &[&str]) -> Scan {
    let mut scan = Scan { lines: 0, whole: Vec::new() };
    let mut dirs = vec![root.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).expect("a source folder").flatten() {
            let (path, name) = (entry.path(), entry.file_name().to_string_lossy().into_owned());
            if path.is_dir() {
                if !["target", "tests", "node_modules", "gallery"].contains(&name.as_str()) {
                    dirs.push(path);
                }
            } else if name.ends_with(".rs") && !name.ends_with("tests.rs") {
                let source = std::fs::read_to_string(&path).expect("a source file");
                scan.lines += calls(&source).len();
                scan.whole.extend(whole_ids_in(&source, names).into_iter().map(|call| format!("{}: {call}", path.display())));
            }
        }
    }
    scan
}

/// The log calls in `source` that name a whole id.
pub fn whole_ids_in(source: &str, names: &[&str]) -> Vec<String> {
    let is_id = |name: &str| {
        (names.contains(&name) || name.ends_with("session_id") || name.ends_with("chat_id") || name == "sid") && !cut_before(source, name)
    };
    let whole = |args: &[String]| {
        args.iter().enumerate().any(|(at, arg)| {
            // Also a raw string: `r"…"`, `r#"…"#`.
            if arg.trim_start_matches(['r', '#']).starts_with('"') {
                // `{name}` in the text, unless an argument of that name cuts it.
                return captures(arg).iter().any(|name| {
                    let cut = |other: &String| other.split_once('=').is_some_and(|(n, v)| n.trim() == *name && v.contains("redact"));
                    is_id(name) && !args[at + 1..].iter().any(cut)
                });
            }
            let value = arg.split_once('=').map_or(arg.as_str(), |(_, value)| value);
            let mut value = value.trim().trim_start_matches(['%', '?', '&', '*']);
            for end in [".clone()", ".as_str()", ".to_string()", ".0"] {
                value = value.trim_end_matches(end);
            }
            // The key of a composer has its chat's id in it.
            if value.ends_with("host.key()") || value.ends_with("target.key()") {
                return true;
            }
            !value.contains('(') && is_id(value.rsplit('.').next().unwrap_or(value))
        })
    };
    calls(source).into_iter().filter(|args| whole(args)).map(|args| args.join(", ")).collect()
}

/// Whether `source` has a `let name = …redact…;`: there the variable holds a cut id.
fn cut_before(source: &str, name: &str) -> bool {
    let binding = format!("let {name} = ");
    source.match_indices(&binding).any(|(at, _)| source[at..].split(';').next().is_some_and(|value| value.contains("redact")))
}

/// The arguments of each call of a log macro.
fn calls(source: &str) -> Vec<Vec<String>> {
    let mut found = Vec::new();
    for level in ["trace!(", "debug!(", "info!(", "warn!(", "error!("] {
        for (at, _) in source.match_indices(level) {
            let before = source[..at].chars().next_back();
            if !before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                found.push(arguments(&source[at + level.len()..]));
            }
        }
    }
    found
}

/// The arguments up to the closing parenthesis of a call, split at its own commas.
fn arguments(rest: &str) -> Vec<String> {
    let (mut args, mut arg, mut depth, mut quoted, mut escaped) = (Vec::new(), String::new(), 0, false, false);
    // What closes the raw string that is open: `"`, or `"#` after `r#"`.
    let mut raw: Option<String> = None;
    for c in rest.chars() {
        if let Some(end) = &raw {
            arg.push(c);
            if arg.ends_with(end.as_str()) {
                raw = None;
            }
            continue;
        }
        if quoted {
            quoted = escaped || c != '"';
            escaped = c == '\\' && !escaped;
        } else {
            match c {
                '"' => match arg.trim_start().strip_prefix('r') {
                    Some(hashes) if hashes.chars().all(|c| c == '#') => raw = Some(format!("\"{hashes}")),
                    _ => quoted = true,
                },
                '(' | '[' | '{' => depth += 1,
                ')' if depth == 0 => break,
                ')' | ']' | '}' => depth -= 1,
                ',' if depth == 0 => {
                    args.push(arg.trim().to_owned());
                    arg.clear();
                    continue;
                }
                _ => {}
            }
        }
        arg.push(c);
    }
    args.push(arg.trim().to_owned());
    args.retain(|arg| !arg.is_empty());
    args
}

/// The names in the braces of a format string.
fn captures(text: &str) -> Vec<&str> {
    text.split('{').skip(1).filter_map(|part| part.split(['}', ':']).next()).collect()
}
