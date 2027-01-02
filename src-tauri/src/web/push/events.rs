//! Privacy-safe host events shared by every agent transport.

use std::path::PathBuf;
use std::sync::{Arc, OnceLock, Weak};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use troupe_protocol::ws::PushKind;

use crate::acp::events::{
    EVENT_PERMISSION_REQUEST, EVENT_PROMPT_COMPLETE, EVENT_QUESTION_REQUEST,
};
use crate::acp::provider_errors::ProviderErrorKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    TurnFinished,
    PermissionNeeded,
    QuestionWaiting,
    DevicePaired,
    /// An approved view-only device asks to make changes. The device's name
    /// rides in [`Event::chat_title`] (sanitized like a chat title).
    DeviceChangesRequested,
}

impl Kind {
    /// A device-trust notice: host-only (no chat), for full-control managers
    /// other than the device it is about.
    #[must_use]
    pub fn is_device_notice(self) -> bool {
        matches!(self, Kind::DevicePaired | Kind::DeviceChangesRequested)
    }
}

/// How a turn ended, the `end` of its push.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TurnEnd {
    Done,
    Failed,
    /// Failed because the provider's quota or session limit is used up.
    Limit,
}

impl TurnEnd {
    fn of(stop_reason: &str, payload: &serde_json::Value) -> Self {
        if !matches!(stop_reason, "error" | "timeout" | "crashed") {
            return Self::Done;
        }
        let code = payload.pointer("/error/providerCode").and_then(serde_json::Value::as_str);
        let limits = [ProviderErrorKind::QuotaExceeded, ProviderErrorKind::SessionLimit];
        if limits.iter().any(|limit| code == Some(limit.code())) {
            Self::Limit
        } else {
            Self::Failed
        }
    }
}

/// The approval-specific metadata a permission push needs. The option ids
/// are the immutable ids of the original request; push tokens bind to them so
/// an answer cannot be swapped for another choice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PermissionDetails {
    pub tool_title: Option<String>,
    pub allow_once: Option<String>,
    pub reject_once: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub id: String,
    pub host_id: Option<String>,
    pub state_dir: Option<PathBuf>,
    pub chat: Option<String>,
    pub chat_title: Option<String>,
    pub kind: Kind,
    pub created: u64,
    pub excluded_device: Option<String>,
    pub permission: Option<PermissionDetails>,
    /// Set on [`Kind::TurnFinished`] only.
    pub end: Option<TurnEnd>,
}

impl Event {
    /// The word a subscription asks for this push with.
    #[must_use]
    pub fn push_kind(&self) -> PushKind {
        match self.kind {
            Kind::TurnFinished => match self.end {
                Some(TurnEnd::Failed | TurnEnd::Limit) => PushKind::TurnFailed,
                Some(TurnEnd::Done) | None => PushKind::TurnFinished,
            },
            Kind::PermissionNeeded => PushKind::PermissionNeeded,
            Kind::QuestionWaiting => PushKind::QuestionWaiting,
            Kind::DevicePaired => PushKind::DevicePaired,
            Kind::DeviceChangesRequested => PushKind::DeviceChangesRequested,
        }
    }
}

pub trait Listener: Send + Sync {
    fn event(&self, event: Event);
    fn device_revoked(&self, _host_id: &str, _device_id: &str) {}
}

fn listeners() -> &'static Mutex<Vec<Weak<dyn Listener>>> {
    static LISTENERS: OnceLock<Mutex<Vec<Weak<dyn Listener>>>> = OnceLock::new();
    LISTENERS.get_or_init(Mutex::default)
}

pub fn register(listener: &Arc<dyn Listener>) {
    let mut all = listeners().lock();
    all.retain(|entry| entry.strong_count() > 0);
    all.push(Arc::downgrade(listener));
}

pub fn has_listeners() -> bool {
    let mut all = listeners().lock();
    all.retain(|entry| entry.strong_count() > 0);
    !all.is_empty()
}

/// Fast-path filter so streaming events (e.g. `acp:message_chunk`) never touch
/// persistence locks or allocate metadata.
#[must_use]
pub fn is_push_agent_event(name: &str) -> bool {
    matches!(
        name,
        EVENT_PROMPT_COMPLETE | EVENT_PERMISSION_REQUEST | EVENT_QUESTION_REQUEST
    )
}

pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(u64::MAX as u128) as u64
}

pub fn publish(event: Event) {
    let targets: Vec<Arc<dyn Listener>> = {
        let mut all = listeners().lock();
        all.retain(|entry| entry.strong_count() > 0);
        all.iter().filter_map(Weak::upgrade).collect()
    };
    for target in targets {
        target.event(event.clone());
    }
}

pub fn notify_device_revoked(host_id: &str, device_id: &str) {
    let targets: Vec<Arc<dyn Listener>> = {
        let mut all = listeners().lock();
        all.retain(|entry| entry.strong_count() > 0);
        all.iter().filter_map(Weak::upgrade).collect()
    };
    for target in targets {
        target.device_revoked(host_id, device_id);
    }
}

/// Convert a host ACP event into a privacy-safe push event, reusing the
/// correlation id (`turnId`, `requestId`, `questionId`) shared with local
/// chat notifications so push and local notifications dedupe on the same id.
pub fn agent_event(
    sid: Option<&str>,
    name: &str,
    payload: &serde_json::Value,
    chat_title: Option<String>,
) -> Option<Event> {
    agent_event_lazy(sid, name, payload, None, || chat_title)
}

fn agent_event_lazy(
    sid: Option<&str>,
    name: &str,
    payload: &serde_json::Value,
    state_dir: Option<PathBuf>,
    chat_title: impl FnOnce() -> Option<String>,
) -> Option<Event> {
    let (kind, key, end) = match name {
        EVENT_PROMPT_COMPLETE => {
            let stop_reason = payload.get("stopReason").and_then(|value| value.as_str())?;
            if stop_reason == "cancelled" || crate::acp::opencode_turn::is_hint(payload) {
                return None;
            }
            (Kind::TurnFinished, "turnId", Some(TurnEnd::of(stop_reason, payload)))
        }
        EVENT_PERMISSION_REQUEST => (Kind::PermissionNeeded, "requestId", None),
        EVENT_QUESTION_REQUEST => (Kind::QuestionWaiting, "questionId", None),
        _ => return None,
    };
    let id = payload
        .get(key)
        .and_then(|value| value.as_str())
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let chat = sid
        .or_else(|| payload.get("sessionId").and_then(|value| value.as_str()))
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let chat_title = chat_title().and_then(|title| super::payload::sanitize_title(&title));
    let permission = (kind == Kind::PermissionNeeded).then(|| {
        let option_id = |wanted: &str| {
            payload
                .get("options")
                .and_then(serde_json::Value::as_array)
                .into_iter()
                .flatten()
                .find(|option| option.get("kind").and_then(serde_json::Value::as_str) == Some(wanted))
                .and_then(|option| option.get("optionId"))
                .and_then(serde_json::Value::as_str)
                .filter(|id| !id.is_empty())
                .map(str::to_owned)
        };
        PermissionDetails {
            tool_title: payload
                .pointer("/toolCall/title")
                .and_then(serde_json::Value::as_str)
                .and_then(super::payload::sanitize_title),
            allow_once: option_id("allow_once"),
            reject_once: option_id("reject_once"),
        }
    });
    Some(Event {
        id,
        host_id: None,
        state_dir,
        chat,
        chat_title,
        kind,
        created: now(),
        excluded_device: None,
        permission,
        end,
    })
}

pub fn agent(
    sid: Option<&str>,
    name: &str,
    payload: &serde_json::Value,
    state_dir: Option<PathBuf>,
    chat_title: impl FnOnce() -> Option<String>,
) {
    if !is_push_agent_event(name) || !has_listeners() {
        return;
    }
    if let Some(event) = agent_event_lazy(sid, name, payload, state_dir, chat_title) {
        publish(event);
    }
}
