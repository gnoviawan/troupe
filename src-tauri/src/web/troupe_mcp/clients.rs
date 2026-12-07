//! Which AI apps use Troupe MCP, and what they did: the list Settings →
//! Troupe MCP shows so the user always sees who drives their Troupe.
//!
//! An app is known by the name it sends (`clientInfo`: per request under
//! protocol 2026-07-28, from `initialize` in older session-based versions),
//! how it reached the host (the desktop's own listener or the shared web
//! router) and, for the shared router, the address it called from. The list
//! lives in memory and starts empty when the host starts. It is bounded:
//! [`MAX_CLIENTS`] apps and [`MAX_ACTIVITY`] recent calls.
//!
//! The name is what the app says it is; any caller holding the token can
//! claim any name. The list is for transparency, not access control.

use std::collections::VecDeque;
use std::net::IpAddr;
use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use parking_lot::Mutex;
use serde::Serialize;

/// Apps kept in the list; the one seen longest ago is dropped first.
pub const MAX_CLIENTS: usize = 32;
/// Recent tool calls kept in the activity log.
pub const MAX_ACTIVITY: usize = 100;
/// An app seen within this long reads as connected.
pub const ACTIVE_WINDOW: Duration = Duration::from_secs(120);
/// Longest app name kept; longer ones are cut.
const MAX_NAME_CHARS: usize = 64;
/// Longest tool name or chat id kept in the activity log.
const MAX_FIELD_CHARS: usize = 128;
/// The name shown for an app that sent none.
pub const UNNAMED_CLIENT: &str = "Unnamed AI app";

/// How an app reached the host.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Transport {
    /// The desktop's own loopback listener, through the `troupe mcp` helper
    /// or a direct local URL.
    Local,
    /// The shared web router (`troupe-server`, or shared-live).
    Remote,
}

/// Who made one MCP request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caller {
    pub name: Option<String>,
    pub version: Option<String>,
    pub transport: Transport,
    /// The address it called from; kept for [`Transport::Remote`] only.
    pub address: Option<IpAddr>,
}

impl Caller {
    /// Keyed by the cleaned name, so names that differ only in what
    /// cleaning drops are one app.
    fn key(&self) -> String {
        let name =
            clean_name(self.name.as_deref()).map_or_else(String::new, |name| name.to_lowercase());
        match (self.transport, self.address) {
            (Transport::Remote, Some(address)) => format!("remote:{address}:{name}"),
            (Transport::Remote, None) => format!("remote::{name}"),
            (Transport::Local, _) => format!("local:{name}"),
        }
    }
}

/// One app in the list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ConnectedClient {
    /// Stable while the host runs; the forget route takes it.
    pub id: String,
    pub name: String,
    pub version: Option<String>,
    pub transport: Transport,
    /// Where a remote app called from.
    pub address: Option<String>,
    pub first_seen_ms: u64,
    pub last_seen_ms: u64,
    /// Seen within the last two minutes.
    pub active: bool,
    pub tool_calls: u64,
    pub last_tool: Option<String>,
}

/// One tool call in the activity log, newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ActivityEntry {
    pub at_ms: u64,
    pub client_id: String,
    pub client_name: String,
    pub tool: String,
    /// The chat the call named, when it named one.
    pub thread_id: Option<String>,
    /// `false` when the call was refused or failed.
    pub ok: bool,
}

#[derive(Debug, Clone)]
struct Entry {
    client: ConnectedClient,
    last_seen: SystemTime,
}

#[derive(Default)]
struct Inner {
    clients: Vec<(String, Entry)>,
    activity: VecDeque<ActivityEntry>,
    next_id: u64,
}

/// The host's list of apps and their recent calls.
#[derive(Default)]
pub struct Registry {
    inner: Mutex<Inner>,
}

fn millis(at: SystemTime) -> u64 {
    at.duration_since(UNIX_EPOCH).map_or(0, |since| {
        u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
    })
}

/// Characters a name or id must not carry into the page: controls, and the
/// invisible format characters (bidi overrides and isolates, zero-width
/// characters, the BOM, soft hyphen) that can make text render misleadingly.
fn hidden(c: char) -> bool {
    c.is_control()
        || matches!(c,
            '\u{00AD}' | '\u{061C}' | '\u{180E}'
            | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{2069}'
            | '\u{FEFF}')
}

/// `value` without hidden characters, at most [`MAX_FIELD_CHARS`] long.
fn clean_field(value: &str) -> String {
    value
        .chars()
        .filter(|c| !hidden(*c))
        .take(MAX_FIELD_CHARS)
        .collect()
}

fn clean_name(name: Option<&str>) -> Option<String> {
    let name: String = name?
        .chars()
        .filter(|c| !hidden(*c))
        .take(MAX_NAME_CHARS)
        .collect();
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_string())
}

impl Registry {
    /// Note that `caller` connected or listed the tools.
    pub fn seen(&self, caller: &Caller) {
        self.seen_at(caller, SystemTime::now());
    }

    /// Note a tool call by `caller` and how it went.
    pub fn called(&self, caller: &Caller, tool: &str, thread_id: Option<String>, ok: bool) {
        self.called_at(caller, tool, thread_id, ok, SystemTime::now());
    }

    pub(crate) fn seen_at(&self, caller: &Caller, now: SystemTime) -> String {
        let mut inner = self.inner.lock();
        Self::touch(&mut inner, caller, now)
    }

    pub(crate) fn called_at(
        &self,
        caller: &Caller,
        tool: &str,
        thread_id: Option<String>,
        ok: bool,
        now: SystemTime,
    ) {
        let tool = clean_field(tool);
        let thread_id = thread_id.map(|id| clean_field(&id));
        let mut inner = self.inner.lock();
        let id = Self::touch(&mut inner, caller, now);
        let name = match inner
            .clients
            .iter_mut()
            .find(|(_, entry)| entry.client.id == id)
        {
            Some((_, entry)) => {
                entry.client.tool_calls = entry.client.tool_calls.saturating_add(1);
                entry.client.last_tool = Some(tool.clone());
                entry.client.name.clone()
            }
            None => UNNAMED_CLIENT.to_string(),
        };
        inner.activity.push_front(ActivityEntry {
            at_ms: millis(now),
            client_id: id,
            client_name: name,
            tool,
            thread_id,
            ok,
        });
        inner.activity.truncate(MAX_ACTIVITY);
    }

    /// Find or add `caller`, mark it seen at `now`, and return its id.
    fn touch(inner: &mut Inner, caller: &Caller, now: SystemTime) -> String {
        let key = caller.key();
        let name = clean_name(caller.name.as_deref());
        let version = clean_name(caller.version.as_deref());
        if let Some((_, entry)) = inner.clients.iter_mut().find(|(k, _)| *k == key) {
            entry.last_seen = now;
            entry.client.last_seen_ms = millis(now);
            if version.is_some() {
                entry.client.version = version;
            }
            return entry.client.id.clone();
        }
        if inner.clients.len() >= MAX_CLIENTS {
            if let Some(oldest) = inner
                .clients
                .iter()
                .enumerate()
                .min_by_key(|(_, (_, entry))| entry.last_seen)
                .map(|(index, _)| index)
            {
                let (_, dropped) = inner.clients.remove(oldest);
                let gone = dropped.client.id.clone();
                inner.activity.retain(|entry| entry.client_id != gone);
                log::info!(
                    "[troupe-mcp] dropped {} from the connected list (list full)",
                    dropped.client.name
                );
            }
        }
        inner.next_id += 1;
        let id = format!("client-{}", inner.next_id);
        let display = name.unwrap_or_else(|| UNNAMED_CLIENT.to_string());
        log::info!(
            "[troupe-mcp] new connection: {display} ({})",
            match caller.transport {
                Transport::Local => "this computer",
                Transport::Remote => "remote",
            }
        );
        inner.clients.push((
            key,
            Entry {
                client: ConnectedClient {
                    id: id.clone(),
                    name: display,
                    version,
                    transport: caller.transport,
                    address: match caller.transport {
                        Transport::Remote => caller.address.map(|address| address.to_string()),
                        Transport::Local => None,
                    },
                    first_seen_ms: millis(now),
                    last_seen_ms: millis(now),
                    active: true,
                    tool_calls: 0,
                    last_tool: None,
                },
                last_seen: now,
            },
        ));
        id
    }

    /// The apps, most recently seen first.
    #[must_use]
    pub fn clients(&self) -> Vec<ConnectedClient> {
        self.clients_at(SystemTime::now())
    }

    pub(crate) fn clients_at(&self, now: SystemTime) -> Vec<ConnectedClient> {
        let inner = self.inner.lock();
        let mut clients: Vec<ConnectedClient> = inner
            .clients
            .iter()
            .map(|(_, entry)| {
                let mut client = entry.client.clone();
                client.active = now
                    .duration_since(entry.last_seen)
                    .map_or(true, |since| since <= ACTIVE_WINDOW);
                client
            })
            .collect();
        clients.sort_by_key(|client| std::cmp::Reverse(client.last_seen_ms));
        clients
    }

    /// The recent calls, newest first.
    #[must_use]
    pub fn activity(&self) -> Vec<ActivityEntry> {
        self.inner.lock().activity.iter().cloned().collect()
    }

    /// Take an app off the list with its activity. Returns whether it was
    /// there. It comes back on its next call: only turning Troupe MCP off
    /// stops an app.
    pub fn forget(&self, id: &str) -> bool {
        let mut inner = self.inner.lock();
        let before = inner.clients.len();
        inner.clients.retain(|(_, entry)| entry.client.id != id);
        inner.activity.retain(|entry| entry.client_id != id);
        before != inner.clients.len()
    }
}

static REGISTRY: OnceLock<Registry> = OnceLock::new();

/// The host's list.
pub fn registry() -> &'static Registry {
    REGISTRY.get_or_init(Registry::default)
}

#[cfg(test)]
#[path = "clients_tests.rs"]
mod tests;
