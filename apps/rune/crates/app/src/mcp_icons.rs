//! Icons for configured MCP servers (`POST /mcp-servers/icons`, gh-2533).
//! The host resolves a `data:` URI. This module asks once per server list,
//! keeps the answer, and hands it to the Connectors menu and tool-call rows.
//! A miss stays a letter tile (menu) or the plug glyph (a tool row).

use std::collections::BTreeMap;

use client::http::{HttpError, HttpRequest, Method};
use model::acp::types::Object;
use rune::Image;
use serde_json::{Value, json};

use crate::State;
use crate::host::Fetch;

/// Resolved `data:` URIs by server id. `None` is a miss the host already answered.
#[derive(Clone, Debug, Default)]
pub struct Icons {
    by_id: BTreeMap<String, Option<String>>,
    /// The server list and theme the in-flight or stored answer belongs to.
    fingerprint: String,
    /// The list a failed ask was for. Empty when the last ask succeeded.
    failed: String,
    /// `State::now` before a failed ask may run again.
    retry_at: f64,
}

/// A failed icon request waits this long. The poll runs every frame, so a
/// cleared fingerprint alone would ask again on the next frame.
const RETRY_AFTER: f64 = 5.0;

/// Lowercase, and every character outside `[a-z0-9_-]` becomes `_`.
/// Agents mangle a server name into `mcp__<server>__tool` the same way.
pub fn normalize(name: &str) -> String {
    name.chars()
        .map(|ch| {
            let lower = ch.to_ascii_lowercase();
            if lower.is_ascii_alphanumeric() || lower == '_' || lower == '-' {
                lower
            } else {
                '_'
            }
        })
        .collect()
}

/// The icon URI for `server_name`, or none when no server matches or two servers
/// normalize to the same key.
pub fn uri_for<'a>(
    servers: &[(&str, &str)],
    icons: &'a BTreeMap<String, Option<String>>,
    server_name: &str,
) -> Option<&'a str> {
    let key = normalize(server_name);
    let mut found: Option<&str> = None;
    for (id, name) in servers {
        if normalize(name) != key {
            continue;
        }
        if found.is_some() {
            return None;
        }
        found = Some(*id);
    }
    let id = found?;
    icons.get(id).and_then(|uri| uri.as_deref())
}

fn catalog_name(server: &Object) -> Option<&str> {
    server
        .get("catalog")
        .and_then(|c| c.get("name"))
        .and_then(Value::as_str)
        .filter(|n| !n.is_empty())
}

/// The body of `POST /mcp-servers/icons`. Headers, env and tokens are not fields of it.
pub fn request_body(servers: &[Object], info: &BTreeMap<String, Value>, dark: bool) -> Value {
    let servers: Vec<Value> = servers
        .iter()
        .filter_map(|server| {
            let id = server
                .get("id")
                .and_then(Value::as_str)
                .filter(|id| !id.is_empty())?;
            let mut query = json!({ "id": id });
            if let Some(kind) = server.get("type").and_then(Value::as_str) {
                query["type"] = json!(kind);
            }
            if let Some(url) = server.get("url").and_then(Value::as_str) {
                query["url"] = json!(url);
            }
            if let Some(name) = catalog_name(server) {
                query["catalogName"] = json!(name);
            }
            if let Some(info) = info.get(id) {
                query["serverInfo"] = info.clone();
            }
            Some(query)
        })
        .collect();
    json!({
        "servers": servers,
        "theme": if dark { "dark" } else { "light" },
    })
}

fn fingerprint(servers: &[Object], info: &BTreeMap<String, Value>, dark: bool) -> String {
    let mut parts: Vec<String> = servers
        .iter()
        .filter_map(|server| {
            let id = server.get("id").and_then(Value::as_str)?;
            Some(format!(
                "{id}|{}|{}|{}|{}",
                server.get("type").and_then(Value::as_str).unwrap_or(""),
                server.get("url").and_then(Value::as_str).unwrap_or(""),
                catalog_name(server).unwrap_or(""),
                info.get(id).map(|v| v.to_string()).unwrap_or_default(),
            ))
        })
        .collect();
    parts.sort();
    format!("{}:{dark}", parts.join("\n"))
}

/// Icons from a route `data` object. `None` when the body is not that object.
pub fn parsed(data: &Value) -> Option<BTreeMap<String, Option<String>>> {
    let icons = data.get("icons")?.as_object()?;
    let mut out = BTreeMap::new();
    for (id, icon) in icons {
        let uri = match icon {
            Value::Null => None,
            Value::Object(icon) => icon
                .get("dataUri")
                .and_then(Value::as_str)
                .map(str::to_owned),
            _ => None,
        };
        out.insert(id.clone(), uri);
    }
    Some(out)
}

impl Icons {
    pub(crate) fn uri(&self, id: &str) -> Option<&str> {
        self.by_id.get(id).and_then(|uri| uri.as_deref())
    }

    /// True when this list is not the one in flight or already stored, and a
    /// previous failure of the same list has waited out its retry.
    fn due(&self, next: &str, now: f64) -> bool {
        if next == self.fingerprint {
            return false;
        }
        !(next == self.failed && now < self.retry_at)
    }

    /// Drop the in-flight mark so a later poll asks again, after `RETRY_AFTER`.
    fn note_failure(&mut self, asked: &str, now: f64) {
        if asked != self.fingerprint {
            return;
        }
        self.fingerprint.clear();
        self.failed = asked.to_owned();
        self.retry_at = now + RETRY_AFTER;
    }

    /// When a failed ask may run again. `None` once it has succeeded or not started.
    fn next_retry(&self) -> Option<f64> {
        if self.failed.is_empty() {
            None
        } else {
            Some(self.retry_at)
        }
    }
}

impl State {
    /// The time a failed icon ask should run again, so an idle window still retries.
    pub(crate) fn next_icon_retry(&self) -> Option<f64> {
        self.mcp_icons.next_retry()
    }

    /// A ready picture for `id`, when the host resolved one.
    pub(crate) fn mcp_icon_image(&self, id: &str) -> Option<Image> {
        let uri = self.mcp_icons.by_id.get(id)?.as_deref()?;
        let image = self.chat.images.as_ref()?.get(uri)?;
        (image.is_ready() && image.error().is_none()).then_some(image)
    }

    /// Asks the host for icons when the server list, probe info or theme changes.
    pub(crate) fn mcp_icons_tick(&mut self) {
        if self.host.is_none() || !self.chat.acp.mcp_servers_loaded {
            return;
        }
        let next = fingerprint(
            &self.chat.acp.mcp_servers,
            &self.chat.acp.mcp_server_info,
            self.dark,
        );
        if !self.mcp_icons.due(&next, self.now) {
            return;
        }
        self.mcp_icons.fingerprint = next.clone();
        self.mcp_icons.failed.clear();
        if self.chat.acp.mcp_servers.is_empty() {
            self.mcp_icons.by_id.clear();
            return;
        }
        let body = request_body(
            &self.chat.acp.mcp_servers,
            &self.chat.acp.mcp_server_info,
            self.dark,
        );
        let count = body
            .get("servers")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        log::info!("[mcp_icons] resolving icons for {count} servers");
        let Some(host) = &mut self.host else { return };
        host.request(
            HttpRequest {
                method: Method::Post,
                path: "/mcp-servers/icons".to_owned(),
                body: Some(body),
                command_id: None,
            },
            Fetch::McpIcons(next),
        );
    }

    pub(crate) fn mcp_icons_fetched(
        &mut self,
        fingerprint: String,
        result: Result<Value, HttpError>,
    ) {
        if fingerprint != self.mcp_icons.fingerprint {
            return;
        }
        let data = match result {
            Ok(data) => data,
            Err(error) => {
                log::warn!("[mcp_icons] icon resolve failed: {error}");
                self.mcp_icons.note_failure(&fingerprint, self.now);
                return;
            }
        };
        let Some(icons) = parsed(&data) else {
            log::warn!("[mcp_icons] icon resolve had an unreadable body");
            self.mcp_icons.note_failure(&fingerprint, self.now);
            return;
        };
        self.mcp_icons.failed.clear();
        self.mcp_icons.retry_at = 0.0;
        let found = icons.values().filter(|uri| uri.is_some()).count();
        log::info!("[mcp_icons] resolved {found} of {} servers", icons.len());
        self.mcp_icons.by_id = icons;
    }
}

#[cfg(test)]
#[path = "mcp_icons_tests.rs"]
mod tests;
