//! Persistent per-host offline chat cache for Rune (Finding 3).
//!
//! - On web (`wasm32`), reads and writes the shared `troupe-remote-v1` IndexedDB `chats` store
//!   via `globalThis.TROUPE_CHAT_CACHE`, using the same `SessionPayload` JSON shape as React's
//!   `src/renderer/lib/offline-chat-cache.ts` so either client can hydrate chats cached by the other.
//! - On native desktop, stores per-host snapshots atomically with owner-only (`0600`/`0700`) files
//!   under `<data_dir>/remote/chat-cache/`.

use std::sync::Arc;

use model::acp::types::{ChatMessage, Object, Session, SessionStatus};
use model::chats::{Chat, UNTITLED_HOST_TITLE};
use serde::{Deserialize, Serialize};

use crate::State;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CachedChatMetadata {
    pub session_id: String,
    #[serde(default)]
    pub agent_id: String,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub created_at: f64,
    #[serde(default)]
    pub last_activity_at: f64,
    #[serde(default)]
    pub kind: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CachedChatPayload {
    pub metadata: CachedChatMetadata,
    #[serde(default)]
    pub messages: Vec<ChatMessage>,
    #[serde(default)]
    pub tool_calls: Vec<Object>,
}

pub trait ChatCacheStore: Send + Sync {
    fn get_json(&self, host_id: &str, chat_id: &str) -> Option<String>;
    fn put_json(&self, host_id: &str, chat_id: &str, payload_json: &str) -> Result<(), String>;
}

#[cfg(target_arch = "wasm32")]
pub struct BrowserChatCacheStore;

#[cfg(target_arch = "wasm32")]
impl BrowserChatCacheStore {
    fn bridge_obj() -> Option<wasm_bindgen::JsValue> {
        js_sys::Reflect::get(&js_sys::global(), &wasm_bindgen::JsValue::from_str("TROUPE_CHAT_CACHE"))
            .ok()
            .filter(|v| !v.is_undefined() && !v.is_null())
    }
}

#[cfg(target_arch = "wasm32")]
impl ChatCacheStore for BrowserChatCacheStore {
    fn get_json(&self, host_id: &str, chat_id: &str) -> Option<String> {
        use wasm_bindgen::{JsCast, JsValue};
        let obj = Self::bridge_obj()?;
        let func = js_sys::Reflect::get(&obj, &JsValue::from_str("getJson"))
            .ok()?
            .dyn_into::<js_sys::Function>()
            .ok()?;
        func.call2(&obj, &JsValue::from_str(host_id), &JsValue::from_str(chat_id))
            .ok()?
            .as_string()
    }

    fn put_json(&self, host_id: &str, chat_id: &str, payload_json: &str) -> Result<(), String> {
        use wasm_bindgen::{JsCast, JsValue};
        let Some(obj) = Self::bridge_obj() else {
            return Ok(());
        };
        let func = js_sys::Reflect::get(&obj, &JsValue::from_str("put"))
            .ok()
            .and_then(|v| v.dyn_into::<js_sys::Function>().ok())
            .ok_or_else(|| "TROUPE_CHAT_CACHE.put is unavailable".to_owned())?;
        func.call3(
            &obj,
            &JsValue::from_str(host_id),
            &JsValue::from_str(chat_id),
            &JsValue::from_str(payload_json),
        )
        .map_err(|_| "TROUPE_CHAT_CACHE.put failed".to_owned())?;
        Ok(())
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub struct NativeChatCacheStore {
    override_dir: Option<std::path::PathBuf>,
}

#[cfg(not(target_arch = "wasm32"))]
impl NativeChatCacheStore {
    pub fn default_dir() -> Self {
        Self { override_dir: None }
    }

    #[cfg(test)]
    pub fn for_dir(dir: std::path::PathBuf) -> Self {
        Self { override_dir: Some(dir) }
    }

    fn entry_path(&self, host_id: &str, chat_id: &str) -> Option<std::path::PathBuf> {
        if host_id.is_empty() || chat_id.is_empty() {
            return None;
        }
        let base = self.override_dir.clone().or_else(crate::remote_hosts::chat_cache_dir)?;
        Some(
            base.join(crate::push_storage::encode_uri_component(host_id))
                .join(format!("{}.json", crate::push_storage::encode_uri_component(chat_id))),
        )
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl ChatCacheStore for NativeChatCacheStore {
    fn get_json(&self, host_id: &str, chat_id: &str) -> Option<String> {
        let path = self.entry_path(host_id, chat_id)?;
        std::fs::read_to_string(path).ok()
    }

    fn put_json(&self, host_id: &str, chat_id: &str, payload_json: &str) -> Result<(), String> {
        let Some(path) = self.entry_path(host_id, chat_id) else {
            return Ok(());
        };
        crate::push_storage::write_atomic_private(&path, payload_json.as_bytes())
    }
}

pub fn default_chat_cache() -> Arc<dyn ChatCacheStore> {
    #[cfg(target_arch = "wasm32")]
    {
        Arc::new(BrowserChatCacheStore)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        Arc::new(NativeChatCacheStore::default_dir())
    }
}

impl State {
    /// Persist a session snapshot to the per-host offline chat cache when `Effect::PersistSession` fires.
    pub(crate) fn persist_offline_cached_chat(&self, session_id: &str) {
        let Some(host_id) = self.current_host_id() else {
            return;
        };
        let Some(session) = self.chat.acp.sessions.get(session_id) else {
            return;
        };
        let listed = self.chats.get(session_id);
        let project_id = listed
            .and_then(|c| c.project_id.clone())
            .or_else(|| session.rest.get("projectId").and_then(|v| v.as_str()).map(str::to_owned));
        let now = crate::ids::now_ms();
        let payload = CachedChatPayload {
            metadata: CachedChatMetadata {
                session_id: session.id.clone(),
                agent_id: session.agent_id.clone(),
                project_id,
                title: session
                    .title
                    .clone()
                    .or_else(|| listed.and_then(|c| c.named_title()).map(str::to_owned)),
                cwd: listed.and_then(|c| c.cwd.clone()),
                created_at: listed.map_or(now, |c| c.created_at),
                last_activity_at: now,
                kind: listed.and_then(|c| c.kind.clone()),
            },
            messages: self.chat.acp.messages.get(session_id).cloned().unwrap_or_default(),
            tool_calls: self.chat.acp.tool_calls.get(session_id).cloned().unwrap_or_default(),
        };
        let Ok(json) = serde_json::to_string(&payload) else {
            return;
        };
        if let Err(err) = self.push.chat_cache.put_json(&host_id, session_id, &json) {
            log::warn!("[push] could not persist offline chat snapshot: {err}");
        }
    }

    /// Hydrate one persisted offline chat for `(host_id, chat_id)` into memory so a cold offline
    /// deep link can open and render the cached conversation without a live host connection.
    pub(crate) fn hydrate_offline_cached_chat(&mut self, host_id: &str, chat_id: &str) -> bool {
        let Some(raw) = self.push.chat_cache.get_json(host_id, chat_id) else {
            return false;
        };
        let Ok(payload) = serde_json::from_str::<CachedChatPayload>(&raw) else {
            log::warn!("[push] ignoring unreadable offline cached chat snapshot");
            return false;
        };
        if !payload.metadata.session_id.is_empty() && payload.metadata.session_id != chat_id {
            return false;
        }
        let mut rest = Object::new();
        if let Some(project_id) = payload.metadata.project_id.as_ref() {
            rest.insert("projectId".into(), serde_json::Value::String(project_id.clone()));
        }
        let session = Session {
            id: chat_id.to_owned(),
            agent_id: if payload.metadata.agent_id.is_empty() {
                "cached".to_owned()
            } else {
                payload.metadata.agent_id.clone()
            },
            status: SessionStatus::Closed,
            title: payload.metadata.title.clone(),
            active_turn: false,
            open_turn_id: None,
            agent_working: Some(false),
            replaying: None,
            opencode_notice: None,
            last_error: None,
            last_error_code: None,
            last_error_data: None,
            background_commands: None,
            rest,
        };
        self.chat.acp.sessions.entry(chat_id.to_owned()).or_insert(session);
        if !payload.messages.is_empty() {
            self.chat.acp.messages.entry(chat_id.to_owned()).or_insert(payload.messages);
        }
        if !payload.tool_calls.is_empty() {
            self.chat.acp.tool_calls.entry(chat_id.to_owned()).or_insert(payload.tool_calls);
        }
        if self.chats.get(chat_id).is_none() {
            self.chats.list.push(Chat {
                session_id: chat_id.to_owned(),
                project_id: payload.metadata.project_id,
                title: payload
                    .metadata
                    .title
                    .filter(|t| !t.trim().is_empty())
                    .unwrap_or_else(|| UNTITLED_HOST_TITLE.to_owned()),
                last_activity_at: payload.metadata.last_activity_at,
                cwd: payload.metadata.cwd,
                created_at: payload.metadata.created_at,
                kind: payload.metadata.kind,
                discovered: false,
                model_name: None,
                model_id: None,
                worktree_path: None,
                worktree_branch: None,
                started_by: None,
            });
        }
        self.chats.is_loaded = true;
        true
    }
}
