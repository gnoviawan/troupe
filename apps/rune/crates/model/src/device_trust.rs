//! Pure state and formatting rules for device trust: pairing codes with expiry,
//! paired devices list (sorting, display states, live approval codes), and this
//! device's pending/rejected gate.
//!
//! Copy strings match `src/renderer/hooks/use-device-trust.ts` (`DEVICE_TRUST_COPY`)
//! for 1:1 parity with the React client.

use std::collections::{BTreeMap, BTreeSet};

use troupe_protocol::ws::{
    DeviceAccess, DeviceApproval, DeviceApprovedEvent, DevicePairedEvent, DevicePublic,
    DeviceRevokedEvent, PairingCreateReply,
};

/// Shared copy literals matching React's `DEVICE_TRUST_COPY`.
pub mod copy {
    pub const ADMIN_OFF: &str = "Turned off by your administrator";
    pub const ADMIN_VIEW_ONLY: &str = "Limited to view-only by your administrator";
    pub const PAIRING_NOT_ALLOWED: &str = "This device isn't allowed to pair new devices.";
    pub const PAIRING_UNAVAILABLE: &str =
        "Pairing is unavailable until a LAN listener or tunnel is running. While End-to-end encrypted relay only is on in Troupe Connect, sign in to Troupe Connect on the other device instead.";
    pub const PAIRING_RELAY_ONLY: &str =
        "End-to-end encrypted relay only (Troupe Connect > Advanced) keeps the tunnel off, so this computer cannot show a pairing code. To add a device, sign in to Troupe Connect on it.";
    pub const PAIRING_NETWORK_ERROR: &str =
        "Could not reach the server to create a pairing code.";
    pub const DEVICES_NOT_ALLOWED: &str = "This device isn't allowed to manage paired devices.";
    pub const DEVICES_LOAD_ERROR: &str = "Could not load paired devices.";
    pub const DEVICES_ACTION_ERROR: &str = "Could not update device trust. Try again.";
    pub const APPROVAL_CODE_INVALID: &str = "Approval code does not match.";
    pub const EMPTY_TITLE: &str = "No paired devices";
    pub const EMPTY_DESCRIPTION: &str = "Devices that scan a pairing QR code appear here.";
    pub const WAITING_TITLE: &str = "Waiting for approval";
    pub const WAITING_DESCRIPTION: &str =
        "Confirm this code matches on a trusted device, then approve access.";
    pub const REJECTED_TITLE: &str = "This device was not approved";
    pub const REJECTED_DESCRIPTION: &str =
        "This pairing request was rejected. Ask a trusted device for a new pairing code to try again.";
    pub const FULL_CONTROL_LABEL: &str = "Full control";
    pub const VIEW_ONLY_LABEL: &str = "View only";
    pub const THIS_DEVICE_BADGE: &str = "This device";
    pub const CHANGE_TO_FULL_CONTROL: &str = "Change to Full control";
    pub const CHANGE_TO_VIEW_ONLY: &str = "Change to View only";
    pub const SELF_VIEW_ONLY_CONFIRM_TITLE: &str = "Change this device to View only?";
    pub const SELF_VIEW_ONLY_CONFIRM_LABEL: &str = "Change this device to View only";
    pub const COMPAT_ACCESS_LOCKED: &str =
        "Legacy token clients keep their access. To change it, revoke this device, then sign in to Troupe Connect on it.";
    pub const STATE_PENDING: &str = "Pending approval";
    pub const STATE_APPROVED: &str = "Approved";
    pub const STATE_REVOKED: &str = "Revoked";
    pub const STATE_REJECTED: &str = "Rejected";
    pub const FULL_CONTROL_WARNING: &str =
        "This single-use link grants full control: prompt agents, run commands, and edit files. Share it only with devices you trust.";
    pub const VIEW_ONLY_WARNING: &str =
        "This single-use link grants view-only access to live sessions on this server. Share it only with devices you trust.";
    pub const LEGACY_COMPAT_WARNING: &str =
        "Legacy token client — rotate the server token to prevent re-enrollment.";
    pub const SECURE_CONTEXT_TITLE: &str = "Secure connection required for device pairing";
    pub const SECURE_CONTEXT_DESCRIPTION: &str =
        "Open Troupe over HTTPS or localhost to create a device key and pair this browser. Plain HTTP LAN pages cannot use WebCrypto device keys.";
    pub const CHECKING_REMOTE_POLICY: &str = "Checking remote access status…";
    pub const HOST_KEY_CHANGED_TITLE: &str = "Host key changed";
    pub const HOST_KEY_CHANGED_DESCRIPTION: &str =
        "This server's identity key no longer matches the device credential saved for it. Only continue if you reinstalled or reset this server. Pair this device again from a trusted device or enter the server access token.";
    pub const AUTH_UNAVAILABLE_TITLE: &str = "Device sign-in unavailable";
    pub const AUTH_UNAVAILABLE_DESCRIPTION: &str =
        "This device doesn't have a valid credential for this Troupe host. Scan a new pairing QR code from a trusted device or enter the server access token.";
}

/// Warning shown before THIS device lowers itself to view-only, which drops its
/// own full control (including managing paired devices). Matches React's
/// `formatSelfViewOnlyConfirmMessage`.
#[must_use]
pub fn self_view_only_confirm_message(name: &str) -> String {
    format!(
        "Warning: {name} is this device. Changing it to View only will reconnect your session and remove its full control, including managing paired devices. Only another full-control device can change it back."
    )
}

/// Authoritative administrator remote-access policy for device trust.
///
/// `Unresolved` fails closed until `/health` confirms the host's policy so
/// neither pairing nor device-management actions can run before resolution.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RemotePolicy {
    #[default]
    Unresolved,
    Off,
    ViewOnly,
    Unrestricted,
}

impl RemotePolicy {
    #[must_use]
    pub fn from_wire(raw: Option<&str>) -> Self {
        match raw {
            Some("off") => Self::Off,
            Some("view-only") => Self::ViewOnly,
            Some("unrestricted") => Self::Unrestricted,
            _ => Self::Unresolved,
        }
    }

    #[must_use]
    pub fn allows_device_trust(self) -> bool {
        matches!(self, Self::ViewOnly | Self::Unrestricted)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceTrustErrorKind {
    PolicyOff,
    NotAllowed,
    Unavailable,
    InvalidCode,
    Network,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorScope {
    Pairing,
    Devices,
    Action,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClassifiedError {
    pub kind: DeviceTrustErrorKind,
    pub message: &'static str,
}

/// Classify a host WS error code without trusting display text.
#[must_use]
pub fn classify_error(code: Option<&str>, scope: ErrorScope) -> ClassifiedError {
    match code {
        Some("REMOTE_POLICY_OFF") => ClassifiedError {
            kind: DeviceTrustErrorKind::PolicyOff,
            message: copy::ADMIN_OFF,
        },
        Some(
            "PAIRING_NOT_AUTHORIZED"
            | "DEVICE_MANAGEMENT_FORBIDDEN"
            | "forbidden"
            | "permission_denied",
        ) => ClassifiedError {
            kind: DeviceTrustErrorKind::NotAllowed,
            message: match scope {
                ErrorScope::Pairing => copy::PAIRING_NOT_ALLOWED,
                ErrorScope::Devices | ErrorScope::Action => copy::DEVICES_NOT_ALLOWED,
            },
        },
        Some("REMOTE_POLICY_VIEW_ONLY") => ClassifiedError {
            kind: DeviceTrustErrorKind::NotAllowed,
            message: copy::ADMIN_VIEW_ONLY,
        },
        Some("DEVICE_ACCESS_COMPAT_UNSUPPORTED") => ClassifiedError {
            kind: DeviceTrustErrorKind::NotAllowed,
            message: copy::COMPAT_ACCESS_LOCKED,
        },
        Some("PAIRING_UNAVAILABLE") => ClassifiedError {
            kind: DeviceTrustErrorKind::Unavailable,
            message: copy::PAIRING_UNAVAILABLE,
        },
        Some("DEVICE_APPROVAL_CODE_INVALID") => ClassifiedError {
            kind: DeviceTrustErrorKind::InvalidCode,
            message: copy::APPROVAL_CODE_INVALID,
        },
        _ => ClassifiedError {
            kind: DeviceTrustErrorKind::Network,
            message: match scope {
                ErrorScope::Pairing => copy::PAIRING_NETWORK_ERROR,
                ErrorScope::Devices => copy::DEVICES_LOAD_ERROR,
                ErrorScope::Action => copy::DEVICES_ACTION_ERROR,
            },
        },
    }
}

/// Format remaining pairing lifetime (`Expires in M:SS`), rounding up to whole
/// seconds as React's `formatPairingCountdown` does.
#[must_use]
pub fn format_pairing_countdown(remaining_ms: u64) -> String {
    let total_seconds = remaining_ms.div_ceil(1_000);
    let minutes = total_seconds / 60;
    let seconds = total_seconds % 60;
    format!("Expires in {minutes}:{seconds:02}")
}

/// Strip the `#pair=...` secret fragment for visible display beneath the QR.
#[must_use]
pub fn display_origin(url: &str) -> String {
    url.split('#').next().unwrap_or(url).to_owned()
}

/// Effective display state of one paired device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceDisplayState {
    Pending,
    Approved,
    Rejected,
    Revoked,
}

impl DeviceDisplayState {
    const fn sort_rank(self) -> u8 {
        match self {
            Self::Pending => 0,
            Self::Approved => 1,
            Self::Rejected => 2,
            Self::Revoked => 3,
        }
    }
}

#[must_use]
pub fn device_display_state(device: &DevicePublic) -> DeviceDisplayState {
    if device.revoked {
        return DeviceDisplayState::Revoked;
    }
    match device.approval {
        DeviceApproval::Pending => DeviceDisplayState::Pending,
        DeviceApproval::Rejected => DeviceDisplayState::Rejected,
        DeviceApproval::Approved => DeviceDisplayState::Approved,
    }
}

#[must_use]
pub const fn format_device_access(access: DeviceAccess) -> &'static str {
    match access {
        DeviceAccess::FullControl => copy::FULL_CONTROL_LABEL,
        DeviceAccess::ViewOnly => copy::VIEW_ONLY_LABEL,
    }
}

/// The access a "Change access" action switches an approved device to.
#[must_use]
pub const fn toggled_device_access(access: DeviceAccess) -> DeviceAccess {
    match access {
        DeviceAccess::FullControl => DeviceAccess::ViewOnly,
        DeviceAccess::ViewOnly => DeviceAccess::FullControl,
    }
}

/// Label of the "Change access" action for a device that currently has `access`.
#[must_use]
pub const fn format_change_access_action(access: DeviceAccess) -> &'static str {
    match access {
        DeviceAccess::FullControl => copy::CHANGE_TO_VIEW_ONLY,
        DeviceAccess::ViewOnly => copy::CHANGE_TO_FULL_CONTROL,
    }
}

/// Whether `device` is a legacy compatibility (token) client (React `isCompatDevice`). Its
/// legacy sockets bypass the host's registry-backed access guard, so the host refuses access
/// changes for it and Paired devices does not offer them.
#[must_use]
pub fn is_compat_device(device: &DevicePublic) -> bool {
    device.compat || device.origin == troupe_protocol::ws::DeviceOrigin::Compat
}

/// Whether administrator policy blocks changing a device with `access`: raising a
/// view-only device to full control is refused under a view-only policy.
#[must_use]
pub fn access_change_blocked(access: DeviceAccess, policy: RemotePolicy) -> bool {
    toggled_device_access(access) == DeviceAccess::FullControl && policy == RemotePolicy::ViewOnly
}

#[must_use]
pub const fn format_device_state(state: DeviceDisplayState) -> &'static str {
    match state {
        DeviceDisplayState::Pending => copy::STATE_PENDING,
        DeviceDisplayState::Approved => copy::STATE_APPROVED,
        DeviceDisplayState::Revoked => copy::STATE_REVOKED,
        DeviceDisplayState::Rejected => copy::STATE_REJECTED,
    }
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// Format a Unix-ms timestamp relative to `now_ms`, delegating dates older than
/// 24 hours to `format_date` (so the app can format in the local time zone /
/// locale, matching React's `toLocaleDateString`).
#[must_use]
pub fn format_device_last_seen_with(
    timestamp_ms: u64,
    now_ms: u64,
    format_date: impl FnOnce(u64) -> String,
) -> String {
    if timestamp_ms == 0 {
        return "Unknown".to_owned();
    }
    let diff = now_ms.saturating_sub(timestamp_ms);
    if diff < 60_000 {
        return "Just now".to_owned();
    }
    if diff < 3_600_000 {
        return format!("{}m ago", diff / 60_000);
    }
    if diff < 86_400_000 {
        return format!("{}h ago", diff / 3_600_000);
    }
    format_date(timestamp_ms)
}

/// Format a Unix-ms timestamp relative to `now_ms`, falling back to `Mon D, YYYY` (UTC).
#[must_use]
pub fn format_device_last_seen(timestamp_ms: u64, now_ms: u64) -> String {
    format_device_last_seen_with(timestamp_ms, now_ms, |ms| {
        let days = (ms / 86_400_000) as i64;
        let (year, month, day) = civil_from_days(days);
        let mon = MONTHS
            .get((month.saturating_sub(1)) as usize)
            .copied()
            .unwrap_or("Jan");
        format!("{mon} {day}, {year}")
    })
}

/// Howard Hinnant's civil-from-days algorithm (UTC, Unix epoch 1970-01-01 = 0).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);
    (year, m as u32, d as u32)
}

/// Sort devices: pending -> approved -> rejected -> revoked; current device first
/// within its group; newest `last_seen` first.
#[must_use]
pub fn sort_devices(devices: &[DevicePublic], current_device_id: Option<&str>) -> Vec<DevicePublic> {
    let mut out = devices.to_vec();
    out.sort_by(|a, b| {
        let rank_cmp = device_display_state(a)
            .sort_rank()
            .cmp(&device_display_state(b).sort_rank());
        if rank_cmp != std::cmp::Ordering::Equal {
            return rank_cmp;
        }
        if let Some(current) = current_device_id {
            let a_cur = a.id == current;
            let b_cur = b.id == current;
            if a_cur != b_cur {
                return b_cur.cmp(&a_cur);
            }
        }
        b.last_seen.cmp(&a.last_seen)
    });
    out
}

/// The host's pairing lifetime (`PAIRING_TTL_MS` on the server). A code's countdown never
/// exceeds it, whatever `expiresAt` says on this device's clock.
pub const PAIRING_TTL_MS: u64 = 120_000;

/// How long a just-minted code stays on this device's clock. `expires_at` is the host's clock:
/// a client clock ahead of the host sees it already past (less than a second left), and a zero
/// countdown would mint again on every reply, so the code keeps one host lifetime from receipt.
/// A client clock behind the host is capped at one host lifetime, so the code is never shown
/// past the host's own expiry.
#[must_use]
pub fn pairing_lifetime_ms(expires_at: u64, now_ms: u64) -> u64 {
    let computed = expires_at.saturating_sub(now_ms);
    if computed < 1_000 { PAIRING_TTL_MS } else { computed.min(PAIRING_TTL_MS) }
}

/// Lifecycle of the pairing QR/code panel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PairingStatus {
    #[default]
    Idle,
    Loading,
    Ready,
    Error,
    PolicyOff,
}

/// Pure model for the `pairing.create` panel with expiry countdown and
/// automatic regeneration.
#[derive(Clone, PartialEq, Eq)]
pub struct PairingModel {
    pub status: PairingStatus,
    pub requested_access: DeviceAccess,
    pub effective_access: DeviceAccess,
    pub url: Option<String>,
    /// The access level that minted `url`, so switching access never exposes a stale link.
    pub url_access: Option<DeviceAccess>,
    /// When the reply arrived on this device's MONOTONIC clock (ms). The countdown is
    /// `lifetime_ms` minus the monotonic time elapsed since, so moving the wall clock after
    /// receipt can never stretch (or shrink) a code past the host's own expiry.
    pub received_mono_ms: Option<u64>,
    /// The code's lifetime from receipt: [`pairing_lifetime_ms`] of the host's `expiresAt`
    /// against this device's wall clock at receipt (capped at one host lifetime).
    pub lifetime_ms: u64,
    pub remaining_ms: u64,
    pub regenerating: bool,
    pub error_kind: Option<DeviceTrustErrorKind>,
    pub error_message: Option<&'static str>,
    pub generation: u64,
}

impl std::fmt::Debug for PairingModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PairingModel")
            .field("status", &self.status)
            .field("requested_access", &self.requested_access)
            .field("effective_access", &self.effective_access)
            .field("url", &self.url.as_ref().map(|_| "<redacted>"))
            .field("url_access", &self.url_access)
            .field("received_mono_ms", &self.received_mono_ms)
            .field("lifetime_ms", &self.lifetime_ms)
            .field("remaining_ms", &self.remaining_ms)
            .field("regenerating", &self.regenerating)
            .field("error_kind", &self.error_kind)
            .field("error_message", &self.error_message)
            .field("generation", &self.generation)
            .finish()
    }
}

impl Default for PairingModel {
    fn default() -> Self {
        Self {
            status: PairingStatus::Idle,
            requested_access: DeviceAccess::FullControl,
            effective_access: DeviceAccess::FullControl,
            url: None,
            url_access: None,
            received_mono_ms: None,
            lifetime_ms: 0,
            remaining_ms: 0,
            regenerating: false,
            error_kind: None,
            error_message: None,
            generation: 0,
        }
    }
}

impl PairingModel {
    /// Resolve effective access against host write capability and administrator policy.
    /// Fails closed to `ViewOnly` whenever policy is not explicitly `Unrestricted`.
    #[must_use]
    pub fn resolve_access(&self, can_full_control: bool, remote_policy: RemotePolicy) -> DeviceAccess {
        if !can_full_control || remote_policy != RemotePolicy::Unrestricted {
            DeviceAccess::ViewOnly
        } else {
            self.requested_access
        }
    }

    #[must_use]
    pub fn display_origin(&self) -> Option<String> {
        self.url.as_deref().map(display_origin)
    }

    pub fn reset(&mut self) {
        // Advance generation so any in-flight `pairing.create` reply arriving after close is dropped.
        self.generation += 1;
        self.status = PairingStatus::Idle;
        self.url = None;
        self.url_access = None;
        self.received_mono_ms = None;
        self.lifetime_ms = 0;
        self.remaining_ms = 0;
        self.regenerating = false;
        self.error_kind = None;
        self.error_message = None;
    }

    /// The pairing panel unmounted (hidden, About left, Settings closed): drop the code like
    /// [`Self::reset`] and the access choice too, so the next panel starts at its default
    /// (React remounts `ServerQrPanel` with Full control, narrowed to View only when not
    /// permitted).
    pub fn unmount(&mut self) {
        self.reset();
        self.requested_access = DeviceAccess::FullControl;
    }

    pub fn set_policy_off(&mut self) {
        self.generation += 1;
        self.status = PairingStatus::PolicyOff;
        self.url = None;
        self.url_access = None;
        self.received_mono_ms = None;
        self.lifetime_ms = 0;
        self.remaining_ms = 0;
        self.regenerating = false;
        self.error_kind = Some(DeviceTrustErrorKind::PolicyOff);
        self.error_message = Some(copy::ADMIN_OFF);
    }

    /// Begin a `pairing.create` call and return the generation token used to drop stale replies.
    ///
    /// Switching access level or regenerating after expiry clears any existing URL
    /// immediately so a stale or expired link can never be shown or copied.
    pub fn begin_create(&mut self, effective_access: DeviceAccess) -> u64 {
        self.generation += 1;
        let same_valid_access = self.url.is_some()
            && self.url_access == Some(effective_access)
            && self.remaining_ms > 0;
        self.effective_access = effective_access;
        if same_valid_access {
            self.regenerating = true;
        } else {
            self.url = None;
            self.url_access = None;
            self.received_mono_ms = None;
        self.lifetime_ms = 0;
            self.remaining_ms = 0;
            self.status = PairingStatus::Loading;
            self.regenerating = false;
        }
        self.error_kind = None;
        self.error_message = None;
        self.generation
    }

    /// Apply a `pairing.create` reply if it matches the latest generation.
    ///
    /// `wall_ms` is this device's wall clock (compared with the host's `expiresAt` once, to
    /// size the lifetime); `mono_ms` is its monotonic clock, which [`Self::tick`] counts down on.
    pub fn apply_reply(
        &mut self,
        generation: u64,
        reply: PairingCreateReply,
        wall_ms: u64,
        mono_ms: u64,
    ) -> bool {
        if generation != self.generation {
            return false;
        }
        let lifetime = pairing_lifetime_ms(reply.expires_at, wall_ms);
        self.remaining_ms = lifetime;
        self.lifetime_ms = lifetime;
        self.received_mono_ms = Some(mono_ms);
        self.url = Some(reply.url);
        self.url_access = Some(self.effective_access);
        self.regenerating = false;
        self.error_kind = None;
        self.error_message = None;
        self.status = PairingStatus::Ready;
        true
    }

    /// Apply a `pairing.create` error if it matches the latest generation.
    pub fn apply_error(&mut self, generation: u64, code: Option<&str>) -> bool {
        if generation != self.generation {
            return false;
        }
        let classified = classify_error(code, ErrorScope::Pairing);
        self.url = None;
        self.url_access = None;
        self.received_mono_ms = None;
        self.lifetime_ms = 0;
        self.remaining_ms = 0;
        self.regenerating = false;
        self.error_kind = Some(classified.kind);
        self.error_message = Some(classified.message);
        self.status = if classified.kind == DeviceTrustErrorKind::PolicyOff {
            PairingStatus::PolicyOff
        } else {
            PairingStatus::Error
        };
        true
    }

    /// Advance the expiry countdown at `mono_ms` on this device's monotonic clock. Returns
    /// `true` when the active pairing code reached zero and the caller should regenerate a
    /// fresh code. It keeps counting while a New code request is in flight: the host rejects
    /// the old code at its expiry whether or not the new one has arrived.
    pub fn tick(&mut self, mono_ms: u64) -> bool {
        if self.status != PairingStatus::Ready {
            return false;
        }
        let Some(received) = self.received_mono_ms else {
            return false;
        };
        let elapsed = mono_ms.saturating_sub(received);
        let next = self.lifetime_ms.saturating_sub(elapsed);
        self.remaining_ms = next;
        next == 0
    }
}

/// Pure model for the paired devices list, live pending approval codes, and
/// row-level trust actions.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeviceListModel {
    pub devices: Vec<DevicePublic>,
    pub loading: bool,
    pub refreshing: bool,
    pub has_loaded: bool,
    pub list_generation: u64,
    pub error_kind: Option<DeviceTrustErrorKind>,
    pub error_message: Option<&'static str>,
    pub busy_device_ids: BTreeSet<String>,
    pub action_error: Option<(String, &'static str)>,
    pub current_device_id: Option<String>,
    /// This device's access as the host reported it at sign-in, for when its row
    /// is not in the loaded list.
    pub current_device_access: Option<DeviceAccess>,
    /// Six-digit human comparison codes received via `device.paired` events.
    pub pending_approval_codes: BTreeMap<String, String>,
}

impl DeviceListModel {
    #[must_use]
    pub fn sorted_devices(&self) -> Vec<DevicePublic> {
        sort_devices(&self.devices, self.current_device_id.as_deref())
    }

    #[must_use]
    pub fn is_busy(&self, device_id: &str) -> bool {
        self.busy_device_ids.contains(device_id)
    }

    /// Policy no longer permits the list: drop its rows and its loaded mark, so the next
    /// permitted load starts fresh (React's disabled query has no data).
    pub fn clear(&mut self) {
        self.list_generation += 1;
        self.devices.clear();
        self.has_loaded = false;
        self.loading = false;
        self.refreshing = false;
        self.busy_device_ids.clear();
        self.action_error = None;
        self.error_kind = None;
        self.error_message = None;
    }

    pub fn set_policy_off(&mut self) {
        self.clear();
        self.error_kind = Some(DeviceTrustErrorKind::PolicyOff);
        self.error_message = Some(copy::ADMIN_OFF);
    }

    pub fn begin_load(&mut self) -> u64 {
        self.list_generation += 1;
        if self.has_loaded {
            self.refreshing = true;
        } else {
            self.loading = true;
        }
        self.error_kind = None;
        self.error_message = None;
        self.list_generation
    }

    pub fn apply_list_ok(&mut self, generation: u64, devices: Vec<DevicePublic>) -> bool {
        if generation != self.list_generation {
            return false;
        }
        self.has_loaded = true;
        self.loading = false;
        self.refreshing = false;
        self.error_kind = None;
        self.error_message = None;
        self.devices = devices;
        true
    }

    pub fn apply_list_err(&mut self, generation: u64, code: Option<&str>) -> bool {
        if generation != self.list_generation {
            return false;
        }
        let classified = classify_error(code, ErrorScope::Devices);
        self.loading = false;
        self.refreshing = false;
        self.error_kind = Some(classified.kind);
        self.error_message = Some(classified.message);
        true
    }

    pub fn begin_action(&mut self, device_id: &str) {
        self.busy_device_ids.insert(device_id.to_owned());
        self.clear_action_error(device_id);
    }

    /// Drop `device_id`'s refusal. Another device's stays (React `runAction`), so a batch such
    /// as Remove all keeps each failure until that device is tried again.
    fn clear_action_error(&mut self, device_id: &str) {
        if self.action_error.as_ref().is_some_and(|(id, _)| id == device_id) {
            self.action_error = None;
        }
    }

    /// Put a device the host returned (a `devices.set_access` reply) into its row at once, so
    /// the row's access label and change-access target flip before the list refresh lands.
    pub fn apply_device_update(&mut self, device: DevicePublic) {
        if let Some(row) = self.devices.iter_mut().find(|row| row.id == device.id) {
            *row = device;
        }
    }

    pub fn apply_action_ok(&mut self, device_id: &str) {
        self.busy_device_ids.remove(device_id);
        self.clear_action_error(device_id);
        self.pending_approval_codes.remove(device_id);
    }

    pub fn apply_action_err(&mut self, device_id: &str, code: Option<&str>) {
        let classified = classify_error(code, ErrorScope::Action);
        self.busy_device_ids.remove(device_id);
        self.action_error = Some((device_id.to_owned(), classified.message));
    }

    pub fn on_device_paired(&mut self, event: &DevicePairedEvent) {
        if let Some(code) = event.approval_code.as_deref().filter(|c| !c.is_empty()) {
            self.pending_approval_codes
                .insert(event.device.id.clone(), code.to_owned());
        }
    }

    pub fn on_device_approved(&mut self, event: &DeviceApprovedEvent) {
        self.pending_approval_codes.remove(&event.device_id);
    }

    pub fn on_device_revoked(&mut self, event: &DeviceRevokedEvent) {
        self.pending_approval_codes.remove(&event.device_id);
    }
}

/// Full-screen approval / device-trust recovery gate for THIS client.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ThisDeviceGate {
    #[default]
    None,
    Waiting {
        approval_code: Option<String>,
        cancelling: bool,
    },
    Rejected,
    HostKeyChanged,
    AuthUnavailable,
}

impl ThisDeviceGate {
    pub fn enter_waiting(&mut self, approval_code: Option<String>) {
        let next_code = match (approval_code, &*self) {
            (Some(code), _) if !code.is_empty() => Some(code),
            (None, Self::Waiting { approval_code: existing, .. }) => existing.clone(),
            _ => None,
        };
        *self = Self::Waiting {
            approval_code: next_code,
            cancelling: false,
        };
    }

    pub fn enter_rejected(&mut self) {
        *self = Self::Rejected;
    }

    pub fn enter_host_key_changed(&mut self) {
        *self = Self::HostKeyChanged;
    }

    pub fn enter_auth_unavailable(&mut self) {
        *self = Self::AuthUnavailable;
    }

    /// Clear a stale Waiting gate when a terminal non-rejection failure halts
    /// the link so underlying token/re-pair recovery is not obscured.
    pub fn clear_waiting(&mut self) {
        if matches!(self, Self::Waiting { .. }) {
            *self = Self::None;
        }
    }

    pub fn clear_on_authenticated(&mut self) {
        if matches!(
            self,
            Self::Waiting { .. } | Self::HostKeyChanged | Self::AuthUnavailable
        ) {
            *self = Self::None;
        }
    }
}

#[cfg(test)]
#[path = "device_trust_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "device_trust_props_tests.rs"]
mod props_tests;
