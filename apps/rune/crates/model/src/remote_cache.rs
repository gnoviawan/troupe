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
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OfflineChatCache {
    #[serde(default)]
    hosts: BTreeMap<String, BTreeMap<String, OfflineCachedChat>>,
}

impl OfflineChatCache {
    /// Insert or update a cached chat under `host_id`. Local host chats are not stored here.
    /// Returns `true` when the cache actually changed.
    pub fn upsert(&mut self, host_id: &str, chat: OfflineCachedChat) -> bool {
        if host_id.is_empty() || host_id == LOCAL_HOST_ID || chat.chat_id.is_empty() {
            return false;
        }
        let entry = self.hosts.entry(host_id.to_owned()).or_default();
        if let Some(existing) = entry.get_mut(&chat.chat_id) {
            let before = existing.clone();
            if !chat.title.is_empty() {
                existing.title = chat.title;
            }
            if chat.updated_at.is_some() {
                existing.updated_at = chat.updated_at;
            }
            if !chat.messages.is_empty() {
                existing.preview = chat.preview;
                existing.messages = chat.messages;
            } else if !chat.preview.is_empty() {
                existing.preview = chat.preview;
            }
            return *existing != before;
        }
        entry.insert(chat.chat_id.clone(), chat);
        true
    }

    /// Cached chats for `host_id`, newest `updated_at` first (ties broken by `chat_id`).
    #[must_use]
    pub fn list_host(&self, host_id: &str) -> Vec<OfflineCachedChat> {
        if host_id.is_empty() || host_id == LOCAL_HOST_ID {
            return Vec::new();
        }
        let Some(chats) = self.hosts.get(host_id) else {
            return Vec::new();
        };
        let mut out: Vec<OfflineCachedChat> = chats.values().cloned().collect();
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

    /// Delete every cached chat belonging to `host_id`, leaving other hosts untouched.
    pub fn delete_host(&mut self, host_id: &str) -> bool {
        if host_id.is_empty() || host_id == LOCAL_HOST_ID {
            return false;
        }
        self.hosts.remove(host_id).is_some()
    }
}

fn extract_message_text(value: &Value) -> String {
    if let Some(text) = value.as_str() {
        return text.trim().to_owned();
    }
    let Some(parts) = value.as_array() else {
        return String::new();
    };
    let mut texts = Vec::new();
    for part in parts {
        let block_type = part.get("type").and_then(Value::as_str);
        if block_type.is_some_and(|kind| kind != "text") {
            continue;
        }
        if let Some(text) = part.get("text").and_then(Value::as_str) {
            texts.push(text);
        }
    }
    texts.join("\n").trim().to_owned()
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
            let role = match item.get("role").and_then(Value::as_str) {
                Some("user") => CachedMessageRole::User,
                Some("agent" | "assistant") => CachedMessageRole::Assistant,
                _ => continue,
            };
            let Some(content) = item
                .get("blocks")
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
