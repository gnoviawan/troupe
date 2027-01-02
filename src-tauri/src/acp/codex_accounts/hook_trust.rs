//! Hook trust for a linked Account.
//!
//! Codex records hook trust in `config.toml` under
//! `hooks.state."<CODEX_HOME>/<file>:<event>:<group>:<handler>"`. The key
//! holds the per-Account path, so a hook trusted in the shared home is
//! untrusted in every linked Account. The trusted hash covers only the hook
//! declaration, so the same hash is valid under the Account's key.
//!
//! This module maps the shared entries to the Account's keys. The launch
//! passes them to one Codex process as session overrides. `config.toml` is
//! never written, so a revocation in the shared home applies on the next
//! launch.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

const CONFIG_FILE: &str = "config.toml";
/// Files of a Codex home that declare hooks.
const HOOK_FILES: &[&str] = &["hooks.json", CONFIG_FILE];
/// Upper bound on the size of the mapped entries. They travel in one
/// command-line argument.
const MAX_STATE_BYTES: usize = 16 * 1024;

/// Whether the shared `config.toml` can hold hook state. A cheap check that
/// spares a Codex probe for the usual home without hooks.
pub(crate) fn may_have_state(shared: &Path) -> bool {
    fs::read_to_string(shared.join(CONFIG_FILE))
        .is_ok_and(|text| text.contains("hooks") && text.contains("state"))
}

/// Whether `account/<name>` is a link to `shared/<name>`. A private file or a
/// copy is not the shared file.
fn is_shared(shared: &Path, account: &Path, name: &str) -> bool {
    let link = account.join(name);
    if !fs::symlink_metadata(&link).is_ok_and(|meta| meta.file_type().is_symlink()) {
        return false;
    }
    match (fs::canonicalize(&link), fs::canonicalize(shared.join(name))) {
        (Ok(resolved), Ok(expected)) => resolved == expected,
        _ => false,
    }
}

/// Whether the Account reads the shared `config.toml`.
pub(crate) fn shares_config(shared: &Path, account: &Path) -> bool {
    is_shared(shared, account, CONFIG_FILE)
}

/// Split `<source>:<event>:<group>:<handler>` into the source and the rest
/// (with its leading colon).
fn split_key(key: &str) -> Option<(&str, &str)> {
    let mut parts = key.rsplitn(4, ':');
    let handler = parts.next()?;
    let group = parts.next()?;
    let event = parts.next()?;
    let source = parts.next()?;
    let index = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    let label = !event.is_empty() && event.bytes().all(|b| b.is_ascii_lowercase() || b == b'_');
    (index(handler) && index(group) && label).then(|| (source, &key[source.len()..]))
}

/// The directory part of a source path, without the file name and separator.
fn parent_of<'a>(source: &'a str, name: &str) -> Option<&'a str> {
    let dir = source.strip_suffix(name)?;
    dir.strip_suffix(['/', '\\'])
}

/// The hook state of the user layer in a `config/read` reply.
fn user_state(config_read: &Value) -> Option<&Map<String, Value>> {
    let layers = config_read.get("layers").and_then(Value::as_array);
    let config = match layers {
        Some(layers) => layers.iter().find_map(|layer| {
            let name = layer.get("name")?;
            let user = name.get("type")?.as_str()? == "user"
                && name.get("profile").is_none_or(Value::is_null);
            user.then(|| layer.get("config")).flatten()
        })?,
        None => config_read.get("config")?,
    };
    config.pointer("/hooks/state")?.as_object()
}

/// The fields Codex reads, or `None` for an entry Codex would ignore.
fn clean_state(state: &Value) -> Option<Map<String, Value>> {
    let state = state.as_object()?;
    let mut clean = Map::new();
    if let Some(enabled) = state.get("enabled").filter(|v| !v.is_null()) {
        clean.insert("enabled".into(), Value::Bool(enabled.as_bool()?));
    }
    if let Some(hash) = state.get("trusted_hash").filter(|v| !v.is_null()) {
        let hash = hash.as_str()?;
        if !hash
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'-' | b'_'))
        {
            return None;
        }
        clean.insert("trusted_hash".into(), Value::String(hash.to_string()));
    }
    (!clean.is_empty()).then_some(clean)
}

/// The shared entries for each hook of the Account, keyed by the Account's
/// key.
///
/// `config_read` and `hooks_list` are the replies of `config/read` and
/// `hooks/list` in the Account's home. An entry is carried only when:
/// - the Account's `config.toml` and the hook's file are links to the shared
///   files;
/// - the shared key names the same file directly in the shared home;
/// - the Account has no entry of its own for that hook;
/// - the hook's command does not use `CODEX_HOME`, which names another
///   directory in the Account.
pub(crate) fn carried_state(
    shared: &Path,
    account: &Path,
    config_read: &Value,
    hooks_list: &Value,
) -> Map<String, Value> {
    let mut carried = Map::new();
    if !shares_config(shared, account) {
        return carried;
    }
    let Some(state) = user_state(config_read) else {
        return carried;
    };
    let Ok(shared_dir) = fs::canonicalize(shared) else {
        return carried;
    };
    let in_shared = |dir: &str| {
        let dir = PathBuf::from(dir);
        dir.is_absolute() && fs::canonicalize(dir).is_ok_and(|dir| dir == shared_dir)
    };
    let hooks = hooks_list
        .pointer("/data/0/hooks")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let mut size = 0;
    for hook in hooks {
        let text = |field: &str| hook.get(field).and_then(Value::as_str);
        if text("source") != Some("user") {
            continue;
        }
        let Some(key) = text("key") else { continue };
        if state.contains_key(key) {
            continue;
        }
        let Some((source, suffix)) = split_key(key) else {
            continue;
        };
        let Some(name) = HOOK_FILES
            .iter()
            .copied()
            .find(|name| parent_of(source, name).is_some())
        else {
            continue;
        };
        if !is_shared(shared, account, name) {
            continue;
        }
        let mut matches = state.iter().filter(|(candidate, _)| {
            split_key(candidate.trim()).is_some_and(|(from, rest)| {
                rest == suffix && parent_of(from, name).is_some_and(in_shared)
            })
        });
        let Some((_, entry)) = matches.next() else {
            continue;
        };
        // Two spellings of one shared key: which one applies is unclear.
        if matches.next().is_some() {
            continue;
        }
        let Some(mut entry) = clean_state(entry) else {
            continue;
        };
        if text("command").is_some_and(|command| command.to_uppercase().contains("CODEX_HOME")) {
            entry.remove("trusted_hash");
            if entry.is_empty() {
                continue;
            }
        }
        let entry = Value::Object(entry);
        size += key.len() + entry.to_string().len();
        if size > MAX_STATE_BYTES {
            log::warn!("[codex-accounts] too many hook trust entries; the rest were not carried");
            break;
        }
        carried.insert(key.to_string(), entry);
    }
    carried
}

/// Add `carried` to `hooks.state` of a `CODEX_CONFIG` object. An entry the
/// user put there wins. Returns `false` when the object has a shape this
/// cannot extend.
pub(crate) fn merge_into_config(
    config: &mut Map<String, Value>,
    carried: Map<String, Value>,
) -> bool {
    if config.keys().any(|key| key.starts_with("hooks.")) {
        return false;
    }
    let Some(hooks) = config
        .entry("hooks")
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
    else {
        return false;
    };
    let Some(state) = hooks
        .entry("state")
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
    else {
        return false;
    };
    for (key, entry) in carried {
        state.entry(key).or_insert(entry);
    }
    true
}

#[cfg(all(test, unix))]
#[path = "hook_trust_tests.rs"]
mod tests;
