//! Web Push (web) and privacy-safe native notifications (desktop), plus deep-link handling.
//!
//! On the web, `crates/web/index.html` exposes `globalThis.TROUPE_PUSH`, which reuses the React
//! client's root service worker (`/sw.js`, scope `/`). Passive detection never prompts;
//! permission requests and `PushManager.subscribe` run only on an explicit user gesture.
//! Native desktop builds never pretend `PushManager` exists: they route live chat events through
//! the existing platform notifier (`notify.rs`) with the same `hideContent` privacy rule.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use troupe_protocol::ws::{
    PushConfigReply, PushSubscribePayload, PushSubscribeReply, PushSubscription,
    PushUnsubscribePayload, WsError, WsRequestType,
};

use model::notify::chat::{self, Event as ChatEvent};
use model::notify::{Notice, Target};

use crate::sync::Pending;
use crate::{Route, State};

pub const LABEL_TOGGLE: &str = "Push notifications on this device";
pub const LABEL_HIDE_CONTENT: &str = "Hide message content";
pub const DESCRIPTION_HIDE_CONTENT: &str =
    "Show generic alerts without chat titles or message text.";

pub const MSG_INSECURE: &str = "Notifications need a secure (HTTPS) address. Open Troupe through your tunnel address or HTTPS to turn them on.";
pub const MSG_IOS_NOT_INSTALLED: &str = "On iPhone and iPad, add Troupe to your Home Screen first, then turn on notifications here.";
pub const MSG_POLICY_OFF: &str = "Turned off by your administrator";
pub const MSG_NOT_APPROVED: &str = "This device must be approved before turning on push notifications.";
pub const MSG_REJECTED: &str = "This device was rejected by the host.";
pub const MSG_REVOKED: &str = "This device was revoked by the host.";
pub const MSG_UNSUPPORTED: &str = "Push notifications aren't supported in this browser.";
pub const MSG_DENIED: &str =
    "Notifications are blocked in your browser settings. Allow notifications for this site and reload.";

pub const HIDDEN_TITLE: &str = "Troupe";
pub const HIDDEN_BODY_NEEDS_YOU: &str = "An agent needs you";
pub const HIDDEN_BODY_FINISHED: &str = "An agent finished";

pub const PAYLOAD_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PermissionState {
    #[default]
    Default,
    Granted,
    Denied,
    Unsupported,
}

impl PermissionState {
    pub fn from_str(raw: &str) -> Self {
        match raw {
            "granted" => Self::Granted,
            "denied" => Self::Denied,
            "default" => Self::Default,
            _ => Self::Unsupported,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DeviceApproval {
    #[default]
    Unknown,
    Approved,
    Pending,
    Rejected,
    Revoked,
    NotADevice,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PushEnvironment {
    pub is_web: bool,
    pub secure_context: bool,
    pub is_ios: bool,
    pub is_standalone: bool,
    pub service_worker: bool,
    pub push_manager: bool,
    pub notification: bool,
    pub permission: PermissionState,
    pub origin: String,
}

impl Default for PushEnvironment {
    fn default() -> Self {
        Self {
            is_web: cfg!(target_arch = "wasm32"),
            secure_context: false,
            is_ios: false,
            is_standalone: false,
            service_worker: false,
            push_manager: false,
            notification: false,
            permission: PermissionState::Unsupported,
            origin: String::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PushBusy {
    #[default]
    Idle,
    Subscribing,
    Unsubscribing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PushStatus {
    Native,
    PolicyOff,
    NotApproved,
    Insecure,
    IosNotInstalled,
    Unsupported,
    Denied,
    Off,
    Subscribing,
    On,
    Unsubscribing,
}

impl PushStatus {
    pub fn is_on(self) -> bool {
        matches!(self, Self::On | Self::Subscribing)
    }

    pub fn can_toggle(self) -> bool {
        matches!(self, Self::Off | Self::On)
    }

    pub fn disabled_reason(self, approval: DeviceApproval) -> Option<&'static str> {
        match self {
            Self::PolicyOff => Some(MSG_POLICY_OFF),
            Self::NotApproved => Some(match approval {
                DeviceApproval::Rejected => MSG_REJECTED,
                DeviceApproval::Revoked => MSG_REVOKED,
                _ => MSG_NOT_APPROVED,
            }),
            Self::Insecure => Some(MSG_INSECURE),
            Self::IosNotInstalled => Some(MSG_IOS_NOT_INSTALLED),
            Self::Unsupported => Some(MSG_UNSUPPORTED),
            Self::Denied => Some(MSG_DENIED),
            _ => None,
        }
    }
}

/// A parsed launch deep link (`?host=<hostId>&chat=<chatId>` or `?chat=<chatId>`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeepLink {
    pub host_id: Option<String>,
    pub chat_id: String,
}

/// A validated v1 Web Push payload. `deep_link` is always constructed from `host_id` and
/// `chat_id`; any `url` field carried by the payload is ignored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValidatedPush {
    pub event_id: String,
    pub host_id: String,
    pub chat_id: Option<String>,
    pub kind: String,
    pub title: String,
    pub body: String,
    pub tag: String,
    pub deep_link: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ActiveSubscription {
    pub subscription: PushSubscription,
    pub origin: String,
}

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub(crate) enum BridgeEvent {
    Permission(PermissionState),
    Existing(Option<ActiveSubscription>),
    Subscribed(Result<ActiveSubscription, (String, String)>),
    Unsubscribed(Result<(), String>),
}

#[cfg(target_arch = "wasm32")]
type Inbox = std::rc::Rc<std::cell::RefCell<Vec<BridgeEvent>>>;
#[cfg(not(target_arch = "wasm32"))]
type Inbox = std::sync::Arc<std::sync::Mutex<Vec<BridgeEvent>>>;

pub struct PushUi {
    pub env: PushEnvironment,
    pub approval: DeviceApproval,
    pub busy: PushBusy,
    pub hide_content: bool,
    pub subscription_id: Option<String>,
    pub active_subscription: Option<ActiveSubscription>,
    pub error: Option<String>,
    pub pending_deep_link: Option<DeepLink>,
    pub(crate) permission_pending: bool,
    pub(crate) pending_vapid_key: Option<String>,
    inbox: Inbox,
}

impl Default for PushUi {
    fn default() -> Self {
        Self {
            env: PushEnvironment::default(),
            approval: DeviceApproval::Unknown,
            busy: PushBusy::Idle,
            hide_content: true,
            subscription_id: None,
            active_subscription: None,
            error: None,
            pending_deep_link: None,
            permission_pending: false,
            pending_vapid_key: None,
            inbox: Inbox::default(),
        }
    }
}

impl PushUi {
    /// Deterministic state machine for the Notifications settings controls.
    pub fn status(&self, remote_policy: Option<&str>) -> PushStatus {
        if !self.env.is_web {
            return PushStatus::Native;
        }
        if remote_policy == Some("off") {
            return PushStatus::PolicyOff;
        }
        if matches!(
            self.approval,
            DeviceApproval::Pending
                | DeviceApproval::Rejected
                | DeviceApproval::Revoked
                | DeviceApproval::NotADevice
        ) {
            return PushStatus::NotApproved;
        }
        if !self.env.secure_context {
            return PushStatus::Insecure;
        }
        if self.env.is_ios && !self.env.is_standalone {
            return PushStatus::IosNotInstalled;
        }
        if !self.env.service_worker
            || !self.env.push_manager
            || !self.env.notification
            || self.env.permission == PermissionState::Unsupported
        {
            return PushStatus::Unsupported;
        }
        if self.env.permission == PermissionState::Denied {
            return PushStatus::Denied;
        }
        match self.busy {
            PushBusy::Subscribing => PushStatus::Subscribing,
            PushBusy::Unsubscribing => PushStatus::Unsubscribing,
            PushBusy::Idle => {
                if self.subscription_id.is_some() {
                    PushStatus::On
                } else {
                    PushStatus::Off
                }
            }
        }
    }
}

/// Format a chat notification under the `hideContent` privacy rule.
pub fn chat_notice(
    event: &ChatEvent,
    project_name: Option<&str>,
    chat_title: Option<&str>,
    hide_content: bool,
) -> Notice {
    if !hide_content {
        return chat::notice(event, project_name, chat_title);
    }
    let body = match event {
        ChatEvent::TurnFinished { .. } | ChatEvent::TurnFinishDeferred { .. } => {
            HIDDEN_BODY_FINISHED
        }
        ChatEvent::NeedsApproval { .. } | ChatEvent::HasQuestion { .. } => HIDDEN_BODY_NEEDS_YOU,
    };
    Notice {
        title: HIDDEN_TITLE.to_owned(),
        body: body.to_owned(),
        target: Some(Target::Chat(event.session_id().to_owned())),
    }
}

/// Build a same-origin relative deep link strictly from validated `host_id` and `chat_id`.
pub fn build_deep_link(host_id: &str, chat_id: Option<&str>) -> String {
    let encoded_host = percent_encode_query_value(host_id);
    match chat_id.filter(|id| !id.is_empty()) {
        Some(chat_id) => {
            format!("/?host={encoded_host}&chat={}", percent_encode_query_value(chat_id))
        }
        None => format!("/?host={encoded_host}"),
    }
}

/// Validate a v1 push payload JSON string and construct a safe same-origin deep link from its
/// `hostId` and `chatId`. Any `url` field in the payload is ignored.
pub fn parse_push_payload(raw: &str) -> Option<ValidatedPush> {
    let value: Value = serde_json::from_str(raw).ok()?;
    let obj = value.as_object()?;
    if obj.get("v").and_then(Value::as_u64) != Some(u64::from(PAYLOAD_VERSION)) {
        return None;
    }
    let event_id = obj.get("eventId").and_then(Value::as_str).filter(|s| !s.is_empty())?.to_owned();
    let host_id = obj.get("hostId").and_then(Value::as_str).filter(|s| !s.is_empty())?.to_owned();
    let chat_id = obj
        .get("chatId")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let kind = obj.get("kind").and_then(Value::as_str).filter(|s| !s.is_empty())?.to_owned();
    let title = obj
        .get("title")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or(HIDDEN_TITLE)
        .to_owned();
    let body = obj
        .get("body")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or(HIDDEN_BODY_NEEDS_YOU)
        .to_owned();
    let deep_link = build_deep_link(&host_id, chat_id.as_deref());
    let tag = event_id.clone();
    Some(ValidatedPush { event_id, host_id, chat_id, kind, title, body, tag, deep_link })
}

/// Parse launch query parameters (`?host=<hostId>&chat=<chatId>` or `?chat=<chatId>`).
pub fn parse_deep_link(search: &str) -> Option<DeepLink> {
    let query = search.strip_prefix('?').unwrap_or(search);
    if query.is_empty() {
        return None;
    }
    let mut host_id = None;
    let mut chat_id = None;
    for pair in query.split('&') {
        let Some((key, value)) = pair.split_once('=') else {
            continue;
        };
        let decoded = percent_decode_query_value(value);
        if decoded.is_empty() {
            continue;
        }
        match key {
            "host" if host_id.is_none() => host_id = Some(decoded),
            "chat" if chat_id.is_none() => chat_id = Some(decoded),
            _ => {}
        }
    }
    Some(DeepLink { host_id, chat_id: chat_id? })
}

fn percent_encode_query_value(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            use std::fmt::Write;
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

fn percent_decode_query_value(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let hex = |b: u8| char::from(b).to_digit(16);
                if let (Some(h), Some(l)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                    out.push((h * 16 + l) as u8);
                    i += 3;
                } else {
                    out.push(b'%');
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| input.to_owned())
}

fn device_approval_from_error(code: &str) -> Option<DeviceApproval> {
    match code {
        "DEVICE_PENDING" => Some(DeviceApproval::Pending),
        "DEVICE_REJECTED" => Some(DeviceApproval::Rejected),
        "DEVICE_REVOKED" => Some(DeviceApproval::Revoked),
        "AUTH_NOT_A_DEVICE" => Some(DeviceApproval::NotADevice),
        _ => None,
    }
}

impl State {
    pub fn push_status(&self) -> PushStatus {
        self.push.status(self.first_run.remote_policy.as_deref())
    }

    pub(crate) fn push_start(&mut self, search: &str) {
        if let Some(hide) = storage::load_hide_content() {
            self.push.hide_content = hide;
        }
        self.push.subscription_id = storage::load_subscription_id();
        self.push_refresh_env();
        self.push_deep_link_start(search);
    }

    /// Passive environment check: reads capabilities and existing subscription without ever
    /// prompting the user for notification permission.
    pub(crate) fn push_refresh_env(&mut self) {
        if let Some(env) = bridge::detect() {
            self.push.env = env;
            if self.push.env.permission == PermissionState::Granted {
                bridge::check_existing(self.push.inbox.clone(), self.waker.clone());
            }
        }
    }

    pub(crate) fn push_device_waiting(&mut self) {
        log::info!("[push] device approval pending; push controls disabled");
        self.push.approval = DeviceApproval::Pending;
    }

    pub(crate) fn push_authenticated(&mut self, reply: &client::ws::AuthenticatedReply) {
        self.push.approval = if reply.host.is_some() {
            DeviceApproval::Approved
        } else {
            DeviceApproval::NotADevice
        };
        self.resolve_deep_link();
    }

    /// Parse a launch query string and queue its chat deep link.
    pub fn push_deep_link_start(&mut self, search: &str) {
        self.push.pending_deep_link = parse_deep_link(search);
        if self.push.pending_deep_link.is_some() {
            log::info!("[push] launch deep link captured");
            self.resolve_deep_link();
        }
    }

    /// Open a pending launch deep link once its host (if named) is confirmed.
    /// Saved-host switching is not yet implemented in Rune (`r6` pending), so a link targeting a
    /// different host id is refused rather than opening a colliding chat id on the wrong host.
    pub fn resolve_deep_link(&mut self) {
        let Some(link) = self.push.pending_deep_link.clone() else {
            return;
        };
        if let Some(target_host) = link.host_id.as_deref() {
            let Some(current) = self.remote_host.as_ref() else {
                return;
            };
            if current.id != target_host {
                log::warn!(
                    "[push] deep link targets a different host; host switching is not yet available in Rune"
                );
                self.push.pending_deep_link = None;
                return;
            }
        }
        self.push.pending_deep_link = None;
        self.route = Route::Workspace;
        self.chat_route.pending = Some(link.chat_id);
        log::info!("[push] opening deep-linked chat");
    }

    /// User-gesture handler for the "Push notifications on this device" toggle.
    pub fn push_toggle(&mut self) {
        match self.push_status() {
            PushStatus::Off => {
                log::info!("[push] user requested push subscription");
                self.push.error = None;
                self.push.busy = PushBusy::Subscribing;
                self.push.pending_vapid_key = None;
                if self.push.env.permission == PermissionState::Default {
                    self.push.permission_pending =
                        bridge::request_permission(self.push.inbox.clone(), self.waker.clone());
                } else {
                    self.push.permission_pending = false;
                }
                self.call(WsRequestType::PushConfig, json!({}), Pending::PushConfig);
            }
            PushStatus::On => {
                log::info!("[push] user requested push unsubscribe");
                self.push.error = None;
                self.push.busy = PushBusy::Unsubscribing;
                if let Some(id) = self.push.subscription_id.clone() {
                    let payload = serde_json::to_value(PushUnsubscribePayload { id })
                        .expect("PushUnsubscribePayload serializes");
                    self.command(WsRequestType::PushUnsubscribe, payload, Pending::PushUnsubscribe);
                } else {
                    self.finish_browser_unsubscribe();
                }
            }
            _ => {}
        }
    }

    pub(crate) fn push_config_replied(&mut self, result: Result<Option<Value>, WsError>) {
        if self.push.busy != PushBusy::Subscribing {
            return;
        }
        let reply = match result {
            Ok(Some(value)) => serde_json::from_value::<PushConfigReply>(value)
                .map_err(|_| "Unreadable push configuration from host".to_owned()),
            Ok(None) => Err("Host returned empty push configuration".to_owned()),
            Err(error) => {
                if let Some(approval) = device_approval_from_error(&error.code) {
                    self.push.approval = approval;
                }
                Err(error.message)
            }
        };
        let config = match reply {
            Ok(config) => config,
            Err(message) => {
                log::warn!("[push] push.config failed: {message}");
                self.push.busy = PushBusy::Idle;
                self.push.permission_pending = false;
                self.push.pending_vapid_key = None;
                self.push.error = Some(message);
                return;
            }
        };
        self.push.pending_vapid_key = Some(config.public_key);
        self.maybe_start_browser_subscribe();
    }

    fn maybe_start_browser_subscribe(&mut self) {
        if self.push.busy != PushBusy::Subscribing || self.push.permission_pending {
            return;
        }
        if self.push.env.permission == PermissionState::Denied {
            self.push.busy = PushBusy::Idle;
            self.push.pending_vapid_key = None;
            return;
        }
        let Some(vapid_key) = self.push.pending_vapid_key.clone() else {
            return;
        };
        if bridge::subscribe(&vapid_key, self.push.inbox.clone(), self.waker.clone()) {
            self.push.pending_vapid_key = None;
        }
    }

    /// Complete the browser-subscription step and register the subscription with the host.
    pub fn push_browser_subscribed(&mut self, subscription: PushSubscription, origin: String) {
        self.push.active_subscription =
            Some(ActiveSubscription { subscription: subscription.clone(), origin: origin.clone() });
        let payload = serde_json::to_value(PushSubscribePayload {
            subscription,
            origin,
            hide_content: self.push.hide_content,
        })
        .expect("PushSubscribePayload serializes");
        self.command(WsRequestType::PushSubscribe, payload, Pending::PushSubscribe);
    }

    pub(crate) fn push_subscribe_replied(&mut self, result: Result<Option<Value>, WsError>) {
        match result {
            Ok(Some(value)) => match serde_json::from_value::<PushSubscribeReply>(value) {
                Ok(reply) => {
                    log::info!("[push] push subscription registered with host");
                    self.push.subscription_id = Some(reply.id.clone());
                    self.push.busy = PushBusy::Idle;
                    self.push.error = None;
                    storage::save_subscription_id(Some(&reply.id));
                }
                Err(_) => {
                    log::warn!("[push] unreadable push.subscribe reply");
                    self.push.busy = PushBusy::Idle;
                    self.push.error = Some("Host returned an invalid push subscription id".into());
                }
            },
            Ok(None) => {
                log::warn!("[push] empty push.subscribe reply");
                self.push.busy = PushBusy::Idle;
                self.push.error = Some("Host returned an empty push subscription reply".into());
            }
            Err(error) => {
                log::warn!("[push] push.subscribe refused: {}", error.code);
                if let Some(approval) = device_approval_from_error(&error.code) {
                    self.push.approval = approval;
                }
                self.push.busy = PushBusy::Idle;
                self.push.error = Some(error.message);
            }
        }
    }

    pub(crate) fn push_unsubscribe_replied(&mut self, result: Result<Option<Value>, WsError>) {
        match result {
            Ok(_) => self.finish_browser_unsubscribe(),
            Err(error) if error.code == "PUSH_NOT_FOUND" => self.finish_browser_unsubscribe(),
            Err(error) => {
                log::warn!("[push] push.unsubscribe failed: {}", error.code);
                if let Some(approval) = device_approval_from_error(&error.code) {
                    self.push.approval = approval;
                }
                self.push.busy = PushBusy::Idle;
                self.push.error = Some(error.message);
            }
        }
    }

    fn finish_browser_unsubscribe(&mut self) {
        self.push.subscription_id = None;
        self.push.active_subscription = None;
        storage::save_subscription_id(None);
        if !bridge::unsubscribe(self.push.inbox.clone(), self.waker.clone()) {
            self.push.busy = PushBusy::Idle;
        }
    }

    /// Update `hideContent` (default `true`). Persists locally and, when a web push subscription
    /// is active, updates the host subscription immediately.
    pub fn push_set_hide_content(&mut self, hide: bool) {
        if self.push.hide_content == hide {
            return;
        }
        self.push.hide_content = hide;
        storage::save_hide_content(hide);
        log::info!("[push] hideContent updated to {hide}");
        if self.push_status() == PushStatus::On
            && let Some(active) = self.push.active_subscription.clone()
        {
            self.push_browser_subscribed(active.subscription, active.origin);
        }
    }

    /// Drain async browser push bridge replies on each poll.
    pub(crate) fn push_tick(&mut self) -> bool {
        let events = drain_inbox(&self.push.inbox);
        if events.is_empty() {
            return false;
        }
        for event in events {
            match event {
                BridgeEvent::Permission(permission) => {
                    self.push.permission_pending = false;
                    self.push.env.permission = permission;
                    if permission == PermissionState::Granted {
                        self.maybe_start_browser_subscribe();
                    } else if self.push.busy == PushBusy::Subscribing {
                        log::info!("[push] notification permission not granted");
                        self.push.busy = PushBusy::Idle;
                        self.push.pending_vapid_key = None;
                    }
                }
                BridgeEvent::Existing(existing) => {
                    self.push.active_subscription = existing;
                    if self.push.active_subscription.is_none() && self.push.busy == PushBusy::Idle {
                        self.push.subscription_id = None;
                        storage::save_subscription_id(None);
                    }
                }
                BridgeEvent::Subscribed(Ok(active)) => {
                    self.push.env.permission = PermissionState::Granted;
                    self.push_browser_subscribed(active.subscription, active.origin);
                }
                BridgeEvent::Subscribed(Err((code, message))) => {
                    log::warn!("[push] browser push subscribe failed ({code}): {message}");
                    if code == "denied" {
                        self.push.env.permission = PermissionState::Denied;
                    } else {
                        self.push.error = Some(message);
                    }
                    self.push.busy = PushBusy::Idle;
                    self.push.pending_vapid_key = None;
                }
                BridgeEvent::Unsubscribed(result) => {
                    if let Err(message) = result {
                        log::warn!("[push] browser push unsubscribe warning: {message}");
                    }
                    self.push.busy = PushBusy::Idle;
                }
            }
        }
        true
    }
}

#[cfg(target_arch = "wasm32")]
fn drain_inbox(inbox: &Inbox) -> Vec<BridgeEvent> {
    inbox.borrow_mut().drain(..).collect()
}

#[cfg(not(target_arch = "wasm32"))]
fn drain_inbox(inbox: &Inbox) -> Vec<BridgeEvent> {
    inbox.lock().unwrap_or_else(|e| e.into_inner()).drain(..).collect()
}

#[cfg(target_arch = "wasm32")]
mod storage {
    const HIDE_KEY: &str = "troupe.push.hideContent";
    const SUB_ID_KEY: &str = "troupe.push.subscriptionId";

    fn store() -> Option<web_sys::Storage> {
        web_sys::window()?.local_storage().ok().flatten()
    }

    pub fn load_hide_content() -> Option<bool> {
        match store()?.get_item(HIDE_KEY).ok().flatten()?.as_str() {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        }
    }

    pub fn save_hide_content(hide: bool) {
        if let Some(store) = store() {
            let _ = store.set_item(HIDE_KEY, if hide { "true" } else { "false" });
        }
    }

    pub fn load_subscription_id() -> Option<String> {
        store()?.get_item(SUB_ID_KEY).ok().flatten().filter(|id| !id.is_empty())
    }

    pub fn save_subscription_id(id: Option<&str>) {
        if let Some(store) = store() {
            match id {
                Some(id) => {
                    let _ = store.set_item(SUB_ID_KEY, id);
                }
                None => {
                    let _ = store.remove_item(SUB_ID_KEY);
                }
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod storage {
    use serde::{Deserialize, Serialize};

    #[derive(Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Prefs {
        hide_content: bool,
    }

    pub fn load_hide_content() -> Option<bool> {
        let path = crate::remote_hosts::push_prefs_file()?;
        let text = std::fs::read_to_string(path).ok()?;
        serde_json::from_str::<Prefs>(&text).ok().map(|p| p.hide_content)
    }

    pub fn save_hide_content(hide: bool) {
        let Some(path) = crate::remote_hosts::push_prefs_file() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(text) = serde_json::to_string(&Prefs { hide_content: hide })
            && let Err(error) = std::fs::write(&path, text)
        {
            log::warn!("[push] could not save notification privacy preference: {error}");
        }
    }

    pub fn load_subscription_id() -> Option<String> {
        None
    }

    pub fn save_subscription_id(_id: Option<&str>) {}
}

#[cfg(target_arch = "wasm32")]
mod bridge {
    use rune::Waker;
    use serde::Deserialize;
    use troupe_protocol::ws::PushSubscription;
    use wasm_bindgen::JsCast;
    use wasm_bindgen::prelude::JsValue;

    use super::{ActiveSubscription, BridgeEvent, Inbox, PermissionState, PushEnvironment};

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct DetectWire {
        secure_context: bool,
        is_ios: bool,
        is_standalone: bool,
        service_worker: bool,
        push_manager: bool,
        notification: bool,
        permission: String,
        origin: String,
    }

    #[derive(Deserialize)]
    struct ExistingWire {
        subscription: PushSubscription,
        origin: String,
    }

    #[derive(Deserialize)]
    struct SubscribeWire {
        ok: bool,
        subscription: Option<PushSubscription>,
        origin: Option<String>,
        code: Option<String>,
        message: Option<String>,
    }

    #[derive(Deserialize)]
    struct UnsubscribeWire {
        ok: bool,
        message: Option<String>,
    }

    fn obj() -> Option<JsValue> {
        js_sys::Reflect::get(&js_sys::global(), &JsValue::from_str("TROUPE_PUSH"))
            .ok()
            .filter(|v| !v.is_undefined() && !v.is_null())
    }

    fn call0(name: &str) -> Option<JsValue> {
        let bridge = obj()?;
        let func = js_sys::Reflect::get(&bridge, &JsValue::from_str(name))
            .ok()?
            .dyn_into::<js_sys::Function>()
            .ok()?;
        func.call0(&bridge).ok()
    }

    fn call1(name: &str, arg: &str) -> Option<JsValue> {
        let bridge = obj()?;
        let func = js_sys::Reflect::get(&bridge, &JsValue::from_str(name))
            .ok()?
            .dyn_into::<js_sys::Function>()
            .ok()?;
        func.call1(&bridge, &JsValue::from_str(arg)).ok()
    }

    fn push_event(inbox: &Inbox, wake: &Option<Waker>, event: BridgeEvent) {
        inbox.borrow_mut().push(event);
        if let Some(wake) = wake {
            wake();
        }
    }

    pub fn detect() -> Option<PushEnvironment> {
        let text = call0("detectJson")?.as_string()?;
        let wire: DetectWire = serde_json::from_str(&text).ok()?;
        Some(PushEnvironment {
            is_web: true,
            secure_context: wire.secure_context,
            is_ios: wire.is_ios,
            is_standalone: wire.is_standalone,
            service_worker: wire.service_worker,
            push_manager: wire.push_manager,
            notification: wire.notification,
            permission: PermissionState::from_str(&wire.permission),
            origin: wire.origin,
        })
    }

    pub fn request_permission(inbox: Inbox, wake: Option<Waker>) -> bool {
        let Some(promise) =
            call0("requestPermission").and_then(|v| v.dyn_into::<js_sys::Promise>().ok())
        else {
            return false;
        };
        wasm_bindgen_futures::spawn_local(async move {
            let state = wasm_bindgen_futures::JsFuture::from(promise)
                .await
                .ok()
                .and_then(|v| v.as_string())
                .map_or(PermissionState::Denied, |s| PermissionState::from_str(&s));
            push_event(&inbox, &wake, BridgeEvent::Permission(state));
        });
        true
    }

    pub fn check_existing(inbox: Inbox, wake: Option<Waker>) {
        let Some(promise) =
            call0("existingSubscriptionJson").and_then(|v| v.dyn_into::<js_sys::Promise>().ok())
        else {
            return;
        };
        wasm_bindgen_futures::spawn_local(async move {
            let existing = wasm_bindgen_futures::JsFuture::from(promise)
                .await
                .ok()
                .and_then(|v| v.as_string())
                .and_then(|text| serde_json::from_str::<ExistingWire>(&text).ok())
                .map(|w| ActiveSubscription { subscription: w.subscription, origin: w.origin });
            push_event(&inbox, &wake, BridgeEvent::Existing(existing));
        });
    }

    pub fn subscribe(vapid_public_key: &str, inbox: Inbox, wake: Option<Waker>) -> bool {
        let Some(promise) = call1("subscribe", vapid_public_key)
            .and_then(|v| v.dyn_into::<js_sys::Promise>().ok())
        else {
            return false;
        };
        wasm_bindgen_futures::spawn_local(async move {
            let outcome = wasm_bindgen_futures::JsFuture::from(promise)
                .await
                .ok()
                .and_then(|v| v.as_string())
                .and_then(|text| serde_json::from_str::<SubscribeWire>(&text).ok())
                .map_or_else(
                    || Err(("failed".into(), "Could not subscribe to Web Push".into())),
                    |wire| {
                        if wire.ok
                            && let (Some(subscription), Some(origin)) =
                                (wire.subscription, wire.origin)
                        {
                            Ok(ActiveSubscription { subscription, origin })
                        } else {
                            Err((
                                wire.code.unwrap_or_else(|| "failed".into()),
                                wire.message.unwrap_or_else(|| "Push subscribe failed".into()),
                            ))
                        }
                    },
                );
            push_event(&inbox, &wake, BridgeEvent::Subscribed(outcome));
        });
        true
    }

    pub fn unsubscribe(inbox: Inbox, wake: Option<Waker>) -> bool {
        let Some(promise) = call0("unsubscribe").and_then(|v| v.dyn_into::<js_sys::Promise>().ok())
        else {
            return false;
        };
        wasm_bindgen_futures::spawn_local(async move {
            let outcome = wasm_bindgen_futures::JsFuture::from(promise)
                .await
                .ok()
                .and_then(|v| v.as_string())
                .and_then(|text| serde_json::from_str::<UnsubscribeWire>(&text).ok())
                .map_or(Ok(()), |wire| {
                    if wire.ok {
                        Ok(())
                    } else {
                        Err(wire.message.unwrap_or_else(|| "Push unsubscribe failed".into()))
                    }
                });
            push_event(&inbox, &wake, BridgeEvent::Unsubscribed(outcome));
        });
        true
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod bridge {
    use rune::Waker;

    use super::{Inbox, PushEnvironment};

    pub fn detect() -> Option<PushEnvironment> {
        None
    }

    pub fn request_permission(_inbox: Inbox, _wake: Option<Waker>) -> bool {
        false
    }

    pub fn check_existing(_inbox: Inbox, _wake: Option<Waker>) {}

    pub fn subscribe(_vapid_public_key: &str, _inbox: Inbox, _wake: Option<Waker>) -> bool {
        false
    }

    pub fn unsubscribe(_inbox: Inbox, _wake: Option<Waker>) -> bool {
        false
    }
}
