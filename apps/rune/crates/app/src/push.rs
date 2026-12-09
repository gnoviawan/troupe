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

use crate::push_platform::{Inbox, bridge, drain_inbox, storage};
pub use crate::push_platform::{
    DeepLink, ValidatedPush, build_deep_link, parse_deep_link, parse_push_payload,
};
use crate::sync::Pending;
use crate::{Route, State};

pub const LABEL_TOGGLE: &str = "Push notifications on this device";
pub const LABEL_HIDE_CONTENT: &str = "Hide message content";
pub const DESCRIPTION_HIDE_CONTENT: &str =
    "Show generic alerts such as \"An agent needs you\" without chat titles or prompt text.";

pub const MSG_INSECURE: &str = "Notifications need a secure (HTTPS) address. Open Troupe through your tunnel address or HTTPS to turn them on.";
pub const MSG_IOS_NOT_INSTALLED: &str = "On iPhone and iPad, add Troupe to your Home Screen first, then turn on notifications here.";
pub const MSG_POLICY_OFF: &str = "Turned off by your administrator";
pub const MSG_NOT_APPROVED: &str =
    "Approve this device on the host before turning on push notifications.";
pub const MSG_REJECTED: &str = "This device was rejected by the host.";
pub const MSG_REVOKED: &str = "This device was revoked by the host.";
pub const MSG_UNSUPPORTED: &str = "This browser does not support Web Push notifications.";
pub const MSG_DENIED: &str =
    "Notifications are blocked in this browser. Allow them in your browser site settings, then try again.";

pub const HIDDEN_TITLE: &str = "Troupe";
pub const HIDDEN_BODY_NEEDS_YOU: &str = "An agent needs you";
pub const HIDDEN_BODY_FINISHED: &str = "An agent finished";

const MAX_EXISTING_LOOKUP_RETRIES: u8 = 1;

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

#[derive(Clone, Debug, PartialEq)]
pub struct ActiveSubscription {
    pub subscription: PushSubscription,
    pub origin: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SubscribeKind {
    Initial,
    PrivacyUpdate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SubscribeOp {
    pub kind: SubscribeKind,
    pub generation: u64,
    pub sent_hide_content: bool,
}

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub(crate) enum BridgeEvent {
    Permission(PermissionState),
    Existing(Result<Option<ActiveSubscription>, String>),
    Subscribed(Result<ActiveSubscription, (String, String)>),
    Unsubscribed(Result<(), String>),
}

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
    pub(crate) generation: u64,
    pub(crate) confirmed_hide_content: bool,
    pub(crate) hide_content_sync_needed: bool,
    pub(crate) existing_lookup_failed: bool,
    pub(crate) existing_lookup_retries: u8,
    pub(crate) unsubscribe_pending: bool,
    pub(crate) subscribe_in_flight: Option<SubscribeOp>,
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
            generation: 0,
            confirmed_hide_content: true,
            hide_content_sync_needed: false,
            existing_lookup_failed: false,
            existing_lookup_retries: 0,
            unsubscribe_pending: false,
            subscribe_in_flight: None,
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
            self.push.confirmed_hide_content = hide;
        }
        self.push.subscription_id = storage::load_subscription_id();
        self.push_refresh_env();
        self.push_deep_link_start(search);
    }

    /// Passive environment check: reads capabilities, cross-tab persisted preferences (when idle),
    /// and existing subscription without ever prompting the user for notification permission.
    pub(crate) fn push_refresh_env(&mut self) {
        if let Some(env) = bridge::detect() {
            if self.push.busy == PushBusy::Idle
                && self.push.subscribe_in_flight.is_none()
                && !self.push.hide_content_sync_needed
            {
                if let Some(hide) = storage::load_hide_content() {
                    self.push.hide_content = hide;
                    self.push.confirmed_hide_content = hide;
                }
                self.push.subscription_id = storage::load_subscription_id();
            }
            self.push.env = env;
            if self.push.env.permission == PermissionState::Granted {
                self.push.existing_lookup_failed = false;
                self.push.existing_lookup_retries = 0;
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
        if self.push.existing_lookup_failed && self.push.env.permission == PermissionState::Granted
        {
            self.push.existing_lookup_failed = false;
            self.push.existing_lookup_retries = 0;
            bridge::check_existing(self.push.inbox.clone(), self.waker.clone());
        }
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
        bridge::clear_deep_link_query();
        log::info!("[push] opening deep-linked chat");
    }

    /// User-gesture handler for the "Push notifications on this device" toggle.
    pub fn push_toggle(&mut self) {
        match self.push_status() {
            PushStatus::Off => {
                log::info!("[push] user requested push subscription");
                self.push.generation = self.push.generation.wrapping_add(1);
                let generation = self.push.generation;
                self.push.error = None;
                self.push.busy = PushBusy::Subscribing;
                self.push.unsubscribe_pending = false;
                self.push.pending_vapid_key = None;
                if self.push.env.permission == PermissionState::Default {
                    self.push.permission_pending =
                        bridge::request_permission(self.push.inbox.clone(), self.waker.clone());
                } else {
                    self.push.permission_pending = false;
                }
                self.call(WsRequestType::PushConfig, json!({}), Pending::PushConfig(generation));
            }
            PushStatus::On => {
                log::info!("[push] user requested push unsubscribe");
                self.push.generation = self.push.generation.wrapping_add(1);
                self.push.error = None;
                self.push.busy = PushBusy::Unsubscribing;
                self.push.hide_content_sync_needed = false;
                if self.push.subscribe_in_flight.is_some() {
                    self.push.unsubscribe_pending = true;
                } else {
                    self.send_push_unsubscribe();
                }
            }
            _ => {}
        }
    }

    fn send_push_unsubscribe(&mut self) {
        self.push.unsubscribe_pending = false;
        let generation = self.push.generation;
        if let Some(id) = self.push.subscription_id.clone() {
            let payload = serde_json::to_value(PushUnsubscribePayload { id })
                .expect("PushUnsubscribePayload serializes");
            self.command(
                WsRequestType::PushUnsubscribe,
                payload,
                Pending::PushUnsubscribe(generation),
            );
        } else {
            self.finish_browser_unsubscribe();
        }
    }

    pub(crate) fn push_config_replied(
        &mut self,
        generation: u64,
        result: Result<Option<Value>, WsError>,
    ) {
        if generation != self.push.generation || self.push.busy != PushBusy::Subscribing {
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
        if self.push.busy == PushBusy::Unsubscribing {
            return;
        }
        self.push.active_subscription =
            Some(ActiveSubscription { subscription: subscription.clone(), origin: origin.clone() });
        let kind = if self.push.busy == PushBusy::Subscribing {
            SubscribeKind::Initial
        } else {
            SubscribeKind::PrivacyUpdate
        };
        self.send_push_subscribe(subscription, origin, kind);
    }

    fn send_push_subscribe(
        &mut self,
        subscription: PushSubscription,
        origin: String,
        kind: SubscribeKind,
    ) {
        if kind == SubscribeKind::PrivacyUpdate {
            self.push.generation = self.push.generation.wrapping_add(1);
        }
        let generation = self.push.generation;
        let hide_content = self.push.hide_content;
        self.push.subscribe_in_flight =
            Some(SubscribeOp { kind, generation, sent_hide_content: hide_content });
        self.push.hide_content_sync_needed = false;
        let payload =
            serde_json::to_value(PushSubscribePayload { subscription, origin, hide_content })
                .expect("PushSubscribePayload serializes");
        self.command(WsRequestType::PushSubscribe, payload, Pending::PushSubscribe(generation));
    }

    pub(crate) fn push_subscribe_replied(
        &mut self,
        generation: u64,
        result: Result<Option<Value>, WsError>,
    ) {
        let Some(op) = self.push.subscribe_in_flight.filter(|op| op.generation == generation)
        else {
            log::debug!("[push] ignoring stale push.subscribe reply (gen {generation})");
            return;
        };
        self.push.subscribe_in_flight = None;

        if self.push.unsubscribe_pending && self.push.busy == PushBusy::Unsubscribing {
            if let Ok(Some(value)) = result
                && let Ok(reply) = serde_json::from_value::<PushSubscribeReply>(value)
            {
                self.push.subscription_id = Some(reply.id);
                if op.kind == SubscribeKind::PrivacyUpdate {
                    self.push.confirmed_hide_content = op.sent_hide_content;
                    storage::save_hide_content(op.sent_hide_content);
                }
            } else if op.kind == SubscribeKind::PrivacyUpdate {
                self.push.hide_content = self.push.confirmed_hide_content;
                storage::save_hide_content(self.push.confirmed_hide_content);
            }
            self.send_push_unsubscribe();
            return;
        }

        if generation != self.push.generation {
            log::debug!("[push] ignoring obsolete push.subscribe reply (gen {generation})");
            return;
        }

        match result {
            Ok(Some(value)) => match serde_json::from_value::<PushSubscribeReply>(value) {
                Ok(reply) => {
                    log::info!("[push] push subscription registered with host");
                    self.push.subscription_id = Some(reply.id.clone());
                    self.push.confirmed_hide_content = op.sent_hide_content;
                    self.push.busy = PushBusy::Idle;
                    self.push.error = None;
                    storage::save_subscription_id(Some(&reply.id));
                    storage::save_hide_content(op.sent_hide_content);
                    if self.push.hide_content != self.push.confirmed_hide_content {
                        self.push.hide_content_sync_needed = true;
                        self.maybe_flush_hide_content_sync();
                    }
                }
                Err(_) => {
                    log::warn!("[push] unreadable push.subscribe reply");
                    self.fail_subscribe(op, "Host returned an invalid push subscription id".into());
                }
            },
            Ok(None) => {
                log::warn!("[push] empty push.subscribe reply");
                self.fail_subscribe(op, "Host returned an empty push subscription reply".into());
            }
            Err(error) => {
                log::warn!("[push] push.subscribe refused: {}", error.code);
                if let Some(approval) = device_approval_from_error(&error.code) {
                    self.push.approval = approval;
                }
                self.fail_subscribe(op, error.message);
            }
        }
    }

    fn fail_subscribe(&mut self, op: SubscribeOp, message: String) {
        if op.kind == SubscribeKind::PrivacyUpdate {
            self.revert_unapplied_hide_content(message);
        } else {
            self.push.busy = PushBusy::Idle;
            self.push.error = Some(message);
        }
    }

    pub(crate) fn push_unsubscribe_replied(
        &mut self,
        generation: u64,
        result: Result<Option<Value>, WsError>,
    ) {
        if generation != self.push.generation || self.push.busy != PushBusy::Unsubscribing {
            log::debug!("[push] ignoring stale push.unsubscribe reply (gen {generation})");
            return;
        }
        match result {
            Ok(_) => self.finish_browser_unsubscribe(),
            Err(error) if error.code == "PUSH_NOT_FOUND" => self.finish_browser_unsubscribe(),
            Err(error) => {
                log::warn!("[push] push.unsubscribe failed: {}", error.code);
                if let Some(approval) = device_approval_from_error(&error.code) {
                    self.push.approval = approval;
                }
                self.push.busy = PushBusy::Idle;
                if self.push.hide_content != self.push.confirmed_hide_content {
                    self.push.hide_content = self.push.confirmed_hide_content;
                    storage::save_hide_content(self.push.confirmed_hide_content);
                }
                self.push.error = Some(error.message);
            }
        }
    }

    fn finish_browser_unsubscribe(&mut self) {
        self.push.subscription_id = None;
        self.push.active_subscription = None;
        self.push.hide_content_sync_needed = false;
        self.push.unsubscribe_pending = false;
        self.push.confirmed_hide_content = self.push.hide_content;
        storage::save_hide_content(self.push.hide_content);
        storage::save_subscription_id(None);
        if !bridge::unsubscribe(self.push.inbox.clone(), self.waker.clone()) {
            self.push.busy = PushBusy::Idle;
        }
    }

    /// Update `hideContent` (default `true`). Persists locally immediately when no web push
    /// subscription is active; while subscribed, serializes host updates and only confirms
    /// the new value once the host accepts it.
    pub fn push_set_hide_content(&mut self, hide: bool) {
        if self.push.hide_content == hide {
            return;
        }
        self.push.hide_content = hide;
        log::info!("[push] hideContent updated to {hide}");
        match self.push_status() {
            PushStatus::On => {
                self.push.error = None;
                self.push.hide_content_sync_needed =
                    self.push.hide_content != self.push.confirmed_hide_content;
                self.maybe_flush_hide_content_sync();
            }
            PushStatus::Subscribing if self.push.subscribe_in_flight.is_some() => {
                self.push.hide_content_sync_needed = true;
            }
            _ if self.push.env.is_web && self.push.subscription_id.is_some() => {
                self.revert_unapplied_hide_content(
                    "Could not update notification privacy on the host while push notifications are unavailable."
                        .into(),
                );
            }
            _ => {
                self.push.confirmed_hide_content = hide;
                self.push.hide_content_sync_needed = false;
                storage::save_hide_content(hide);
            }
        }
    }

    fn revert_unapplied_hide_content(&mut self, message: String) {
        self.push.hide_content = self.push.confirmed_hide_content;
        self.push.hide_content_sync_needed = false;
        storage::save_hide_content(self.push.confirmed_hide_content);
        self.push.error = Some(message);
    }

    fn maybe_flush_hide_content_sync(&mut self) {
        if self.push_status() != PushStatus::On || self.push.subscribe_in_flight.is_some() {
            return;
        }
        if self.push.hide_content == self.push.confirmed_hide_content {
            self.push.hide_content_sync_needed = false;
            return;
        }
        if !self.push.hide_content_sync_needed {
            return;
        }
        if let Some(active) = self.push.active_subscription.clone() {
            self.send_push_subscribe(
                active.subscription,
                active.origin,
                SubscribeKind::PrivacyUpdate,
            );
        } else if self.push.env.permission != PermissionState::Granted {
            self.revert_unapplied_hide_content(
                "Could not update notification privacy on the host because notification permission is not granted."
                    .into(),
            );
        } else if self.push.existing_lookup_failed {
            self.push.existing_lookup_failed = false;
            self.push.existing_lookup_retries = 0;
            bridge::check_existing(self.push.inbox.clone(), self.waker.clone());
        }
    }

    pub(crate) fn push_existing_discovered(
        &mut self,
        result: Result<Option<ActiveSubscription>, String>,
    ) {
        match result {
            Ok(Some(active)) => {
                self.push.existing_lookup_failed = false;
                self.push.existing_lookup_retries = 0;
                if self.push.busy == PushBusy::Unsubscribing {
                    return;
                }
                self.push.active_subscription = Some(active);
                self.maybe_flush_hide_content_sync();
            }
            Ok(None) => {
                self.push.existing_lookup_failed = false;
                self.push.existing_lookup_retries = 0;
                if self.push.busy == PushBusy::Idle && self.push.subscribe_in_flight.is_none() {
                    self.push.active_subscription = None;
                    self.push.subscription_id = None;
                    self.push.hide_content_sync_needed = false;
                    self.push.confirmed_hide_content = self.push.hide_content;
                    storage::save_hide_content(self.push.hide_content);
                    storage::save_subscription_id(None);
                }
            }
            Err(message) => {
                log::warn!("[push] existing subscription lookup failed: {message}");
                self.push.existing_lookup_failed = true;
                if self.push.existing_lookup_retries < MAX_EXISTING_LOOKUP_RETRIES
                    && self.push.env.permission == PermissionState::Granted
                {
                    self.push.existing_lookup_retries += 1;
                    bridge::check_existing(self.push.inbox.clone(), self.waker.clone());
                } else if self.push.hide_content_sync_needed {
                    self.revert_unapplied_hide_content(format!(
                        "Could not update notification privacy on the host: {message}"
                    ));
                }
            }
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
                BridgeEvent::Existing(result) => self.push_existing_discovered(result),
                BridgeEvent::Subscribed(Ok(active)) => {
                    self.push.env.permission = PermissionState::Granted;
                    if self.push.busy == PushBusy::Subscribing {
                        self.push_browser_subscribed(active.subscription, active.origin);
                    }
                }
                BridgeEvent::Subscribed(Err((code, message))) => {
                    if self.push.busy != PushBusy::Subscribing {
                        continue;
                    }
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
                        self.push.error = Some(format!(
                            "Push notifications were disabled on the host, but browser cleanup failed: {message}"
                        ));
                    }
                    if self.push.busy == PushBusy::Unsubscribing {
                        self.push.busy = PushBusy::Idle;
                    }
                }
            }
        }
        true
    }
}
