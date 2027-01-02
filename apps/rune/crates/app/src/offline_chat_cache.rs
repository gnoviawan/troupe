//! Persistent per-host offline chat cache for Rune (Finding 3).
//!
//! - On web (`wasm32`), reads and writes the shared `troupe-remote-v1` IndexedDB `chats` store
//!   via `globalThis.TROUPE_OFFLINE_CHATS`, using the same `SessionPayload` JSON shape as React's
//!   `src/renderer/lib/offline-chat-cache.ts` so either client can hydrate chats cached by the other.
//! - On native desktop, stores per-host snapshots atomically with owner-only (`0600`/`0700`) files
//!   under `<data_dir>/remote/chat-cache/`.

use std::sync::Arc;

use model::acp::types::{ChatMessage, Object, Session, SessionStatus};
use model::chats::{Chat, UNTITLED_HOST_TITLE};
use serde::{Deserialize, Serialize};

use crate::State;

fn default_closed_status() -> String {
    "closed".to_owned()
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CachedChatMetadata {
    /// Matches React `SessionIndexEntry.id`; also accepts legacy `sessionId` on read.
    #[serde(alias = "sessionId")]
    pub id: String,
    #[serde(default)]
    pub agent_id: String,
    #[serde(default)]
    pub project_id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub cwd: String,
    #[serde(default)]
    pub created_at: f64,
    #[serde(default)]
    pub last_activity_at: f64,
    #[serde(default)]
    pub message_count: usize,
    #[serde(default = "default_closed_status")]
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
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
    fn remove(&self, host_id: &str, chat_id: &str) -> Result<(), String>;
    /// Remove every cached chat for `host_id` (saved-host removal). The wasm
    /// removal flow awaits `TROUPE_OFFLINE_CHATS.deleteHost` directly so the
    /// bridge write is durable, so the default here is a no-op.
    fn delete_host(&self, _host_id: &str) -> Result<(), String> {
        Ok(())
    }
}

#[cfg(target_arch = "wasm32")]
pub struct BrowserChatCacheStore;

#[cfg(target_arch = "wasm32")]
impl BrowserChatCacheStore {
    fn bridge_obj() -> Option<wasm_bindgen::JsValue> {
        js_sys::Reflect::get(&js_sys::global(), &wasm_bindgen::JsValue::from_str("TROUPE_OFFLINE_CHATS"))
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
            .ok_or_else(|| "TROUPE_OFFLINE_CHATS.put is unavailable".to_owned())?;
        let accepted = func
            .call3(
                &obj,
                &JsValue::from_str(host_id),
                &JsValue::from_str(chat_id),
                &JsValue::from_str(payload_json),
            )
            .map_err(|_| "TROUPE_OFFLINE_CHATS.put failed".to_owned())?
            .as_bool()
            .unwrap_or(false);
        if !accepted {
            return Err("TROUPE_OFFLINE_CHATS.put rejected snapshot (over byte budget)".to_owned());
        }
        Ok(())
    }

    fn remove(&self, host_id: &str, chat_id: &str) -> Result<(), String> {
        use wasm_bindgen::{JsCast, JsValue};
        let Some(obj) = Self::bridge_obj() else {
            return Ok(());
        };
        let func = js_sys::Reflect::get(&obj, &JsValue::from_str("remove"))
            .ok()
            .and_then(|v| v.dyn_into::<js_sys::Function>().ok())
            .ok_or_else(|| "TROUPE_OFFLINE_CHATS.remove is unavailable".to_owned())?;
        func.call2(&obj, &JsValue::from_str(host_id), &JsValue::from_str(chat_id))
            .map_err(|_| "TROUPE_OFFLINE_CHATS.remove failed".to_owned())?;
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

    /// Percent-encoded path component for `id`, refusing ids that would escape
    /// or land on the cache base dir itself: `encode_uri_component` leaves `.`
    /// unescaped, so `.`/`..` (and the empty component) must be rejected before
    /// any join or removal.
    fn path_component(id: &str) -> Result<String, String> {
        let encoded = crate::push_storage::encode_uri_component(id);
        if encoded.is_empty() || encoded == "." || encoded == ".." {
            return Err("refusing unsafe chat cache path component".to_owned());
        }
        Ok(encoded)
    }

    fn entry_path(&self, host_id: &str, chat_id: &str) -> Result<Option<std::path::PathBuf>, String> {
        let host = Self::path_component(host_id)?;
        let chat = Self::path_component(chat_id)?;
        let Some(base) = self.override_dir.clone().or_else(crate::remote_hosts::chat_cache_dir) else {
            return Ok(None);
        };
        Ok(Some(base.join(host).join(format!("{chat}.json"))))
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl ChatCacheStore for NativeChatCacheStore {
    fn get_json(&self, host_id: &str, chat_id: &str) -> Option<String> {
        let path = self.entry_path(host_id, chat_id).ok()??;
        std::fs::read_to_string(path).ok()
    }

    fn put_json(&self, host_id: &str, chat_id: &str, payload_json: &str) -> Result<(), String> {
        let Some(path) = self.entry_path(host_id, chat_id)? else {
            return Ok(());
        };
        crate::push_storage::write_atomic_private(&path, payload_json.as_bytes())
    }

    fn remove(&self, host_id: &str, chat_id: &str) -> Result<(), String> {
        let Some(path) = self.entry_path(host_id, chat_id)? else {
            return Ok(());
        };
        match std::fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(err.to_string()),
        }
    }

    fn delete_host(&self, host_id: &str) -> Result<(), String> {
        let encoded = Self::path_component(host_id)?;
        let Some(base) = self
            .override_dir
            .clone()
            .or_else(crate::remote_hosts::chat_cache_dir)
        else {
            return Ok(());
        };
        let dir = base.join(encoded);
        // Remove only a direct child of the cache base dir, never the base or a
        // sibling of it.
        if dir.parent() != Some(base.as_path()) {
            return Err(format!(
                "refusing to delete outside the chat cache dir for id {host_id:?}"
            ));
        }
        match std::fs::symlink_metadata(&dir) {
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(err.to_string()),
            Ok(meta) if meta.is_dir() && !meta.file_type().is_symlink() => {
                std::fs::remove_dir_all(&dir).map_err(|err| err.to_string())
            }
            Ok(_) => std::fs::remove_file(&dir).map_err(|err| err.to_string()),
        }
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
    /// Whether `session_id` is a crew member's chat. Its row in the chat list says so; before
    /// the first list, `opened` does: the `crew` field the host sent when the chat was opened.
    pub(crate) fn belongs_to_crew(&self, session_id: &str, opened: Option<&serde_json::Value>) -> bool {
        match self.session.chats.get(session_id) {
            Some(listed) => listed.is_crew(),
            None => opened.and_then(serde_json::Value::as_bool).unwrap_or(false),
        }
    }

    /// Persist a session snapshot to the per-host offline chat cache when `Effect::PersistSession`
    /// fires. A crew member's chat is not saved, as in [`Self::cache_listed_chats`].
    pub(crate) fn persist_offline_cached_chat(&self, session_id: &str) {
        let Some(host_id) = self.current_host_id() else {
            return;
        };
        let Some(session) = self.session.chat.acp.sessions.get(session_id) else {
            return;
        };
        let listed = self.session.chats.get(session_id);
        if self.belongs_to_crew(session_id, session.rest.get("crew")) {
            return;
        }
        let project_id = listed
            .and_then(|c| c.project_id.clone())
            .or_else(|| session.rest.get("projectId").and_then(|v| v.as_str()).map(str::to_owned))
            .unwrap_or_default();
        let title = session
            .title
            .clone()
            .or_else(|| listed.and_then(|c| c.named_title()).map(str::to_owned))
            .unwrap_or_else(|| UNTITLED_HOST_TITLE.to_owned());
        let messages = self.session.chat.acp.messages.get(session_id).cloned().unwrap_or_default();
        let now = crate::ids::now_ms();
        let payload = CachedChatPayload {
            metadata: CachedChatMetadata {
                id: session.id.clone(),
                agent_id: session.agent_id.clone(),
                project_id,
                title,
                cwd: listed.and_then(|c| c.cwd.clone()).unwrap_or_default(),
                created_at: listed.map_or(now, |c| c.created_at),
                last_activity_at: now,
                message_count: messages.len(),
                status: default_closed_status(),
                kind: listed.and_then(|c| c.kind.clone()),
            },
            messages,
            tool_calls: model::acp::tool_extras::without_images(self.session.chat.acp.tool_calls.get(session_id).cloned().unwrap_or_default()),
        };
        let Ok(json) = serde_json::to_string(&payload) else {
            return;
        };
        if let Err(err) = self.push.chat_cache.put_json(&host_id, session_id, &json) {
            log::warn!("[push] could not persist offline chat snapshot: {err}");
        }
    }

    /// Delete any persisted offline chat snapshot for `session_id` after confirmed deletion.
    pub(crate) fn remove_offline_cached_chat(&self, session_id: &str) {
        let Some(host_id) = self.current_host_id() else {
            return;
        };
        if let Err(err) = self.push.chat_cache.remove(&host_id, session_id) {
            log::warn!("[push] could not remove deleted chat snapshot: {err}");
        }
    }

    /// Drop every offline copy of `chat_ids` of `host_id`: the listed ones and the snapshots. A
    /// listed one stays in memory until both left the disk, so the next chat list tries again
    /// what failed.
    pub(crate) fn forget_offline_chats(&mut self, host_id: &str, chat_ids: &[String]) {
        let listed: Vec<&String> =
            chat_ids.iter().filter(|id| self.offline_chats.has_chat(host_id, id)).collect();
        // On web both copies are one stored row, so there is nothing to delete unless it was listed.
        let snapshots: Vec<&String> =
            if cfg!(target_arch = "wasm32") { listed.clone() } else { chat_ids.iter().collect() };
        let mut gone = listed.clone();
        for chat_id in snapshots {
            if let Err(err) = self.push.chat_cache.remove(host_id, chat_id) {
                log::warn!("[push] could not remove a chat snapshot yet: {err}");
                gone.retain(|id| *id != chat_id);
            }
        }
        // Reads the whole file, so once for all, and only for chats that are in it.
        #[cfg(not(target_arch = "wasm32"))]
        if !listed.is_empty()
            && let Err(err) = crate::remote_hosts::try_delete_offline_chats(host_id, &listed)
        {
            log::warn!("[remote] could not remove offline copies yet: {err}");
            return;
        }
        for chat_id in gone {
            self.offline_chats.delete_chat(host_id, chat_id);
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
        if payload.metadata.id != chat_id {
            return false;
        }
        let project_id = (!payload.metadata.project_id.trim().is_empty())
            .then_some(payload.metadata.project_id);
        let title_opt = (!payload.metadata.title.trim().is_empty()).then_some(payload.metadata.title);
        let cwd_opt = (!payload.metadata.cwd.trim().is_empty()).then_some(payload.metadata.cwd);
        let mut rest = Object::new();
        if let Some(pid) = project_id.as_ref() {
            rest.insert("projectId".into(), serde_json::Value::String(pid.clone()));
        }
        let session = Session {
            id: chat_id.to_owned(),
            agent_id: if payload.metadata.agent_id.is_empty() {
                "cached".to_owned()
            } else {
                payload.metadata.agent_id.clone()
            },
            status: SessionStatus::Closed,
            title: title_opt.clone(),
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
        self.session.chat.acp.sessions.entry(chat_id.to_owned()).or_insert(session);
        if !payload.messages.is_empty() {
            self.session.chat.acp.messages.entry(chat_id.to_owned()).or_insert(payload.messages);
        }
        if !payload.tool_calls.is_empty() {
            self.session.chat.acp.tool_calls.entry(chat_id.to_owned()).or_insert(payload.tool_calls);
        }
        if self.session.chats.get(chat_id).is_none() {
            self.session.chats.list_mut().push(Chat {
                session_id: chat_id.to_owned(),
                project_id,
                title: title_opt.unwrap_or_else(|| UNTITLED_HOST_TITLE.to_owned()),
                last_activity_at: payload.metadata.last_activity_at,
                cwd: cwd_opt,
                created_at: payload.metadata.created_at,
                kind: payload.metadata.kind,
                discovered: false,
                model_name: None,
                model_id: None,
                worktree_path: None,
                worktree_branch: None,
                started_by: None,
                continued_from: None,
                title_source: None,
                absorbed: Vec::new(),
            });
        }
        self.session.chats.is_loaded = true;
        self.session.chat.loaded.insert(chat_id.to_owned());
        true
    }
}
