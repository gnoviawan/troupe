//! Push UI state model, copy constants, status state machine, and privacy-safe notice formatting.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use troupe_protocol::ws::PushSubscription;

use model::notify::chat::{self, Event as ChatEvent};
use model::notify::{Notice, Target};

use crate::offline_chat_cache::{self, ChatCacheStore};
use crate::push_deep_link::PendingDeepLink;
use crate::push_platform::{DeepLink, Inbox};
use crate::push_storage::{self, KeyValueStore};

pub const PUSH_MOVE_CONFIRM: &str = "push-move-confirm";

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

pub fn other_host_push_message(host_name: &str) -> String {
    format!(
        "Push notifications are on for {host_name} in this browser. Turn on to move push notifications here."
    )
}

pub fn move_push_confirm_message(host_name: &str) -> String {
    format!(
        "Push notifications are on for {host_name} in this browser. Move push notifications here? This turns off push notifications for {host_name} on this browser."
    )
}

pub fn superseded_push_message(host_name: &str) -> String {
    format!(
        "Push notifications are off here because push was moved to {host_name} in this browser."
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PushHostRef {
    pub host_id: String,
    pub host_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PushMoveConfirm {
    pub other_host: PushHostRef,
    pub vapid_key: String,
    pub old_endpoint: String,
}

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
    pub application_server_key: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SubscribeKind {
    Initial,
    PrivacyUpdate,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SubscribeOp {
    pub kind: SubscribeKind,
    pub generation: u64,
    pub sent_hide_content: bool,
    pub sent_endpoint: String,
    pub sent_public_key: Option<String>,
}

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub(crate) enum BridgeEvent {
    Permission(PermissionState),
    Existing(Result<Option<ActiveSubscription>, String>),
    Subscribed(Result<ActiveSubscription, (String, String, Option<String>)>),
    Unsubscribed(Result<(), String>),
    DeepLink(DeepLink),
}

pub struct PushUi {
    pub env: PushEnvironment,
    pub approval: DeviceApproval,
    pub busy: PushBusy,
    /// User-desired privacy preference (immediate on native and unsubscribed web).
    pub hide_content: bool,
    /// Host-confirmed `hideContent` for the active web subscription (`None` until the host
    /// explicitly acknowledges a `push.subscribe` in this session, or after an ambiguous write).
    pub confirmed_hide_content: Option<bool>,
    pub subscription_id: Option<String>,
    pub subscription_endpoint: Option<String>,
    pub active_subscription: Option<ActiveSubscription>,
    pub active_other_host: Option<PushHostRef>,
    pub superseded_by: Option<PushHostRef>,
    pub pending_move_confirm: Option<PushMoveConfirm>,
    pub error: Option<String>,
    pub pending_deep_link: Option<PendingDeepLink>,
    pub last_navigation: Option<String>,
    pub(crate) store: Arc<dyn KeyValueStore>,
    pub(crate) chat_cache: Arc<dyn ChatCacheStore>,
    pub(crate) last_synced_host_id: Option<String>,
    pub(crate) permission_pending: bool,
    pub(crate) pending_vapid_key: Option<String>,
    pub(crate) pending_public_key: Option<String>,
    pub(crate) replace_other_host_endpoint: Option<String>,
    pub(crate) generation: u64,
    pub(crate) hide_content_sync_needed: bool,
    pub(crate) existing_lookup_failed: bool,
    pub(crate) existing_lookup_retries: u8,
    pub(crate) unsubscribe_pending: bool,
    pub(crate) subscribe_in_flight: Option<SubscribeOp>,
    pub(crate) inbox: Inbox,
}

impl Default for PushUi {
    fn default() -> Self {
        Self {
            env: PushEnvironment::default(),
            approval: DeviceApproval::Unknown,
            busy: PushBusy::Idle,
            hide_content: true,
            confirmed_hide_content: None,
            subscription_id: None,
            subscription_endpoint: None,
            active_subscription: None,
            active_other_host: None,
            superseded_by: None,
            pending_move_confirm: None,
            error: None,
            pending_deep_link: None,
            last_navigation: None,
            store: push_storage::default_store(),
            chat_cache: offline_chat_cache::default_chat_cache(),
            last_synced_host_id: None,
            permission_pending: false,
            pending_vapid_key: None,
            pending_public_key: None,
            replace_other_host_endpoint: None,
            generation: 0,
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

    /// Checkbox value shown to the user. Native desktop and unsubscribed web show the immediate
    /// local preference; subscribed web shows ONLY what the host has confirmed it stored.
    pub fn displayed_hide_content(&self) -> bool {
        if !self.env.is_web || self.subscription_id.is_none() {
            return self.hide_content;
        }
        self.confirmed_hide_content.unwrap_or(false)
    }

    /// True while subscribed on web and the host has not yet confirmed the desired privacy choice.
    pub fn is_hide_content_pending(&self) -> bool {
        if !self.env.is_web || self.subscription_id.is_none() {
            return false;
        }
        self.confirmed_hide_content != Some(self.hide_content)
            || self.hide_content_sync_needed
            || self
                .subscribe_in_flight
                .as_ref()
                .is_some_and(|op| op.kind == SubscribeKind::PrivacyUpdate)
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
        id: None,
    }
}

pub(crate) fn device_approval_from_error(code: &str) -> Option<DeviceApproval> {
    match code {
        "DEVICE_PENDING" => Some(DeviceApproval::Pending),
        "DEVICE_REJECTED" => Some(DeviceApproval::Rejected),
        "DEVICE_REVOKED" => Some(DeviceApproval::Revoked),
        "AUTH_NOT_A_DEVICE" => Some(DeviceApproval::NotADevice),
        _ => None,
    }
}

/// True only for host rejections guaranteed to happen BEFORE `push.json` is written.
/// Validation errors (`PUSH_INVALID_*`, `PUSH_TOO_LARGE`) and rate/policy/auth rejections happen
/// pre-write in `src-tauri/src/web/push/subscriptions.rs`; storage/transport/unknown errors stay
/// ambiguous because the host may have applied the write.
pub(crate) fn is_definite_prewrite_rejection(code: &str) -> bool {
    matches!(
        code,
        "DEVICE_PENDING"
            | "DEVICE_REJECTED"
            | "DEVICE_REVOKED"
            | "AUTH_NOT_A_DEVICE"
            | "AUTH_REVOKED"
            | "AUTH_NOT_APPROVED"
            | "FORBIDDEN"
            | "UNAUTHORIZED"
            | "RATE_LIMITED"
            | "PUSH_RATE_LIMITED"
            | "INVALID_PARAMS"
            | "INVALID_PAYLOAD"
            | "PUSH_INVALID"
            | "PUSH_TOO_LARGE"
            | "PUSH_INVALID_ENDPOINT"
            | "PUSH_INVALID_P256DH"
            | "PUSH_INVALID_AUTH"
            | "PUSH_INVALID_ORIGIN"
            | "PUSH_INVALID_EXPIRATION"
            | "PUSH_LIMIT"
            | "POLICY_DISABLED"
            | "AUTH_HOST_UNKNOWN"
            | "AUTH_UNAVAILABLE"
    )
}
