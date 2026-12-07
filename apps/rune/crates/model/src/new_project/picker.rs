//! The in-app folder picker (`DirectoryPicker`): one level of the server's folders at a time
//! over `GET /fs/browse`, Up to the parent, and "Select Current Folder". The desktop app
//! talking to its own server uses the system dialog instead.

use serde::Deserialize;
use serde_json::Value;

/// A `/fs/browse` entry (`DirectoryEntry`); the picker keeps directories only.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Entry {
    pub name: String,
    pub path: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub ignored: Option<bool>,
}

impl Entry {
    #[must_use]
    pub fn ignored(&self) -> bool {
        self.ignored == Some(true)
    }
}

/// Whether a path is UNC (`\\server\share`, `//server/share`).
#[must_use]
pub fn is_unc(path: &str) -> bool {
    path.replace('\\', "/").starts_with("//")
}

fn is_drive(segment: &str) -> bool {
    let b = segment.as_bytes();
    b.len() == 2 && b[0].is_ascii_alphabetic() && b[1] == b':'
}

/// `parentPath`: one level up, or `None` at a root (`/`, `C:\`, a UNC share root, empty).
/// `C:\Users\foo` → `C:/Users`, `C:\Users` → `C:/`, `/foo` → `/`, `\\s\share\foo` → `//s/share`.
#[must_use]
pub fn parent_path(path: &str) -> Option<String> {
    if path.is_empty() {
        return None;
    }
    let normalized = path.replace('\\', "/");
    let segments: Vec<&str> = normalized.split('/').filter(|s| !s.is_empty()).collect();
    if segments.is_empty() || (segments.len() == 1 && is_drive(segments[0])) {
        return None;
    }
    let unc = normalized.starts_with("//");
    if unc && segments.len() == 2 {
        return None;
    }
    let parents = &segments[..segments.len() - 1];
    if parents.is_empty() {
        return Some("/".into());
    }
    let joined = parents.join("/");
    if is_drive(parents[0]) {
        return Some(if parents.len() == 1 { format!("{joined}/") } else { joined });
    }
    Some(if unc { format!("//{joined}") } else { format!("/{joined}") })
}

/// `childPath`: `name` under `dir`, with `/` unless `dir` already ends in a separator.
#[must_use]
pub fn child_path(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        return name.to_owned();
    }
    let sep = if dir.ends_with('/') || dir.ends_with('\\') { "" } else { "/" };
    format!("{dir}{sep}{name}")
}

/// `deriveCurrentFromEntries`: the folder the entries sit in, from the first entry with a parent.
#[must_use]
pub fn derive_current(entries: &[Entry]) -> Option<String> {
    entries.iter().find_map(|e| parent_path(&e.path))
}

/// `resolveInitialPath`: where the picker opens, from the host's OS in the agent catalog
/// (`host.os`). Without a catalog the client's own platform decides.
#[must_use]
pub fn initial_path(host_os: Option<&str>, client_windows: bool) -> String {
    match host_os {
        Some("windows") => "C:\\".into(),
        Some(_) => "/".into(),
        None if client_windows => "C:\\".into(),
        None => "/".into(),
    }
}

/// The catalog's `host.os`.
#[must_use]
pub fn host_os(catalog: &Value) -> Option<&str> {
    catalog.pointer("/host/os").and_then(Value::as_str).filter(|s| !s.is_empty())
}

/// The picker while it is open.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Picker {
    /// Bumped on every open, listing and close: a stale answer never lands.
    pub session: u64,
    pub current: String,
    pub entries: Vec<Entry>,
    pub loading: bool,
    pub error: Option<String>,
    /// Waiting for the agent catalog to say where to start.
    pub awaiting_root: bool,
}

impl Picker {
    /// A listing of `path` starts; the returned session tags its answer.
    pub fn load(&mut self, path: &str) -> u64 {
        self.session += 1;
        self.loading = true;
        self.error = None;
        self.awaiting_root = false;
        self.current = path.to_owned();
        self.session
    }

    /// `/fs/browse`'s answer for `session` (`Err`: the refusal's message). False when stale.
    pub fn listed(&mut self, session: u64, path: &str, answer: Result<Value, String>) -> bool {
        if session != self.session {
            return false;
        }
        self.loading = false;
        match answer {
            Ok(v) => {
                let mut dirs: Vec<Entry> = serde_json::from_value::<Vec<Entry>>(v).unwrap_or_default();
                dirs.retain(|e| e.kind == "directory");
                self.current = derive_current(&dirs).unwrap_or_else(|| path.to_owned());
                self.entries = dirs;
            }
            Err(e) => {
                self.entries.clear();
                self.current = path.to_owned();
                self.error = Some(if e.is_empty() { "Unable to list this directory".into() } else { e });
            }
        }
        true
    }

    /// Up's target, when there is one.
    #[must_use]
    pub fn up(&self) -> Option<String> {
        parent_path(&self.current)
    }

    /// Where a row leads: the server's full path, else joined.
    #[must_use]
    pub fn into_entry(&self, entry: &Entry) -> String {
        if entry.path.is_empty() { child_path(&self.current, &entry.name) } else { entry.path.clone() }
    }
}
