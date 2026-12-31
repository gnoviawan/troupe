//! A project's terminal layout (`terminals/<projectId>`, device scope,
//! `PersistedTerminalLayout`): the terminals the project shows, with their tab names, so a
//! restart brings each terminal back under the name it had (`useTerminalAutoSave`).
//!
//! Rune web shares its device id with React web, so both clients write this key. Before each
//! write the app reads the key again and [`merge`]s only what Rune changed into what the key
//! holds now: React's entries are never dropped or rolled back. The output of a terminal this
//! client shows is replaced by the text it shows ([`with_output`]).
//! The value is then trimmed under the host's cap as React's `trimTerminalLayout` does.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value, json};

/// The device key of a project's terminal layout, under `device/<deviceId>/`.
#[must_use]
pub fn key(project_id: &str) -> String {
    format!("terminals/{project_id}")
}

/// `STORE_VALUE_MAX_BYTES`: the largest serialized value the host accepts.
pub const STORE_VALUE_MAX_BYTES: usize = 256 * 1024;

/// A terminal tab the project shows: its id, and what the app knows of it (a restored tab
/// not attached yet knows nothing).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    pub id: String,
    pub name: Option<String>,
    pub shell: Option<String>,
    pub cwd: Option<String>,
}

fn entry_of<'a>(list: &'a [Value], id: &str) -> Option<&'a Value> {
    list.iter().find(|t| t["id"].as_str() == Some(id))
}

/// The saved name of terminal `id` in a layout's terminal list.
#[must_use]
pub fn saved_name(saved: &[Value], id: &str) -> Option<String> {
    entry_of(saved, id).and_then(|t| t["name"].as_str()).filter(|n| !n.is_empty()).map(str::to_owned)
}

/// The saved shell of terminal `id` in a layout's terminal list.
#[must_use]
pub fn saved_shell(saved: &[Value], id: &str) -> Option<String> {
    entry_of(saved, id).and_then(|t| t["shell"].as_str()).filter(|c| !c.trim().is_empty()).map(str::to_owned)
}

/// The saved cwd of terminal `id` in a layout's terminal list.
#[must_use]
pub fn saved_cwd(saved: &[Value], id: &str) -> Option<String> {
    entry_of(saved, id).and_then(|t| t["cwd"].as_str()).filter(|c| !c.trim().is_empty()).map(str::to_owned)
}

/// The most lines saved for a terminal (`DEFAULT_SCROLLBACK_LIMIT`).
pub const MAX_LINES: usize = 10_000;

/// What terminal `id` printed before the restart, from a layout's terminal list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Printed {
    /// Its text, line by line (`scrollback`).
    Lines(Vec<String>),
    /// What its program wrote (`transcript`), which React saves for a terminal it doesn't show.
    Raw(String),
}

/// The saved output of terminal `id` in a layout's terminal list.
#[must_use]
pub fn saved_output(saved: &[Value], id: &str) -> Option<Printed> {
    let entry = entry_of(saved, id)?;
    // React's order: the transcript, when there is one, is the newer of the two.
    if let Some(raw) = entry["transcript"].as_str().filter(|raw| !raw.is_empty()) {
        return Some(Printed::Raw(raw.to_owned()));
    }
    let lines: Vec<String> = entry["scrollback"].as_array()?.iter().filter_map(Value::as_str).map(str::to_owned).collect();
    (!lines.is_empty()).then_some(Printed::Lines(lines))
}

/// `list` with the text each terminal shows now (`output`, by id). What React saved of such a
/// terminal is older: its transcript and modes go, as they would be replayed instead.
#[must_use]
pub fn with_output(mut list: Vec<Value>, output: &BTreeMap<String, Vec<String>>) -> Vec<Value> {
    for entry in list.iter_mut().filter_map(Value::as_object_mut) {
        let Some(lines) = entry.get("id").and_then(Value::as_str).and_then(|id| output.get(id)) else { continue };
        entry.insert("scrollback".into(), json!(lines[lines.len().saturating_sub(MAX_LINES)..]));
        entry.remove("transcript");
        entry.remove("modes");
    }
    list
}

fn fields(tab: &Shown) -> [(&'static str, Option<&str>); 3] {
    [("name", tab.name.as_deref()), ("shell", tab.shell.as_deref()), ("cwd", tab.cwd.as_deref().filter(|c| !c.is_empty()))]
}

/// `base` with the fields of `tab` that Rune changed since its last acknowledged save: a field
/// equal to Rune's own value then (`prior`), or, where Rune held none, to the stored entry it
/// last read or wrote (`known`), keeps what `base` has.
fn updated(base: Option<&Value>, known: Option<&Value>, prior: Option<&Shown>, tab: &Shown) -> Value {
    let mut entry: Map<String, Value> = base.and_then(Value::as_object).cloned().unwrap_or_default();
    entry.insert("id".into(), json!(tab.id));
    let before = prior.map(fields);
    for (i, (field, value)) in fields(tab).into_iter().enumerate() {
        let Some(value) = value else { continue };
        let was = before.as_ref().and_then(|b| b[i].1);
        let unchanged = base.is_some()
            && match was {
                Some(was) => was == value,
                None => known.is_some_and(|k| k[field].as_str() == Some(value)),
            };
        if !unchanged {
            entry.insert(field.into(), json!(value));
        }
    }
    // `PersistedTerminal` requires both.
    entry.entry("name").or_insert_with(|| json!("Terminal"));
    entry.entry("shell").or_insert_with(|| json!(""));
    Value::Object(entry)
}

/// The terminal list to write: the key's current list (`fresh`) with Rune's changes merged in.
/// - Every entry of `fresh` stays, in its order, unless Rune closed that terminal itself
///   (`removed`). Its scrollback, transcript and other fields are kept as they are.
/// - A terminal Rune shows takes the name, shell and cwd Rune changed since its last
///   acknowledged save: compared with Rune's own values then (`prior`), else with the entry it
///   last read or wrote (`known`). A value Rune did not change keeps what `fresh` has.
/// - A terminal Rune shows that `fresh` lacks is added in tab order, from `known`'s entry when
///   there is one. A terminal Rune knows nothing of and no list names is left out.
#[must_use]
pub fn merge(fresh: &[Value], known: &[Value], prior: &[Shown], shown: &[Shown], removed: &BTreeSet<String>) -> Vec<Value> {
    let shown_of = |id: &str| shown.iter().find(|t| t.id == id);
    let prior_of = |id: &str| prior.iter().find(|t| t.id == id);
    let mut out: Vec<Value> = Vec::with_capacity(fresh.len() + shown.len());
    for entry in fresh {
        let Some(id) = entry["id"].as_str() else {
            out.push(entry.clone());
            continue;
        };
        match shown_of(id) {
            Some(tab) => out.push(updated(Some(entry), entry_of(known, id), prior_of(id), tab)),
            None if removed.contains(id) => {}
            None => out.push(entry.clone()),
        }
    }
    for tab in shown {
        if entry_of(fresh, &tab.id).is_some() {
            continue;
        }
        let before = entry_of(known, &tab.id);
        if before.is_none() && tab.name.is_none() && tab.shell.is_none() {
            continue;
        }
        out.push(updated(before, None, None, tab));
    }
    out
}

/// The active terminal to save: Rune's active terminal when the list has it, else the one the
/// key named when the list still has it.
#[must_use]
pub fn active(list: &[Value], rune: Option<&str>, fresh: Option<&str>) -> Option<String> {
    let listed = |id: &&str| entry_of(list, id).is_some();
    rune.filter(listed).or_else(|| fresh.filter(listed)).map(str::to_owned)
}

/// The stored layout: the list, the active terminal (when the list has it) and the time.
#[must_use]
pub fn layout(terminals: Vec<Value>, active: Option<&str>, updated_at: String) -> Value {
    let active = active.filter(|id| entry_of(&terminals, id).is_some());
    json!({ "activeTerminalId": active, "terminals": terminals, "updatedAt": updated_at })
}

/// `storedValueBytes`: the UTF-8 JSON size of `data` once wrapped as `{ _version, data }`.
#[must_use]
pub fn stored_value_bytes(data: &Value) -> usize {
    serde_json::to_string(&super::stored(data.clone())).map_or(usize::MAX, |s| s.len())
}

/// Granularity of the output share a trimmed terminal keeps (`KEEP_STEPS`).
const KEEP_STEPS: usize = 1024;

/// `tailChars`: the newest `keep` UTF-16 units of `text`, starting on a whole line unless the
/// cut already falls on a line start, and never inside a surrogate pair.
fn tail_chars(text: &str, keep: usize) -> String {
    let units = text.encode_utf16().count();
    if keep >= units {
        return text.to_owned();
    }
    if keep == 0 {
        return String::new();
    }
    let cut = units - keep;
    // The first char starting at or after `cut` (a char straddling it is a surrogate pair:
    // its low half would be a lone surrogate, so it is skipped).
    let mut seen = 0;
    let mut start = text.len();
    let mut before = None;
    for (i, ch) in text.char_indices() {
        if seen >= cut {
            start = i;
            break;
        }
        before = Some(ch);
        seen += ch.len_utf16();
    }
    let tail = &text[start..];
    if matches!(before, Some('\n' | '\r')) {
        return tail.to_owned();
    }
    match tail.find(['\n', '\r']) {
        Some(at) => {
            let rest = &tail[at..];
            let skip = if rest.starts_with("\r\n") { 2 } else { 1 };
            rest[skip..].to_owned()
        }
        None => tail.to_owned(),
    }
}

/// `shrinkTerminal`: `terminal` with only the newest `step / KEEP_STEPS` of its output.
fn shrink_terminal(terminal: &Value, step: usize) -> Value {
    let Some(map) = terminal.as_object() else { return terminal.clone() };
    let mut next = map.clone();
    next.remove("scrollback");
    next.remove("transcript");
    if let Some(lines) = map.get("scrollback").and_then(Value::as_array) {
        let keep = lines.len() * step / KEEP_STEPS;
        if keep > 0 {
            next.insert("scrollback".into(), Value::Array(lines[lines.len() - keep..].to_vec()));
        }
    }
    if let Some(text) = map.get("transcript").and_then(Value::as_str) {
        let units = text.encode_utf16().count();
        let kept = tail_chars(text, units * step / KEEP_STEPS);
        if !kept.is_empty() {
            next.insert("transcript".into(), json!(kept));
        }
    }
    Value::Object(next)
}

/// `trimTerminalLayout`: cut the oldest scrollback lines and transcript of every terminal by
/// the same share until the layout fits `cap`. The newest output of each terminal survives;
/// output goes entirely only when nothing else fits.
#[must_use]
pub fn trim(layout: Value, cap: usize) -> Value {
    if stored_value_bytes(&layout) <= cap {
        return layout;
    }
    let with_step = |step: usize| {
        let mut next = layout.clone();
        if let Some(list) = layout["terminals"].as_array() {
            next["terminals"] = Value::Array(list.iter().map(|t| shrink_terminal(t, step)).collect());
        }
        next
    };
    // `largestFitting`: the largest step in [0, KEEP_STEPS) that fits.
    let (mut lo, mut hi) = (0, KEEP_STEPS);
    while hi - lo > 1 {
        let mid = (lo + hi) / 2;
        if stored_value_bytes(&with_step(mid)) <= cap {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    with_step(lo)
}

/// Whether a failed read or write of the layout may succeed when tried again: a dropped link,
/// a timeout, or a store that could not write just then. A size or key refusal never will.
#[must_use]
pub fn transient(code: &str) -> bool {
    matches!(code, "closed" | "timeout" | "stale" | "STORE_UNAVAILABLE" | "STORE_WRITE_FAILED" | "STORE_CAS_FAILED")
}

#[cfg(test)]
#[path = "terminal_layout_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "terminal_layout_props_tests.rs"]
mod props_tests;
