//! Per-host offline chat cache, connect-URL validation, and host switcher copy constants.
//!
//! Mirrors React's `host-management.ts` and `offline-chat-cache.ts` host isolation:
//! each saved host's cached chats live under its own host id so colliding chat ids
//! never overwrite each other and removing one host never touches another host's cache.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::Url;

pub const LOCAL_HOST_ID: &str = "local";
pub const LOCAL_HOST_LABEL: &str = "This computer";
pub const OFFLINE_SAVED_CHATS_LABEL: &str = "Offline - showing saved chats";
/// Shared 50 MiB offline chat cache budget matching React's `OFFLINE_CHAT_BYTE_BUDGET`.
pub const OFFLINE_CHAT_BYTE_BUDGET: usize = 50 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CachedMessageRole {
    User,
    Assistant,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CachedChatMessage {
    pub role: CachedMessageRole,
    pub content: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OfflineCachedChat {
    pub chat_id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<u64>,
    #[serde(default)]
    pub preview: String,
    #[serde(default)]
    pub messages: Vec<CachedChatMessage>,
}

/// Per-host cached chats for offline reading. Pure state; the app persists it.
/// Enforces a total byte budget across all hosts with LRU eviction matching React.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OfflineChatCache {
    #[serde(default)]
    hosts: BTreeMap<String, BTreeMap<String, OfflineCachedChat>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    accessed: BTreeMap<String, BTreeMap<String, u64>>,
    #[serde(skip)]
    clock: u64,
    #[serde(skip)]
    budget: usize,
}

impl Default for OfflineChatCache {
    fn default() -> Self {
        Self {
            hosts: BTreeMap::new(),
            accessed: BTreeMap::new(),
            clock: 0,
            budget: OFFLINE_CHAT_BYTE_BUDGET,
        }
    }
}

fn chat_encoded_bytes(chat: &OfflineCachedChat) -> usize {
    serde_json::to_vec(chat).map_or(usize::MAX, |bytes| bytes.len())
}

impl OfflineChatCache {
    #[must_use]
    pub fn with_budget(budget: usize) -> Self {
        Self {
            budget,
            ..Self::default()
        }
    }

    #[must_use]
    pub fn budget(&self) -> usize {
        if self.budget == 0 {
            OFFLINE_CHAT_BYTE_BUDGET
        } else {
            self.budget
        }
    }

    #[must_use]
    pub fn total_bytes(&self) -> usize {
        self.hosts
            .values()
            .flat_map(|chats| chats.values())
            .map(chat_encoded_bytes)
            .fold(0usize, usize::saturating_add)
    }

    fn next_tick(&mut self, hint: Option<u64>) -> u64 {
        let max_recorded = self
            .accessed
            .values()
            .flat_map(|chats| chats.values())
            .copied()
            .max()
            .unwrap_or(0);
        let floor = self.clock.max(max_recorded);
        self.clock = floor.max(hint.unwrap_or(0)).saturating_add(1);
        self.clock
    }

    fn record_access(&mut self, host_id: &str, chat_id: &str, tick: u64) {
        self.accessed
            .entry(host_id.to_owned())
            .or_default()
            .insert(chat_id.to_owned(), tick);
    }

    fn evict_to_budget(&mut self, keep_host: &str, keep_chat: &str) {
        let budget = self.budget();
        let mut entries: Vec<(u64, String, String, usize)> = Vec::new();
        let mut total = 0usize;
        for (host_id, chats) in &self.hosts {
            let host_ticks = self.accessed.get(host_id);
            for (chat_id, chat) in chats {
                let bytes = chat_encoded_bytes(chat);
                total = total.saturating_add(bytes);
                if host_id == keep_host && chat_id == keep_chat {
                    continue;
                }
                let tick = host_ticks
                    .and_then(|map| map.get(chat_id))
                    .copied()
                    .unwrap_or_else(|| chat.updated_at.unwrap_or(0));
                entries.push((tick, host_id.clone(), chat_id.clone(), bytes));
            }
        }
        if total <= budget {
            return;
        }
        entries.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)).then_with(|| a.2.cmp(&b.2)));
        for (_, host_id, chat_id, bytes) in entries {
            if total <= budget {
                break;
            }
            self.delete_chat(&host_id, &chat_id);
            total = total.saturating_sub(bytes);
        }
    }

    /// Insert or update a cached chat under `host_id`. Local host chats are not stored here.
    /// Entries larger than the total byte budget are skipped. Evicts least-recently-used
    /// entries across hosts to stay within the budget. Returns `true` when the cache changed.
    pub fn upsert(&mut self, host_id: &str, chat: OfflineCachedChat) -> bool {
        if host_id.is_empty() || host_id == LOCAL_HOST_ID || chat.chat_id.is_empty() {
            return false;
        }
        let chat_id = chat.chat_id.clone();
        let merged = if let Some(existing) = self.hosts.get(host_id).and_then(|h| h.get(&chat_id)) {
            let mut next = existing.clone();
            if !chat.title.is_empty() {
                next.title = chat.title;
            }
            if chat.updated_at.is_some() {
                next.updated_at = chat.updated_at;
            }
            if !chat.messages.is_empty() {
                next.preview = chat.preview;
                next.messages = chat.messages;
            } else if !chat.preview.is_empty() {
                next.preview = chat.preview;
            }
            if next == *existing {
                return false;
            }
            next
        } else {
            chat
        };

        if chat_encoded_bytes(&merged) > self.budget() {
            return false;
        }
        let tick = self.next_tick(merged.updated_at);
        self.hosts
            .entry(host_id.to_owned())
            .or_default()
            .insert(chat_id.clone(), merged);
        self.record_access(host_id, &chat_id, tick);
        self.evict_to_budget(host_id, &chat_id);
        true
    }

    /// Mark an existing cached chat as recently accessed so LRU keeps it warm.
    pub fn touch(&mut self, host_id: &str, chat_id: &str) -> bool {
        if self.hosts.get(host_id).and_then(|h| h.get(chat_id)).is_none() {
            return false;
        }
        let tick = self.next_tick(None);
        self.record_access(host_id, chat_id, tick);
        true
    }

    /// Cached chats for `host_id`, newest `updated_at` first (ties broken by `chat_id`).
    #[must_use]
    pub fn list_host(&self, host_id: &str) -> Vec<OfflineCachedChat> {
        self.host_chats(host_id).into_iter().cloned().collect()
    }

    /// The same chats as `list_host`, in the same order, borrowed rather than cloned.
    #[must_use]
    pub fn host_chats(&self, host_id: &str) -> Vec<&OfflineCachedChat> {
        if host_id.is_empty() || host_id == LOCAL_HOST_ID {
            return Vec::new();
        }
        let Some(chats) = self.hosts.get(host_id) else {
            return Vec::new();
        };
        let mut out: Vec<&OfflineCachedChat> = chats.values().collect();
        out.sort_by(|a, b| {
            b.updated_at
                .unwrap_or(0)
                .cmp(&a.updated_at.unwrap_or(0))
                .then_with(|| a.chat_id.cmp(&b.chat_id))
        });
        out
    }

    #[must_use]
    pub fn get_chat(&self, host_id: &str, chat_id: &str) -> Option<OfflineCachedChat> {
        self.hosts.get(host_id)?.get(chat_id).cloned()
    }

    /// Whether one chat of `host_id` is cached. Does not count as a read.
    pub fn has_chat(&self, host_id: &str, chat_id: &str) -> bool {
        self.hosts.get(host_id).is_some_and(|chats| chats.contains_key(chat_id))
    }

    /// Delete one cached chat of `host_id`. Returns `true` when it was cached.
    pub fn delete_chat(&mut self, host_id: &str, chat_id: &str) -> bool {
        let mut deleted = false;
        if let Some(chats) = self.hosts.get_mut(host_id) {
            deleted = chats.remove(chat_id).is_some();
            if chats.is_empty() {
                self.hosts.remove(host_id);
            }
        }
        if let Some(ticks) = self.accessed.get_mut(host_id) {
            ticks.remove(chat_id);
            if ticks.is_empty() {
                self.accessed.remove(host_id);
            }
        }
        deleted
    }

    /// Delete every cached chat belonging to `host_id`, leaving other hosts untouched.
    pub fn delete_host(&mut self, host_id: &str) -> bool {
        if host_id.is_empty() || host_id == LOCAL_HOST_ID {
            return false;
        }
        self.accessed.remove(host_id);
        self.hosts.remove(host_id).is_some()
    }
}

/// Encode a cached chat summary into the React-compatible session payload JSON stored
/// in the shared `troupe-remote-v1` IndexedDB `chats` object store.
#[must_use]
pub fn offline_chat_payload_json(chat: &OfflineCachedChat) -> Value {
    let mut metadata = serde_json::Map::new();
    metadata.insert("title".to_owned(), Value::String(chat.title.clone()));
    if let Some(updated_at) = chat.updated_at {
        metadata.insert("lastActivityAt".to_owned(), Value::from(updated_at));
    }
    let messages: Vec<Value> = chat
        .messages
        .iter()
        .map(|msg| {
            let role = match msg.role {
                CachedMessageRole::User => "user",
                CachedMessageRole::Assistant => "agent",
            };
            serde_json::json!({
                "role": role,
                "blocks": [{ "type": "text", "text": msg.content }],
            })
        })
        .collect();
    serde_json::json!({
        "metadata": Value::Object(metadata),
        "messages": messages,
    })
}

/// One content block, matching React's `extractBlockText`: a non-blank `text`
/// wins for every block type; otherwise a `resource_link` contributes its name
/// and an embedded `resource` contributes its `text`.
fn extract_block_text(part: &Value) -> String {
    if let Some(text) = part
        .get("text")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return text.to_owned();
    }
    match part.get("type").and_then(Value::as_str) {
        Some("resource_link") => part.get("name").and_then(Value::as_str),
        Some("resource") => part
            .get("resource")
            .and_then(|resource| resource.get("text"))
            .and_then(Value::as_str),
        _ => None,
    }
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .unwrap_or_default()
    .to_owned()
}

fn extract_message_text(value: &Value) -> String {
    if let Some(text) = value.as_str() {
        return text.trim().to_owned();
    }
    let Some(parts) = value.as_array() else {
        return String::new();
    };
    parts
        .iter()
        .map(extract_block_text)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_owned()
}

/// Extract a read-only offline chat summary from a persisted session payload JSON value.
#[must_use]
pub fn extract_offline_chat(chat_id: &str, payload: &Value, accessed: u64) -> OfflineCachedChat {
    let metadata = payload.get("metadata");
    let raw_title = metadata
        .and_then(|m| m.get("title"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let updated_at = metadata
        .and_then(|m| m.get("lastActivityAt").or_else(|| m.get("updatedAt")))
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite() && *v >= 0.0)
        .map(|v| v as u64)
        .or(Some(accessed));
    let mut messages = Vec::new();
    if let Some(items) = payload.get("messages").and_then(Value::as_array) {
        for item in items {
            // Skip handoff boundary markers and internal 'thought' turns like React.
            if item.get("handoffBoundary").and_then(Value::as_bool) == Some(true) {
                continue;
            }
            let role = match item.get("role").and_then(Value::as_str) {
                Some("user") => CachedMessageRole::User,
                Some("agent" | "assistant") => CachedMessageRole::Assistant,
                _ => continue,
            };
            // `blocks` wins when it is an array; `content` is the legacy fallback.
            let Some(content) = item
                .get("blocks")
                .filter(|blocks| blocks.is_array())
                .or_else(|| item.get("content"))
                .map(extract_message_text)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            messages.push(CachedChatMessage { role, content });
        }
    }
    let preview = messages.last().map(|m| m.content.clone()).unwrap_or_default();
    OfflineCachedChat {
        chat_id: chat_id.to_owned(),
        title: raw_title.unwrap_or(chat_id).to_owned(),
        updated_at,
        preview,
        messages,
    }
}

/// Validate a pasted host or pairing URL before connecting to it (`parseConnectHostUrl`).
#[must_use]
pub fn parse_connect_host_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let parsed = Url::parse(trimmed).ok()?;
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return None;
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return None;
    }
    Some(parsed.as_str().to_owned())
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

fn civil_from_days(days_since_epoch: i64) -> (i64, usize, u32) {
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as usize;
    let year = if m <= 2 { y + 1 } else { y };
    (year, m, d)
}

/// Compact relative time matching React's `formatRelativeTimeFromMs`:
/// `"now"`, `"5m"`, `"3h"`, `"2d"`, `"5w"`, else `"Mon D, YYYY"`.
#[must_use]
pub fn format_relative_time_ms(ms: u64, now_ms: u64) -> String {
    let seconds = now_ms.saturating_sub(ms) / 1_000;
    if seconds < 60 {
        return "now".to_owned();
    }
    let minutes = seconds / 60;
    if minutes < 60 {
        return format!("{minutes}m");
    }
    let hours = minutes / 60;
    if hours < 24 {
        return format!("{hours}h");
    }
    let days = hours / 24;
    if days < 7 {
        return format!("{days}d");
    }
    let weeks = days / 7;
    if weeks < 8 {
        return format!("{weeks}w");
    }
    let (year, month, day) = civil_from_days((ms / 86_400_000) as i64);
    format!("{} {day}, {year}", MONTHS[month.clamp(1, 12) - 1])
}

#[cfg(test)]
#[path = "remote_cache_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "remote_cache_props_tests.rs"]
mod props_tests;
