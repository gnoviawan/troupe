//! The host's log redaction, for text the shell attaches to a bug report itself. The host
//! already masks the diagnostics it collects (`src-tauri/src/diagnostics.rs`, which applies
//! `redact_line` from `src-tauri/src/acp/manager/stderr_ring.rs` and then `scrub_home`); the
//! crash file and the Rune application log are read by the desktop and never pass through
//! that collector, so they take the same two masks here before they enter the report: a
//! bearer value, cookie, URL credential, API key, `password=`/`token=` pair or the user's
//! home directory must never reach a public issue. The rules and the `[redacted]` marker are
//! the host's, ported exactly, so both surfaces report the same text.

use std::sync::LazyLock;

use regex_lite::{Captures, Regex};

/// What a masked secret becomes, the host's marker.
const MASK: &str = "[redacted]";

/// `Bearer <token>` / `Basic <token>` authorization values.
///
/// Here and below a secret counts wherever it can start: after a letter of a script written without spaces,
/// a digit, `_` or an escaped line break, not only after a space (#3209). After an ASCII letter a short prefix
/// can be the end of a word (`task-`), so there only what looks random counts ([`starts_a_secret`]).
static BEARER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(bearer|basic)\s+([A-Za-z0-9._~+/=-]{8,})").expect("valid bearer pattern")
});

/// `name=value`, `name: value` and `"name": "value"` pairs whose name says the value is a
/// secret. Groups: the prefix to keep, the name, the value.
static NAMED_SECRET: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)(["']?([A-Za-z0-9_.-]*(?:api[_-]?key|token|secret|passw(?:or)?d|authorization|credential)[A-Za-z0-9_.-]*)["']?\s*[:=]\s*)("(?:[^"\\]|\\.)*"|'[^']*'|\S+)"#,
    )
    .expect("valid named secret pattern")
});

/// `--password value` and `--api-key value` command flags. Groups: the prefix
/// to keep, the flag's name, the value.
static FLAG_SECRET: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)((?:^|[^a-z0-9_-]|\\[nrt])--?([a-z0-9_-]*(?:api[_-]?key|token|secret|passw(?:or)?d|credential)[a-z0-9_-]*)\s+)((?:"(?:[^"\\]|\\.)*"|'[^']*'|\\.|[^\s-])(?:"(?:[^"\\]|\\.)*"|'[^']*'|\\.|\S)*)"#,
    )
    .expect("valid secret flag pattern")
});

/// A `-u value` or `--user value` command flag. Groups: the prefix to keep, the
/// value as one shell word, its quoted parts included.
static USER_FLAG: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"((?:^|[^A-Za-z0-9_-]|\\[nrt])(?:-u|--user)[\s=]+)((?:"(?:[^"\\]|\\.)*"|'[^']*'|\\.|\S)+)"#,
    )
    .expect("valid user flag pattern")
});

/// The password in a URL's `user:password@` credentials.
static URL_PASSWORD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)([a-z][a-z0-9+.-]*://[^\s:/@]+:)[^\s/@]+@").expect("valid URL credentials pattern")
});

/// `Cookie:` / `Set-Cookie:` header values, masked to the end of the line because one header
/// carries several `name=value` pairs.
static COOKIE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)((?:set-)?cookie["']?\s*[:=]\s*)[^\r\n]+"#).expect("valid cookie pattern")
});

/// Well-known credential shapes that appear without a name in front of them.
static TOKEN_SHAPE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(sk-[A-Za-z0-9_-]{16,}|[rs]k_(?:live|test)_[A-Za-z0-9]{16,})|gh[pousr]_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,}|xox[abprs]-[A-Za-z0-9-]{10,}|AIza[A-Za-z0-9_-]{30,}|AKIA[A-Z0-9]{16}|ya29\.[A-Za-z0-9_-]{20,}|eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}",
    )
    .expect("valid token shape pattern")
});

/// Mask everything in `line` that looks like a key, token, cookie or bearer value, as the
/// host's `redact_line` does.
#[must_use]
pub fn redact_line(line: &str) -> String {
    let masked = BEARER.replace_all(line, |caps: &Captures| {
        if starts_a_secret(line, caps, &caps[2]) {
            format!("{} {MASK}", &caps[1])
        } else {
            caps[0].to_string()
        }
    });
    let masked = COOKIE.replace_all(&masked, format!("${{1}}{MASK}"));
    let masked = URL_PASSWORD.replace_all(&masked, format!("${{1}}{MASK}@"));
    let mask_named = |caps: &Captures| {
        if is_token_count(&caps[2], &caps[3]) {
            caps[0].to_string()
        } else {
            format!("{}{MASK}", &caps[1])
        }
    };
    let masked = NAMED_SECRET.replace_all(&masked, mask_named);
    let masked = FLAG_SECRET.replace_all(&masked, mask_named);
    let masked = USER_FLAG.replace_all(&masked, |caps: &Captures| {
        format!("{}{}", &caps[1], mask_user_password(&caps[2]))
    });
    let shapes = |caps: &Captures| match caps.get(1) {
        Some(short) if !starts_a_secret(&masked, caps, short.as_str()) => caps[0].to_string(),
        _ => MASK.to_string(),
    };
    TOKEN_SHAPE.replace_all(&masked, shapes).into_owned()
}

/// Whether the match `caps` in `text` is a secret and not the end of a longer word: no ASCII letter stands
/// before it (the `n` of an escaped line break is none), or `value` has upper case, lower case and digits, as a
/// random key has and `task-force-for-the-release` has not.
fn starts_a_secret(text: &str, caps: &Captures, value: &str) -> bool {
    let before = &text[..caps.get(0).map_or(0, |found| found.start())];
    let in_a_word = before.ends_with(|c: char| c.is_ascii_alphabetic())
        && !["\\n", "\\r", "\\t"].iter().any(|escaped| before.ends_with(escaped));
    let has = |kind: fn(&u8) -> bool| value.bytes().any(|byte| kind(&byte));
    !in_a_word
        || (has(u8::is_ascii_uppercase) && has(u8::is_ascii_lowercase) && has(u8::is_ascii_digit))
}

/// `word`, the value of a `-u` flag, with the password of `user:password`
/// masked. The `1000:1000` of a container command is masked too, because a
/// password can be all digits.
fn mask_user_password(word: &str) -> String {
    let quotes = ['"', '\''];
    let Some((user, password)) = word.split_once(':') else {
        return word.to_string();
    };
    if password.trim_matches(quotes).is_empty() {
        return word.to_string();
    }
    let close = match user.chars().next() {
        Some(quote) if quotes.contains(&quote) => word.ends_with(quote).then_some(quote),
        _ => None,
    };
    format!("{user}:{MASK}{}", close.map(String::from).unwrap_or_default())
}

/// `max_tokens=4096` names a count of tokens, not a token.
fn is_token_count(name: &str, value: &str) -> bool {
    name.to_ascii_lowercase().contains("tokens")
        && value
            .trim_matches(|ch: char| !ch.is_ascii_alphanumeric())
            .bytes()
            .all(|byte| byte.is_ascii_digit())
}

/// A whole text, line by line, as the host's `redact_log_tail` does: the crash file and the
/// application log tail take the same masks the collected diagnostics do.
#[must_use]
pub fn redact_text(text: &str) -> String {
    redact_text_with_home(text, home_string().as_deref())
}

/// [`redact_text`] with a given home directory, for the tests and for a caller that already
/// resolved it.
#[must_use]
pub fn redact_text_with_home(text: &str, home: Option<&str>) -> String {
    text.lines()
        .map(|line| scrub_home(&redact_line(line), home))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The user's home dir for the scrub; `None` when it cannot be resolved to a non-empty UTF-8
/// path. The same resolution and bound as the host's: a path shorter than three chars is not a
/// home dir, and the web client resolves none because it attaches no crash file.
fn home_string() -> Option<String> {
    let home = std::env::home_dir()?;
    let home = home.to_str()?.trim_end_matches(['/', '\\']);
    if home.len() < 3 {
        None
    } else {
        Some(home.to_string())
    }
}

/// Replace the user's home absolute path (both separator spellings) and the `$HOME` /
/// `${HOME}` / `%USERPROFILE%` references with `~`. A replacement only applies on a path
/// boundary so `/home/alice` does not mangle `/home/alice2`.
#[must_use]
pub fn scrub_home(line: &str, home: Option<&str>) -> String {
    let mut out = line.to_string();
    if let Some(home) = home.filter(|h| !h.is_empty()) {
        out = replace_path_with_tilde(&out, home);
        let forward = home.replace('\\', "/");
        if forward != home {
            out = replace_path_with_tilde(&out, &forward);
        }
        // Case-insensitive filesystems (Windows, standard macOS volumes) resolve
        // `C:\Users\X` and `c:\users\x` alike, so the byte-exact pass misses
        // differently-cased spellings and the profile path — username included — would leak
        // into the filed report. The env-var aliases stay case-sensitive: shells are.
        #[cfg(any(target_os = "macos", windows))]
        {
            out = replace_path_with_tilde_ci(&out, home);
            if forward != home {
                out = replace_path_with_tilde_ci(&out, &forward);
            }
        }
    }
    for alias in ["${HOME}", "$HOME", "%USERPROFILE%"] {
        out = replace_path_with_tilde(&out, alias);
    }
    out
}

/// True for chars that continue a path component: a match bounded by one on EITHER side is
/// part of a longer path or name (`/var/home/tester`, `/home/tester2`) and must not collapse
/// to `~`.
fn path_component_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_')
}

/// Replace `needle` with `~` where `needle` is bounded on BOTH sides by a non-path-component
/// char (string edge, separator, quote, space…), so a match that continues a longer component
/// either way is left alone.
fn replace_path_with_tilde(text: &str, needle: &str) -> String {
    if needle.is_empty() {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for (idx, matched) in text.match_indices(needle) {
        let before_ok = text[..idx].chars().next_back().is_none_or(|c| !path_component_char(c));
        let after_ok = text[idx + matched.len()..].chars().next().is_none_or(|c| !path_component_char(c));
        if before_ok && after_ok {
            out.push_str(&text[last..idx]);
            out.push('~');
            last = idx + matched.len();
        }
    }
    out.push_str(&text[last..]);
    out
}

/// Case-insensitive sibling of [`replace_path_with_tilde`], for case-insensitive filesystems:
/// the match is located by char-wise lowercase comparison and the matched slice — whatever
/// casing `text` carries — becomes `~`, under the same two-sided boundary rule. Home paths
/// only; the `$HOME` / `${HOME}` / `%USERPROFILE%` aliases stay case-sensitive because shells
/// are.
#[cfg(any(target_os = "macos", windows))]
fn replace_path_with_tilde_ci(text: &str, needle: &str) -> String {
    if needle.is_empty() {
        return text.to_string();
    }
    let needle: Vec<char> = needle.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    let mut from = 0;
    while let Some((idx, len)) = find_ci(text, &needle, from) {
        let before_ok = text[..idx].chars().next_back().is_none_or(|c| !path_component_char(c));
        let after_ok = text[idx + len..].chars().next().is_none_or(|c| !path_component_char(c));
        if before_ok && after_ok {
            out.push_str(&text[last..idx]);
            out.push('~');
            last = idx + len;
        }
        // Resume past this match either way so progress is guaranteed.
        from = idx + len;
    }
    out.push_str(&text[last..]);
    out
}

/// First char-wise-lowercase match of `needle` in `text` at or after byte index `from` (a
/// char boundary), as `(match_start, match_byte_len)`. The matched byte length can differ
/// from the needle's when a char's lowercase changes width, so it is measured, not assumed.
#[cfg(any(target_os = "macos", windows))]
fn find_ci(text: &str, needle: &[char], from: usize) -> Option<(usize, usize)> {
    text[from..]
        .char_indices()
        .map(|(off, _)| from + off)
        .find_map(|idx| ci_match_len(text, idx, needle).map(|len| (idx, len)))
}

/// Byte length of a `needle` match starting exactly at `idx`, or `None` when `text[idx..]`
/// does not start with `needle` under char-wise lowercase comparison.
#[cfg(any(target_os = "macos", windows))]
fn ci_match_len(text: &str, idx: usize, needle: &[char]) -> Option<usize> {
    let mut rest = text[idx..].chars();
    for &n in needle {
        if !rest.next()?.to_lowercase().eq(n.to_lowercase()) {
            return None;
        }
    }
    Some(text[idx..].len() - rest.as_str().len())
}

#[cfg(test)]
#[path = "redact_tests.rs"]
mod tests;
