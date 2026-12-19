//! One-shot host-side self-heal for damaged `npx` cache entries (issue #1413).
//!
//! When an ACP agent launched through `npx` fails to start because its cached
//! `<cache_root>/_npx/<hash>` entry lost `package.json` or has a partial
//! `node_modules` tree, removing that single corrupt entry lets a single retry
//! repopulate it cleanly.
//!
//! Because error stderr comes from a child process, every candidate path is
//! strictly validated before `remove_dir_all`:
//! 1. Only runs for `npx` / `npx.cmd` / `npx.exe` commands.
//! 2. Rejects any `..` component, non-hex or wrong-length entry name (`8..=64`),
//!    or parent directory not named `_npx`.
//! 3. Refuses symlinks on both the `_npx` parent and the `<hash>` entry itself.
//! 4. Requires the canonicalized `_npx` parent to match a canonicalized allowed
//!    npm cache root (`npm_config_cache`, `$HOME/.npm`, or Windows
//!    `%LOCALAPPDATA%\npm-cache` / `%APPDATA%\npm-cache`).
//! 5. For missing-`package.json` ENOENT errors, verifies `<entry>/package.json`
//!    is actually absent on disk before deleting.

use std::collections::{HashMap, HashSet};
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use super::npx_missing_bin;
use super::stderr_ring::command_basename;
use crate::acp::config::AgentConfig;

const MIN_HASH_LEN: usize = 8;
const MAX_HASH_LEN: usize = 64;

/// Per-entry serialization state so concurrent repairs of the same `_npx/<hash>`
/// run one at a time and stale failures never delete a freshly repaired entry.
struct EntryRepairState {
    gate: Arc<tokio::sync::Mutex<()>>,
    last_repaired: Mutex<Option<Instant>>,
}

fn entry_repair_state(canonical_entry: &Path) -> Arc<EntryRepairState> {
    static REGISTRY: OnceLock<Mutex<HashMap<PathBuf, Arc<EntryRepairState>>>> = OnceLock::new();
    let mut map = REGISTRY
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    Arc::clone(map.entry(canonical_entry.to_path_buf()).or_insert_with(|| {
        Arc::new(EntryRepairState {
            gate: Arc::new(tokio::sync::Mutex::new(())),
            last_repaired: Mutex::new(None),
        })
    }))
}

/// Acquire the per-entry async mutex covering the full repair + retry sequence.
pub(super) async fn acquire_entry_gate(canonical_entry: &Path) -> tokio::sync::OwnedMutexGuard<()> {
    let state = entry_repair_state(canonical_entry);
    Arc::clone(&state.gate).lock_owned().await
}

fn repaired_since(canonical_entry: &Path, attempt_started: Instant) -> bool {
    let state = entry_repair_state(canonical_entry);
    let guard = state
        .last_repaired
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    guard.is_some_and(|repaired_at| repaired_at >= attempt_started)
}

/// Set the entry's repair marker and return the one it replaces.
fn record_repaired(canonical_entry: &Path, when: Option<Instant>) -> Option<Instant> {
    let state = entry_repair_state(canonical_entry);
    let mut guard = state
        .last_repaired
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    std::mem::replace(&mut *guard, when)
}

// Test hook run right after an entry is removed, to interleave another
// spawn's heal at that point.
#[cfg(test)]
thread_local! {
    pub(super) static AFTER_REMOVE_HOOK: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
}

/// Every check a candidate must pass before removal: the location and
/// on-disk rules, and for a missing bin, that the launch's package owns it.
fn validate_removal(
    candidate: &NpxCandidate,
    allowed_roots: &[PathBuf],
    packages: &[String],
) -> Result<PathBuf, &'static str> {
    let target = validate_candidate(candidate, allowed_roots)?;
    match candidate.missing_bin.as_deref() {
        Some(bin) if !npx_missing_bin::launch_owns_bin(&target, packages, bin) => {
            Err("the missing bin is not one this launch's package declares")
        }
        _ => Ok(target),
    }
}

/// Remove an entry after recording its repair marker, restoring the previous
/// marker if the removal fails.
fn remove_with_marker(canonical_entry: &Path) -> std::io::Result<()> {
    let previous = record_repaired(canonical_entry, Some(Instant::now()));
    std::fs::remove_dir_all(canonical_entry).inspect_err(|_| {
        record_repaired(canonical_entry, previous);
    })
}

/// Why a damaged `_npx/<hash>` cache entry was flagged for removal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum NpxCorruptionReason {
    MissingPackageJson,
    BrokenNodeModules,
    /// The shell npx runs the bin through reported it missing, and the
    /// entry's `node_modules/.bin` shim is gone (see `npx_missing_bin`).
    MissingBin,
}

impl NpxCorruptionReason {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::MissingPackageJson => "missing_package_json",
            Self::BrokenNodeModules => "broken_node_modules",
            Self::MissingBin => "missing_bin",
        }
    }
}

/// Candidate `_npx/<hash>` entry extracted from spawn failure diagnostics.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct NpxCandidate {
    pub(super) entry_dir: PathBuf,
    pub(super) reason: NpxCorruptionReason,
    /// The executable the shell could not find (`MissingBin` only).
    pub(super) missing_bin: Option<String>,
}

/// Result of a successful self-heal removal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct NpxHealOutcome {
    pub(super) removed_dir: PathBuf,
    pub(super) reason: NpxCorruptionReason,
}

/// Action taken under the per-entry repair gate before retrying a failed spawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum NpxHealDisposition {
    Removed(NpxHealOutcome),
    AlreadyRepaired(PathBuf),
}

/// True when `command` refers to `npx` (case-insensitive basename match for
/// `npx`, `npx.cmd`, or `npx.exe`).
pub(super) fn is_npx_command(command: &str) -> bool {
    let base = command_basename(command);
    base.eq_ignore_ascii_case("npx")
        || base.eq_ignore_ascii_case("npx.cmd")
        || base.eq_ignore_ascii_case("npx.exe")
}

/// The canonical `<allowed_root>/_npx/<hash>` gate key to heal under: the
/// first candidate that would be removed now, so a healthy first entry never
/// hides a damaged later one; else the first valid location, which need not
/// exist on disk, so a spawn racing another's repair still takes its gate.
pub(super) fn find_valid_candidate_path(config: &AgentConfig, diagnostic: &str) -> Option<PathBuf> {
    if !is_npx_command(&config.command) || !has_any_signal(diagnostic) {
        return None;
    }
    let allowed_roots = canonical_allowed_npx_roots(config);
    if allowed_roots.is_empty() {
        log::warn!(
            "[acp] npx self-heal skipped: no existing allowed npm _npx cache root was found"
        );
        return None;
    }
    let candidates = all_candidates(config, diagnostic, &allowed_roots);
    let packages = npx_missing_bin::npx_package_specs(&config.args);
    let removable = candidates
        .iter()
        .find_map(|candidate| validate_removal(candidate, &allowed_roots, &packages).ok());
    let found = removable.or_else(|| {
        candidates.iter().find_map(|candidate| {
            validate_candidate_location(&candidate.entry_dir, &allowed_roots).ok()
        })
    });
    if found.is_none() {
        log::info!("[acp] npx self-heal: no cache entry location matches this failure");
    }
    found
}

/// Inspect a failed `npx` spawn diagnostic under the per-entry repair gate,
/// skipping deletion when another spawn already repaired the entry after
/// `attempt_started`. With `gate_key`, only the entry whose gate the caller
/// holds is checked or removed.
pub(super) fn heal_npx_cache_for_attempt(
    config: &AgentConfig,
    diagnostic: &str,
    attempt_started: Instant,
    gate_key: Option<&Path>,
) -> Option<NpxHealDisposition> {
    if !is_npx_command(&config.command) {
        return None;
    }

    if !has_any_signal(diagnostic) {
        return None;
    }

    let allowed_roots = canonical_allowed_npx_roots(config);
    if allowed_roots.is_empty() {
        log::warn!(
            "[acp] npx self-heal skipped: no existing allowed npm _npx cache root was found"
        );
        return None;
    }

    let candidates = all_candidates(config, diagnostic, &allowed_roots);
    if candidates.is_empty() {
        if let Some(bin) = npx_missing_bin::missing_bin_name(diagnostic) {
            log::info!(
                "[acp] npx self-heal: shell reported {bin} missing but no matching _npx entry exists for this launch"
            );
        }
        return None;
    }

    // A repair by another spawn counts wherever it happened: with several
    // cache roots, this spawn may hold a different root's gate than the one
    // whose entry was removed, and must still retry instead of giving up.
    for candidate in &candidates {
        if let Ok(location) = validate_candidate_location(&candidate.entry_dir, &allowed_roots) {
            if repaired_since(&location, attempt_started) {
                log::info!(
                    "[acp] npx self-heal: cache entry {} was already repaired after this spawn started; retrying without deleting",
                    location.display()
                );
                return Some(NpxHealDisposition::AlreadyRepaired(location));
            }
        }
    }

    let packages = npx_missing_bin::npx_package_specs(&config.args);
    for candidate in candidates {
        // Removal stays limited to the entry whose gate the caller holds.
        if let Some(held) = gate_key {
            let location = validate_candidate_location(&candidate.entry_dir, &allowed_roots);
            if location.as_deref() != Ok(held) {
                continue;
            }
        }
        match validate_removal(&candidate, &allowed_roots, &packages) {
            // The marker goes in before the entry leaves the disk: a spawn
            // that probes once the entry is gone (possibly under another
            // root's gate) then always finds this repair and retries.
            Ok(canonical_target) => match remove_with_marker(&canonical_target) {
                Ok(()) => {
                    #[cfg(test)]
                    if let Some(hook) = AFTER_REMOVE_HOOK.with(|cell| cell.borrow_mut().take()) {
                        hook();
                    }
                    log::warn!(
                        "[acp] npx self-heal: removed corrupt cache entry {} (reason={}); retrying agent spawn once",
                        canonical_target.display(),
                        candidate.reason.as_str()
                    );
                    return Some(NpxHealDisposition::Removed(NpxHealOutcome {
                        removed_dir: canonical_target,
                        reason: candidate.reason,
                    }));
                }
                Err(error) => {
                    log::warn!(
                        "[acp] npx self-heal: failed to remove {} (reason={}): {error}",
                        canonical_target.display(),
                        candidate.reason.as_str()
                    );
                }
            },
            Err(skip_reason) => {
                log::warn!(
                    "[acp] npx self-heal refused {} (reason={}): {skip_reason}",
                    candidate.entry_dir.display(),
                    candidate.reason.as_str()
                );
            }
        }
    }

    None
}

/// Inspect a failed `npx` spawn diagnostic, validate any referenced corrupt
/// `_npx/<hash>` cache entry, and delete it so the caller can retry once.
///
/// Returns `Some(NpxHealOutcome)` only when a directory was actually removed.
#[cfg(test)]
pub(super) fn heal_npx_cache(config: &AgentConfig, diagnostic: &str) -> Option<NpxHealOutcome> {
    match heal_npx_cache_for_attempt(config, diagnostic, Instant::now(), None) {
        Some(NpxHealDisposition::Removed(outcome)) => Some(outcome),
        Some(NpxHealDisposition::AlreadyRepaired(_)) | None => None,
    }
}

/// If the one-shot retry also fails without capturing useful stderr of its own,
/// attach the first attempt's stderr tail so the caller still sees the original
/// npm/node diagnostic.
pub(super) fn preserve_first_stderr_tail(
    retry_message: String,
    retry_stderr_tail: &str,
    first_stderr_tail: &str,
) -> String {
    if !retry_stderr_tail.is_empty()
        || first_stderr_tail.is_empty()
        || retry_message.contains("\nagent stderr:\n")
    {
        return retry_message;
    }
    format!("{retry_message}\nagent stderr:\n{first_stderr_tail}")
}

/// Path candidates named in the diagnostic, then the launch's own entry when
/// the shell reported its package executable missing.
fn all_candidates(
    config: &AgentConfig,
    diagnostic: &str,
    allowed_roots: &[PathBuf],
) -> Vec<NpxCandidate> {
    let mut candidates = extract_candidates(diagnostic);
    for candidate in npx_missing_bin::candidates(config, diagnostic, allowed_roots) {
        if !candidates.contains(&candidate) {
            candidates.push(candidate);
        }
    }
    candidates
}

/// Cheap pre-check before touching the disk for allowed roots.
fn has_any_signal(diagnostic: &str) -> bool {
    let lower = diagnostic.to_ascii_lowercase();
    has_enoent_signal(&lower)
        || has_broken_module_signal(&lower)
        || npx_missing_bin::missing_bin_name(diagnostic).is_some()
}

/// Extract deduplicated `_npx/<hash>` candidates from raw or JSON-escaped
/// spawn failure output.
pub(super) fn extract_candidates(text: &str) -> Vec<NpxCandidate> {
    let lower = text.to_ascii_lowercase();
    let allow_enoent = has_enoent_signal(&lower);
    let allow_node_modules = has_broken_module_signal(&lower);
    if !allow_enoent && !allow_node_modules {
        return Vec::new();
    }

    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for line in collect_logical_lines(text) {
        scan_line_for_candidates(&line, allow_enoent, allow_node_modules, &mut seen, &mut out);
    }
    out
}

fn has_enoent_signal(lower: &str) -> bool {
    lower.contains("enoent") || lower.contains("no such file or directory")
}

fn has_broken_module_signal(lower: &str) -> bool {
    [
        "missing optional dependency",
        "cannot find module",
        "cannot find package",
        "err_module_not_found",
        "module_not_found",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

/// Split `text` into raw lines plus unescaped lines decoded from any JSON
/// string literals (such as the SDK's `"data": "...\n..."` wrapper) and any
/// unquoted double-backslash escaped Windows lines.
fn collect_logical_lines(text: &str) -> Vec<String> {
    let mut lines = Vec::new();
    for raw_line in text.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        lines.push(trimmed.to_string());

        let mut decoded_any_json = false;
        if trimmed.contains('"') && (trimmed.contains("\\n") || trimmed.contains("\\\\")) {
            for decoded in extract_json_strings(trimmed) {
                if decoded.contains("_npx") {
                    decoded_any_json = true;
                    for inner in decoded.lines() {
                        let inner = inner.trim();
                        if !inner.is_empty() {
                            lines.push(inner.to_string());
                        }
                    }
                }
            }
        }

        // Handle unquoted JSON-escaped strings (e.g. `...\\nnpm error path C:\\\\...`).
        if !decoded_any_json && (trimmed.contains("\\\\_npx\\\\") || trimmed.contains("\\n")) {
            let unescaped = unescape_inline_escaped_line(trimmed);
            for inner in unescaped.lines() {
                let inner = inner.trim();
                if !inner.is_empty() && inner != trimmed {
                    lines.push(inner.to_string());
                }
            }
        }
    }
    lines
}

/// Extract valid JSON string literals embedded in a line (e.g. `"data": "..."`).
fn extract_json_strings(line: &str) -> Vec<String> {
    let bytes = line.as_bytes();
    let mut results = Vec::new();
    let mut idx = 0;
    while idx < bytes.len() {
        if bytes[idx] != b'"' {
            idx += 1;
            continue;
        }
        let start = idx;
        idx += 1;
        let mut escaped = false;
        while idx < bytes.len() {
            let byte = bytes[idx];
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                if let Ok(decoded) = serde_json::from_str::<String>(&line[start..=idx]) {
                    results.push(decoded);
                }
                idx += 1;
                break;
            }
            idx += 1;
        }
    }
    results
}

/// Unescape literal `\n` / `\r` and `\\` when a caller passed an unquoted
/// escaped string (like `npm error code ENOENT\nnpm error path C:\\Users\\...`).
/// Only converts `\\` -> `\` when `\\` is present so raw Windows paths like
/// `C:\Users\nate` are never mangled.
fn unescape_inline_escaped_line(line: &str) -> String {
    let has_double_backslash = line.contains("\\\\");
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.peek().copied() {
                Some('\\') if has_double_backslash => {
                    chars.next();
                    out.push('\\');
                }
                Some('n') if has_double_backslash || !looks_like_windows_path(line) => {
                    chars.next();
                    out.push('\n');
                }
                Some('r') if has_double_backslash || !looks_like_windows_path(line) => {
                    chars.next();
                    out.push('\r');
                }
                _ => out.push(ch),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn looks_like_windows_path(line: &str) -> bool {
    let bytes = line.as_bytes();
    bytes
        .windows(3)
        .any(|w| w[0].is_ascii_alphabetic() && w[1] == b':' && (w[2] == b'\\' || w[2] == b'/'))
}

fn scan_line_for_candidates(
    line: &str,
    allow_enoent: bool,
    allow_node_modules: bool,
    seen: &mut HashSet<NpxCandidate>,
    out: &mut Vec<NpxCandidate>,
) {
    for (at, _) in line.match_indices("_npx") {
        // Must have a path separator immediately before `_npx`.
        let Some(sep_before_idx) = sep_before(line, at) else {
            continue;
        };

        // Must have a path separator immediately after `_npx`.
        let after_npx = &line[at + 4..];
        let sep_after_len = leading_sep_len(after_npx);
        if sep_after_len == 0 {
            continue;
        }
        let hash_slice = &after_npx[sep_after_len..];
        let hash_len = hash_slice
            .bytes()
            .take_while(|b| b.is_ascii_hexdigit())
            .count();
        if !(MIN_HASH_LEN..=MAX_HASH_LEN).contains(&hash_len) {
            continue;
        }
        let hash = &hash_slice[..hash_len];
        let after_hash = &hash_slice[hash_len..];

        let reason = classify_suffix(after_hash, allow_enoent, allow_node_modules);
        let Some(reason) = reason else {
            continue;
        };

        let prefix = &line[..sep_before_idx];
        let Some(cache_root) = extract_cache_root(prefix) else {
            continue;
        };

        let entry_dir = PathBuf::from(&cache_root).join("_npx").join(hash);
        let candidate = NpxCandidate {
            entry_dir,
            reason,
            missing_bin: None,
        };
        if seen.insert(candidate.clone()) {
            out.push(candidate);
        }
    }
}

fn sep_before(line: &str, idx: usize) -> Option<usize> {
    if idx == 0 {
        return None;
    }
    let bytes = line.as_bytes();
    let prev = bytes[idx - 1];
    if prev != b'/' && prev != b'\\' {
        return None;
    }
    // Step over a doubled backslash if present (e.g. `\\_npx`).
    if prev == b'\\' && idx >= 2 && bytes[idx - 2] == b'\\' {
        Some(idx - 2)
    } else {
        Some(idx - 1)
    }
}

fn leading_sep_len(text: &str) -> usize {
    let bytes = text.as_bytes();
    match bytes.first().copied() {
        Some(b'/') => 1,
        Some(b'\\') if bytes.get(1) == Some(&b'\\') => 2,
        Some(b'\\') => 1,
        _ => 0,
    }
}

fn classify_suffix(
    after_hash: &str,
    allow_enoent: bool,
    allow_node_modules: bool,
) -> Option<NpxCorruptionReason> {
    let sep_len = leading_sep_len(after_hash);
    if sep_len > 0 {
        let rest = &after_hash[sep_len..];
        if allow_enoent && matches_ascii_prefix_with_boundary(rest, "package.json") {
            return Some(NpxCorruptionReason::MissingPackageJson);
        }
        if allow_node_modules && matches_node_modules_prefix(rest) {
            return Some(NpxCorruptionReason::BrokenNodeModules);
        }
        return None;
    }

    if allow_enoent && starts_with_terminator(after_hash) {
        return Some(NpxCorruptionReason::MissingPackageJson);
    }

    None
}

fn matches_ascii_prefix_with_boundary(text: &str, target: &str) -> bool {
    if text.len() < target.len() || !text.is_char_boundary(target.len()) {
        return false;
    }
    text[..target.len()].eq_ignore_ascii_case(target)
        && starts_with_terminator(&text[target.len()..])
}

fn matches_node_modules_prefix(text: &str) -> bool {
    const TARGET: &str = "node_modules";
    if text.len() < TARGET.len() || !text.is_char_boundary(TARGET.len()) {
        return false;
    }
    if !text[..TARGET.len()].eq_ignore_ascii_case(TARGET) {
        return false;
    }
    let rest = &text[TARGET.len()..];
    leading_sep_len(rest) > 0 || starts_with_terminator(rest)
}

fn starts_with_terminator(rest: &str) -> bool {
    if rest.starts_with("\\n") || rest.starts_with("\\r") {
        return true;
    }
    rest.chars().next().is_none_or(|c| {
        c.is_whitespace() || matches!(c, '\'' | '"' | ',' | ':' | ';' | ')' | ']' | '}')
    })
}

/// Recover the `<cache_root>` immediately preceding `/_npx` or `\_npx` on a
/// diagnostic line, supporting spaces in paths, quotes, `file://` URLs,
/// `npm error path ...` prefixes, and Windows drive roots.
fn extract_cache_root(prefix: &str) -> Option<String> {
    let mut candidate = prefix;

    // 1. If the path is inside quotes or a stack-frame paren, start after the
    //    rightmost opening delimiter whose remainder looks like a path or `file://`.
    for delim in ['\'', '"', '('] {
        if let Some(after) = candidate
            .match_indices(delim)
            .rev()
            .map(|(pos, _)| candidate[pos + 1..].trim_start())
            .find(|after| looks_like_root_or_file_url(after))
        {
            candidate = after;
            break;
        }
    }

    // 2. Unwrap `file://` URLs (Node ESM stack traces).
    let mut from_file_url = false;
    let lower = candidate.to_ascii_lowercase();
    if let Some(pos) = lower.rfind("file://") {
        let mut after = &candidate[pos + "file://".len()..];
        // Windows file URL: `file:///C:/Users/...` -> `C:/Users/...`.
        let bytes = after.as_bytes();
        if bytes.len() >= 4
            && bytes[0] == b'/'
            && bytes[1].is_ascii_alphabetic()
            && bytes[2] == b':'
            && (bytes[3] == b'/' || bytes[3] == b'\\')
        {
            after = &after[1..];
        }
        candidate = after;
        from_file_url = true;
    }

    // 3. Strip known log/error prefixes when not already isolated at a root.
    if !looks_like_absolute_root(candidate) {
        let lower = candidate.to_ascii_lowercase();
        let mut best: Option<&str> = None;
        for marker in [
            "npm error path ",
            "npm err! path ",
            "imported from ",
            "open ",
            "at ",
            "- ",
        ] {
            if let Some(pos) = lower.rfind(marker) {
                let boundary_ok =
                    pos == 0 || candidate[..pos].ends_with(|c: char| c.is_whitespace() || c == ',');
                if boundary_ok {
                    let after = candidate[pos + marker.len()..].trim_start();
                    if looks_like_absolute_root(after) {
                        best = Some(after);
                        break;
                    }
                }
            }
        }
        if let Some(after) = best {
            candidate = after;
        }
    }

    // 4. Fallback: find the rightmost Windows drive root or whitespace-delimited
    //    Unix root inside the prefix.
    if !looks_like_absolute_root(candidate) {
        if let Some(pos) = find_last_windows_root(candidate) {
            candidate = &candidate[pos..];
        } else if let Some(pos) = candidate
            .match_indices('/')
            .map(|(i, _)| i)
            .rev()
            .find(|&i| {
                i == 0
                    || candidate[..i]
                        .ends_with(|c: char| c.is_whitespace() || matches!(c, '=' | ',' | ';'))
            })
        {
            candidate = &candidate[pos..];
        }
    }

    let decoded = if from_file_url {
        percent_decode(candidate)
    } else {
        candidate.to_string()
    };

    let normalized = normalize_root_slashes(&decoded);
    let trimmed = trim_trailing_seps(&normalized);
    if !looks_like_absolute_root(trimmed) {
        return None;
    }
    Some(trimmed.to_string())
}

fn looks_like_root_or_file_url(s: &str) -> bool {
    looks_like_absolute_root(s)
        || s.as_bytes()
            .get(..7)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"file://"))
}

fn looks_like_absolute_root(s: &str) -> bool {
    let bytes = s.as_bytes();
    if bytes.first() == Some(&b'/') {
        return true;
    }
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
}

fn find_last_windows_root(s: &str) -> Option<usize> {
    let bytes = s.as_bytes();
    if bytes.len() < 3 {
        return None;
    }
    (0..=bytes.len() - 3).rev().find(|&i| {
        bytes[i].is_ascii_alphabetic()
            && bytes[i + 1] == b':'
            && (bytes[i + 2] == b'\\' || bytes[i + 2] == b'/')
            && (i == 0
                || s[..i]
                    .ends_with(|c: char| c.is_whitespace() || matches!(c, '=' | ',' | ';' | ':')))
    })
}

fn normalize_root_slashes(s: &str) -> String {
    if s.contains("\\\\") && looks_like_windows_path(s) {
        s.replace("\\\\", "\\")
    } else {
        s.to_string()
    }
}

fn trim_trailing_seps(s: &str) -> &str {
    let trimmed = s.trim_end_matches(['/', '\\']);
    if trimmed.is_empty() && s.starts_with('/') {
        "/"
    } else if trimmed.len() == 2
        && trimmed.as_bytes()[0].is_ascii_alphabetic()
        && trimmed.as_bytes()[1] == b':'
    {
        // Keep drive root separator (e.g. `C:\`).
        &s[..3.min(s.len())]
    } else {
        trimmed
    }
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| input.to_string())
}

fn hex_val(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// Allowed `<cache_root>/_npx` parent directories that exist as non-symlink
/// directories on disk, returned in canonical form so ancestor system symlinks
/// (such as macOS `/var` -> `/private/var`) compare cleanly.
fn canonical_allowed_npx_roots(config: &AgentConfig) -> Vec<PathBuf> {
    let mut canonical = Vec::new();
    for root in raw_allowed_npx_roots(config) {
        let Ok(meta) = std::fs::symlink_metadata(&root) else {
            continue;
        };
        if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
            continue;
        }
        if let Ok(canon) = std::fs::canonicalize(&root) {
            if !canonical.contains(&canon) {
                canonical.push(canon);
            }
        }
    }
    canonical
}

fn raw_allowed_npx_roots(config: &AgentConfig) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    let mut push_cache = |cache_dir: PathBuf| {
        if !cache_dir.as_os_str().is_empty() {
            let npx_dir = cache_dir.join("_npx");
            if !roots.contains(&npx_dir) {
                roots.push(npx_dir);
            }
        }
    };

    for (key, value) in &config.env {
        if key.eq_ignore_ascii_case("npm_config_cache") && !value.trim().is_empty() {
            push_cache(PathBuf::from(value.trim()));
        }
    }

    for var in ["npm_config_cache", "NPM_CONFIG_CACHE"] {
        if let Some(value) = std::env::var_os(var) {
            if !value.is_empty() {
                push_cache(PathBuf::from(value));
            }
        }
    }

    let cwd = std::env::current_dir().ok();
    if let Some(cache) = npx_missing_bin::npm_reported_cache(config, cwd.as_deref()) {
        push_cache(cache);
    }

    #[cfg(not(target_os = "windows"))]
    {
        for (key, value) in &config.env {
            if key == "HOME" && !value.trim().is_empty() {
                push_cache(PathBuf::from(value.trim()).join(".npm"));
            }
        }
        if let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
            push_cache(PathBuf::from(home).join(".npm"));
        }
    }

    #[cfg(target_os = "windows")]
    {
        for (key, value) in &config.env {
            if (key.eq_ignore_ascii_case("LOCALAPPDATA") || key.eq_ignore_ascii_case("APPDATA"))
                && !value.trim().is_empty()
            {
                push_cache(PathBuf::from(value.trim()).join("npm-cache"));
            } else if key.eq_ignore_ascii_case("USERPROFILE") && !value.trim().is_empty() {
                push_cache(PathBuf::from(value.trim()).join(".npm"));
            }
        }
        for var in ["LOCALAPPDATA", "APPDATA"] {
            if let Some(base) = std::env::var_os(var).filter(|v| !v.is_empty()) {
                push_cache(PathBuf::from(base).join("npm-cache"));
            }
        }
        if let Some(home) = std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()) {
            push_cache(PathBuf::from(home).join(".npm"));
        }
    }

    roots
}

/// Validate structural invariants (no `..`, 8-64 hex name, non-symlink `_npx`
/// parent under an allowed root) and return the canonical gate key
/// `<canon_parent>/<entry_name>` without requiring the entry to exist yet.
fn validate_candidate_location(
    target: &Path,
    allowed_roots: &[PathBuf],
) -> Result<PathBuf, &'static str> {
    if target
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return Err("path contains parent-dir traversal");
    }

    let entry_name = target
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("entry name is not valid UTF-8")?;
    if !(MIN_HASH_LEN..=MAX_HASH_LEN).contains(&entry_name.len())
        || !entry_name.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err("entry name is not an 8-64 character hex hash");
    }

    let parent = target.parent().ok_or("entry has no parent directory")?;
    if parent.file_name().and_then(|name| name.to_str()) != Some("_npx") {
        return Err("parent directory is not named _npx");
    }

    let parent_meta =
        std::fs::symlink_metadata(parent).map_err(|_| "_npx parent does not exist")?;
    if parent_meta.file_type().is_symlink() || !parent_meta.file_type().is_dir() {
        return Err("_npx parent is a symlink or not a directory");
    }
    let canon_parent =
        std::fs::canonicalize(parent).map_err(|_| "failed to canonicalize _npx parent")?;
    if !allowed_roots.iter().any(|root| root == &canon_parent) {
        return Err("entry is outside allowed npm cache roots");
    }

    Ok(canon_parent.join(entry_name))
}

/// Validate every safety invariant on `candidate` before any deletion occurs.
/// Returns the canonical target path on success, or a static reason string if
/// the path must not be deleted.
fn validate_candidate(
    candidate: &NpxCandidate,
    allowed_roots: &[PathBuf],
) -> Result<PathBuf, &'static str> {
    let target = &candidate.entry_dir;
    let expected = validate_candidate_location(target, allowed_roots)?;
    let canon_parent = expected.parent().ok_or("entry has no parent directory")?;

    let target_meta = std::fs::symlink_metadata(target).map_err(|_| "entry does not exist")?;
    if target_meta.file_type().is_symlink() {
        return Err("entry is a symlink");
    }
    if !target_meta.file_type().is_dir() {
        return Err("entry is not a directory");
    }

    let canon_target =
        std::fs::canonicalize(target).map_err(|_| "failed to canonicalize entry directory")?;
    if canon_target.parent() != Some(canon_parent) {
        return Err("canonical entry escaped its _npx parent");
    }

    if candidate.reason == NpxCorruptionReason::MissingPackageJson
        && !is_package_json_missing(&canon_target)
    {
        return Err("package.json exists on disk");
    }

    if candidate.reason == NpxCorruptionReason::MissingBin {
        let bin = candidate
            .missing_bin
            .as_deref()
            .ok_or("missing-bin candidate has no bin name")?;
        if !npx_missing_bin::is_bin_shim_missing(&canon_target, bin) {
            return Err("the package bin shim exists on disk");
        }
    }

    Ok(canon_target)
}

fn is_package_json_missing(entry_dir: &Path) -> bool {
    matches!(
        std::fs::symlink_metadata(entry_dir.join("package.json")),
        Err(error) if error.kind() == ErrorKind::NotFound
    )
}

#[cfg(test)]
#[path = "npx_selfheal_tests.rs"]
mod tests;
