//! Settings → About → Connect another device on the web client (`ServerQrPanel`).
//!
//! The card mints a single-use link with `pairing.create`. The host picks the LAN or tunnel
//! route, or it answers `PAIRING_UNAVAILABLE`. This card does not build a `#token=` share URL.
//! The desktop Tunnel address card still uses `settings_server::qr_panel`.
//!
//! Logs name the access and the error code. They never include the pairing URL.

use rune::{El, Tx, col, el, icon, row, text};
use theme::Tokens;
use troupe_protocol::ws::{
    DeviceAccess, PairingCreatePayload, PairingCreateReply, WsError, WsRequestType,
};
use ui::settings::segmented;
use ui::type_::{mono, sans};
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;
use crate::sync::Pending;

const ADMIN_OFF: &str = "Turned off by your administrator";
const ADMIN_VIEW_ONLY: &str = "Limited to view-only by your administrator";
const NOT_ALLOWED: &str = "This device isn't allowed to pair new devices.";
const UNAVAILABLE: &str = "Pairing is unavailable until a LAN listener or tunnel is running.";
const NETWORK: &str = "Could not reach the server to create a pairing code.";
const FULL_WARNING: &str = "This single-use link grants full control: prompt agents, run commands, and edit files. Share it only with devices you trust.";
const VIEW_WARNING: &str = "This single-use link grants view-only access to live sessions on this server. Share it only with devices you trust.";
const QR_SIDE: f32 = 160.0;
const QR_SCALE: usize = 8;
/// Host pairing lifetime (`PAIRING_TTL_MS` in the server). A client clock ahead of the host
/// makes `expires_at` look past, and a zero lifetime would mint a new code on every reply.
const PAIRING_TTL_MS: u64 = 120_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Status {
    #[default]
    Idle,
    Checking,
    PolicyOff,
    Loading,
    Ready,
    Error,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    PolicyOff,
    NotAllowed,
    Unavailable,
    Network,
}

#[derive(Default)]
pub(crate) struct PairingUi {
    pub(crate) generation: u64,
    pub(crate) in_flight: bool,
    pub(crate) requested: Option<DeviceAccess>,
    pub(crate) pending_access: Option<DeviceAccess>,
    pub(crate) minted: Option<DeviceAccess>,
    pub(crate) status: Status,
    /// The pairing URL. The fragment is the secret. Visible text uses `display_origin`.
    pub(crate) url: Option<String>,
    pub(crate) display_origin: Option<String>,
    pub(crate) ttl_ms: u64,
    pub(crate) received_at: f64,
    pub(crate) remaining_ms: u64,
    pub(crate) regenerating: bool,
    pub(crate) error_kind: Option<Kind>,
    pub(crate) error_message: Option<String>,
    pub(crate) qr: Option<rune::Pixels>,
    pub(crate) copied_until: f64,
}

fn glyph(name: &str) -> &'static rune::Icon {
    theme::icons::named(name).unwrap_or(&theme::icons::X)
}

fn unix_ms() -> u64 {
    // `editor_host::epoch_ms` uses `Date.now` on wasm. `SystemTime::now` is not a supported clock there.
    crate::editor_host::epoch_ms().max(0.0) as u64
}

fn countdown(remaining_ms: u64) -> String {
    let total = remaining_ms.saturating_add(999) / 1000;
    format!("Expires in {}:{:02}", total / 60, total % 60)
}

fn display_origin(url: &str) -> String {
    url.split('#').next().unwrap_or(url).to_owned()
}

fn qr_pixels(url: &str) -> Option<rune::Pixels> {
    let (side, dark) = model::setup::share::qr_modules(url)?;
    let pixels = rune::Pixels::new();
    let px = (side * QR_SCALE) as u32;
    pixels.set(px, px, model::setup::share::qr_rgba(side, &dark, QR_SCALE));
    Some(pixels)
}

fn classify(code: Option<&str>) -> (Kind, &'static str) {
    match code {
        Some("REMOTE_POLICY_OFF") => (Kind::PolicyOff, ADMIN_OFF),
        Some(
            "PAIRING_NOT_AUTHORIZED"
            | "DEVICE_MANAGEMENT_FORBIDDEN"
            | "forbidden"
            | "permission_denied",
        ) => (Kind::NotAllowed, NOT_ALLOWED),
        Some("PAIRING_UNAVAILABLE") => (Kind::Unavailable, UNAVAILABLE),
        _ => (Kind::Network, NETWORK),
    }
}

fn pairing_visible(s: &State) -> bool {
    crate::settings_about::is_web(s)
        && s.overlays.is_open(crate::settings_view::APP)
        && s.settings_ui.page == Some("about")
}

fn can_full(s: &State) -> bool {
    s.about.allow_writes && s.remote_writes_allowed()
}

fn effective_access(s: &State) -> DeviceAccess {
    if can_full(s) {
        s.about
            .pairing
            .requested
            .unwrap_or(DeviceAccess::FullControl)
    } else {
        DeviceAccess::ViewOnly
    }
}

impl State {
    /// Mint a pairing code when the About card is open and the policy allows it.
    /// A live code, a request already on the wire, or an error the user has not retried stays put.
    pub(crate) fn ensure_pairing(&mut self) {
        if !pairing_visible(self) || self.about.config.is_none() {
            return;
        }
        match self.first_run.remote_policy.as_deref() {
            Some("off") => {
                self.pairing_hold(Status::PolicyOff);
                return;
            }
            Some("unrestricted" | "view-only") => {}
            _ => {
                self.pairing_hold(Status::Checking);
                return;
            }
        }
        let access = effective_access(self);
        let live = self.about.pairing.status == Status::Ready
            && self.about.pairing.minted == Some(access)
            && self.about.pairing.url.is_some()
            && !self.pairing_expired();
        if live
            || (self.about.pairing.in_flight && self.about.pairing.pending_access == Some(access))
        {
            return;
        }
        if self.about.pairing.status == Status::Error
            && self.about.pairing.pending_access == Some(access)
        {
            return;
        }
        self.pairing_send(access, false);
    }

    pub(crate) fn set_pairing_access(&mut self, access: DeviceAccess) {
        if access == DeviceAccess::FullControl && !can_full(self) {
            return;
        }
        self.about.pairing.requested = Some(access);
        self.about.pairing.copied_until = 0.0;
        self.pairing_send(effective_access(self), false);
    }

    pub(crate) fn retry_pairing(&mut self) {
        self.pairing_send(effective_access(self), false);
    }

    pub(crate) fn refresh_pairing_code(&mut self) {
        if self.about.pairing.regenerating {
            return;
        }
        let Some(access) = self.about.pairing.minted else {
            return;
        };
        self.pairing_send(access, true);
    }

    pub(crate) fn copy_pairing_link(&mut self, tx: &mut Tx) {
        if self.about.pairing.status != Status::Ready {
            return;
        }
        let Some(url) = self.about.pairing.url.clone() else {
            return;
        };
        tx.copy(url);
        let access = self
            .about
            .pairing
            .minted
            .map(DeviceAccess::as_str)
            .unwrap_or("view-only");
        log::info!("[ServerQrPanel] copied pairing link (access={access})");
        self.about.pairing.copied_until = self.now + 1.5;
    }

    /// Settings left the About page or closed. Drop the secret and ignore a late reply.
    pub(crate) fn pairing_closed(&mut self) {
        self.pairing_hold(Status::Idle);
    }

    pub(crate) fn pairing_replied(
        &mut self,
        generation: u64,
        result: Result<Option<serde_json::Value>, WsError>,
    ) {
        if generation != self.about.pairing.generation {
            return;
        }
        self.about.pairing.in_flight = false;
        self.about.pairing.regenerating = false;
        let access = self
            .about
            .pairing
            .pending_access
            .unwrap_or(DeviceAccess::ViewOnly);
        match result {
            Ok(Some(value)) => match serde_json::from_value::<PairingCreateReply>(value) {
                Ok(reply) => self.pairing_ready(access, &reply),
                Err(_) => self.pairing_failed(None),
            },
            Ok(None) => self.pairing_failed(None),
            Err(err) => self.pairing_failed(Some(err.code)),
        }
    }

    /// Countdown, copy label, and expiry. Returns true when the card's text changed.
    pub(crate) fn pairing_tick(&mut self, tx: &mut Tx) -> bool {
        if !pairing_visible(self) {
            let active = self.about.pairing.in_flight
                || self.about.pairing.url.is_some()
                || self.about.pairing.status != Status::Idle;
            if active {
                self.pairing_hold(Status::Idle);
                return true;
            }
            return false;
        }
        // A reopen leaves the card Idle until this tick: about_opened ran before the overlay existed.
        if self.about.pairing.status == Status::Idle && self.about.config.is_some() {
            self.ensure_pairing();
            return true;
        }
        // Write admission can change while a code is live. The selector follows the new access;
        // the old code must not stay copyable.
        if self.about.pairing.minted.is_some()
            && self.about.pairing.minted != Some(effective_access(self))
        {
            self.ensure_pairing();
            return true;
        }
        let mut changed = false;
        if self.about.pairing.copied_until > 0.0 {
            if self.now >= self.about.pairing.copied_until {
                self.about.pairing.copied_until = 0.0;
                changed = true;
            } else {
                tx.wake_at(self.about.pairing.copied_until);
            }
        }
        if self.about.pairing.status == Status::Ready
            && self.about.pairing.url.is_some()
            && !self.about.pairing.regenerating
        {
            let elapsed = ((self.now - self.about.pairing.received_at).max(0.0) * 1000.0) as u64;
            let remaining = self.about.pairing.ttl_ms.saturating_sub(elapsed);
            let prev = self.about.pairing.remaining_ms.saturating_add(999) / 1000;
            let next = remaining.saturating_add(999) / 1000;
            self.about.pairing.remaining_ms = remaining;
            if remaining == 0 {
                let access = self.about.pairing.minted.unwrap_or(DeviceAccess::ViewOnly);
                log::info!("[ServerQrPanel] pairing code expired");
                self.pairing_send(access, false);
                changed = true;
            } else {
                if next != prev {
                    changed = true;
                }
                tx.wake_at(self.now + 1.0);
            }
        }
        changed
    }

    fn pairing_expired(&self) -> bool {
        self.about.pairing.url.is_none()
            || ((self.now - self.about.pairing.received_at).max(0.0) * 1000.0) as u64
                >= self.about.pairing.ttl_ms
    }

    fn pairing_hold(&mut self, status: Status) {
        let dirty = self.about.pairing.in_flight
            || self.about.pairing.url.is_some()
            || self.about.pairing.qr.is_some()
            || self.about.pairing.status != status;
        if !dirty {
            return;
        }
        if self.about.pairing.in_flight {
            self.about.pairing.generation += 1;
        }
        self.about.pairing.in_flight = false;
        self.about.pairing.regenerating = false;
        self.about.pairing.url = None;
        self.about.pairing.qr = None;
        self.about.pairing.display_origin = None;
        self.about.pairing.minted = None;
        self.about.pairing.error_kind = None;
        self.about.pairing.error_message = None;
        self.about.pairing.remaining_ms = 0;
        self.about.pairing.status = status;
    }

    fn pairing_send(&mut self, access: DeviceAccess, keep_url: bool) {
        let keep = keep_url
            && self.about.pairing.url.is_some()
            && self.about.pairing.minted == Some(access);
        if keep {
            self.about.pairing.regenerating = true;
        } else {
            self.about.pairing.url = None;
            self.about.pairing.qr = None;
            self.about.pairing.display_origin = None;
            self.about.pairing.minted = None;
            self.about.pairing.regenerating = false;
            self.about.pairing.remaining_ms = 0;
            self.about.pairing.status = Status::Loading;
        }
        self.about.pairing.error_kind = None;
        self.about.pairing.error_message = None;
        self.about.pairing.copied_until = 0.0;
        self.about.pairing.generation += 1;
        self.about.pairing.in_flight = true;
        self.about.pairing.pending_access = Some(access);
        let payload = serde_json::to_value(PairingCreatePayload { access })
            .unwrap_or_else(|_| serde_json::json!({ "access": access.as_str() }));
        self.command(
            WsRequestType::PairingCreate,
            payload,
            Pending::Pairing(self.about.pairing.generation),
        );
    }

    fn pairing_ready(&mut self, access: DeviceAccess, reply: &PairingCreateReply) {
        if !matches!(
            self.first_run.remote_policy.as_deref(),
            Some("unrestricted" | "view-only")
        ) {
            self.pairing_hold(Status::Checking);
            return;
        }
        let now_ms = unix_ms();
        let computed = reply.expires_at.saturating_sub(now_ms);
        // The code was just minted. If this clock is ahead of the host, `expires_at` is already
        // past and the next tick would mint again at once. Keep one host lifetime from receipt.
        let ttl = if computed < 1_000 {
            PAIRING_TTL_MS
        } else {
            computed.min(PAIRING_TTL_MS)
        };
        let origin = display_origin(&reply.url);
        self.about.pairing.qr = qr_pixels(&reply.url);
        self.about.pairing.display_origin = Some(origin);
        self.about.pairing.url = Some(reply.url.clone());
        self.about.pairing.minted = Some(access);
        self.about.pairing.ttl_ms = ttl;
        self.about.pairing.received_at = self.now;
        self.about.pairing.remaining_ms = ttl;
        self.about.pairing.status = Status::Ready;
        log::info!(
            "[ServerQrPanel] pairing.create succeeded (access={})",
            access.as_str()
        );
    }

    fn pairing_failed(&mut self, code: Option<String>) {
        let (kind, message) = classify(code.as_deref());
        log::warn!(
            "[ServerQrPanel] pairing.create failed (kind={}, code={})",
            kind_name(kind),
            code.as_deref().unwrap_or("none")
        );
        if kind == Kind::PolicyOff {
            self.pairing_hold(Status::PolicyOff);
            return;
        }
        self.about.pairing.url = None;
        self.about.pairing.qr = None;
        self.about.pairing.display_origin = None;
        self.about.pairing.minted = None;
        self.about.pairing.remaining_ms = 0;
        self.about.pairing.error_kind = Some(kind);
        self.about.pairing.error_message = Some(message.to_owned());
        self.about.pairing.status = Status::Error;
    }
}

fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::PolicyOff => "policy-off",
        Kind::NotAllowed => "not-allowed",
        Kind::Unavailable => "unavailable",
        Kind::Network => "network",
    }
}

fn button_h(phone: bool) -> f32 {
    if phone { 44.0 } else { 32.0 }
}

fn checking(t: &'static Tokens) -> El {
    let c = &t.colors;
    row()
        .key("server-qr-checking")
        .w_full()
        .py(24.0)
        .gap(8.0)
        .center()
        .child(
            ui::Spinner::new()
                .size(16.0)
                .label("Checking remote access policy")
                .build(c.muted_foreground, false),
        )
}

fn policy_off(t: &'static Tokens, phone: bool) -> El {
    let c = &t.colors;
    col()
        .key("server-qr-policy")
        .w_full()
        .gap(10.0)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .px(12.0)
                .py(10.0)
                .radius(6.0)
                .fill(c.muted.alpha(0.5))
                .border(1.0, c.border)
                .items_start()
                .child(
                    icon(glyph("AlertCircle"), 16.0)
                        .color(c.muted_foreground)
                        .mt(2.0)
                        .a11y_hidden(),
                )
                .child(
                    text(ADMIN_OFF)
                        .font(sans(12.0, 400.0, 16.0))
                        .color(c.muted_foreground)
                        .wrap()
                        .grow(1.0)
                        .min_w(0.0),
                ),
        )
        .child(
            Button::new("Copy link")
                .variant(ButtonVariant::Secondary)
                .size(ButtonSize::Xs)
                .icon(glyph("Copy"))
                .disabled(true)
                .build(t)
                .key("server-copy-link")
                .label("Copy server link")
                .w_full()
                .h(button_h(phone)),
        )
}

fn access_row(s: &State, t: &'static Tokens) -> El {
    let c = &t.colors;
    let full = can_full(s);
    let access = effective_access(s);
    let chosen = usize::from(access == DeviceAccess::FullControl);
    let locked = s.about.pairing.error_kind == Some(Kind::NotAllowed);
    let selector = segmented(
        t,
        "server-qr-access",
        "Device access",
        &[("View only", None), ("Full control", None)],
        chosen,
        false,
        move |idx, item| {
            let item = item.key(if idx == 0 {
                "server-qr-access-view"
            } else {
                "server-qr-access-full"
            });
            if locked || (idx == 1 && !full) {
                item.disabled(true).opacity(0.45)
            } else {
                let next = if idx == 1 {
                    DeviceAccess::FullControl
                } else {
                    DeviceAccess::ViewOnly
                };
                item.on_press(move |s: &mut State| s.set_pairing_access(next))
            }
        },
    );
    row()
        .key("server-qr-access-row")
        .w_full()
        .items_center()
        .justify_between()
        .gap(8.0)
        .child(
            text("Access")
                .font(sans(12.0, 500.0, 16.0))
                .color(c.foreground),
        )
        .child(selector)
}

fn alert(t: &'static Tokens, message: &str) -> El {
    let c = &t.colors;
    row()
        .key("server-qr-alert")
        .role("alert")
        .w_full()
        .gap(8.0)
        .px(12.0)
        .py(8.0)
        .radius(6.0)
        .fill(c.destructive.alpha(0.1))
        .border(1.0, c.destructive.alpha(0.3))
        .items_start()
        .child(
            icon(glyph("AlertCircle"), 16.0)
                .color(c.destructive)
                .mt(2.0)
                .a11y_hidden(),
        )
        .child(
            text(message.to_owned())
                .font(sans(14.0, 400.0, 20.0))
                .color(c.destructive)
                .wrap()
                .grow(1.0)
                .min_w(0.0),
        )
}

fn loading(s: &State, t: &'static Tokens) -> El {
    let c = &t.colors;
    col()
        .key("server-qr-loading")
        .w_full()
        .gap(10.0)
        .child(access_row(s, t))
        .child(
            row().w_full().py(24.0).center().child(
                ui::Spinner::new()
                    .size(16.0)
                    .label("Creating pairing code")
                    .build(c.muted_foreground, false),
            ),
        )
}

fn error_panel(s: &State, t: &'static Tokens) -> El {
    let message = s
        .about
        .pairing
        .error_message
        .clone()
        .unwrap_or_else(|| NETWORK.to_owned());
    let retry = matches!(
        s.about.pairing.error_kind,
        Some(Kind::Unavailable | Kind::Network)
    );
    let mut panel = col()
        .key("server-qr-error")
        .w_full()
        .gap(10.0)
        .child(access_row(s, t))
        .child(alert(t, &message));
    if retry {
        panel = panel.child(
            Button::new("Try again")
                .variant(ButtonVariant::Outline)
                .size(ButtonSize::Xs)
                .build(t)
                .key("server-qr-retry")
                .self_start()
                .on_press(|s: &mut State| s.retry_pairing()),
        );
    }
    panel
}

fn ready(s: &State, t: &'static Tokens, phone: bool) -> El {
    let c = &t.colors;
    let access = s.about.pairing.minted.unwrap_or(DeviceAccess::ViewOnly);
    let copied = s.about.pairing.copied_until > s.now;
    let mut panel = col()
        .key("server-qr-panel")
        .w_full()
        .gap(10.0)
        .child(access_row(s, t));
    if let Some(qr) = &s.about.pairing.qr {
        panel = panel.child(
            row().w_full().justify_center().child(
                row()
                    .padding(8.0)
                    .radius(8.0)
                    .fill(rune::Color::WHITE)
                    .child(
                        el().key("server-qr-image")
                            .role("img")
                            .label("QR code for this server's link")
                            .w(QR_SIDE)
                            .h(QR_SIDE)
                            .pixels(qr),
                    ),
            ),
        );
    }
    if let Some(origin) = &s.about.pairing.display_origin {
        panel = panel.child(
            text(origin.clone())
                .key("server-qr-origin")
                .font(mono(12.0, 400.0, 16.0))
                .color(c.muted_foreground)
                .wrap()
                .w_full()
                .align(rune::Align::Center),
        );
    }
    let label = if s.about.pairing.regenerating {
        "Refreshing…"
    } else {
        "New code"
    };
    let refresh = Button::new(label)
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Xs)
        .icon(glyph("RefreshCw"))
        .disabled(s.about.pairing.regenerating)
        .build(t)
        .key("server-qr-new")
        .on_press(|s: &mut State| s.refresh_pairing_code());
    panel = panel.child(
        row()
            .key("server-qr-expiry-row")
            .w_full()
            .items_center()
            .justify_between()
            .gap(8.0)
            .child(
                row()
                    .gap(6.0)
                    .items_center()
                    .child(
                        icon(glyph("Clock"), 14.0)
                            .color(c.muted_foreground)
                            .a11y_hidden(),
                    )
                    .child(
                        text(countdown(s.about.pairing.remaining_ms))
                            .key("server-qr-expiry")
                            .font(sans(12.0, 400.0, 16.0))
                            .color(c.muted_foreground),
                    ),
            )
            .child(refresh),
    );
    if s.first_run.remote_policy.as_deref() == Some("view-only") {
        panel = panel.child(
            text(ADMIN_VIEW_ONLY)
                .font(sans(12.0, 400.0, 16.0))
                .color(c.muted_foreground)
                .wrap()
                .w_full()
                .align(rune::Align::Center),
        );
    }
    let warning = if access == DeviceAccess::FullControl {
        FULL_WARNING
    } else {
        VIEW_WARNING
    };
    panel = panel.child(
        row()
            .key("server-qr-warning")
            .w_full()
            .gap(8.0)
            .px(12.0)
            .py(8.0)
            .radius(6.0)
            .fill(c.warning.alpha(0.1))
            .border(1.0, c.warning.alpha(0.3))
            .items_start()
            .child(
                icon(glyph("ShieldAlert"), 16.0)
                    .color(c.warning)
                    .mt(1.0)
                    .a11y_hidden(),
            )
            .child(
                text(warning)
                    .font(sans(12.0, 400.0, 16.0))
                    .color(c.warning)
                    .wrap()
                    .grow(1.0)
                    .min_w(0.0),
            ),
    );
    let copy_label = if copied { "Copied" } else { "Copy link" };
    let copy_icon = if copied {
        glyph("Check")
    } else {
        glyph("Copy")
    };
    panel.child(
        Button::new(copy_label)
            .variant(ButtonVariant::Secondary)
            .size(ButtonSize::Xs)
            .icon(copy_icon)
            .build(t)
            .key("server-copy-link")
            .label("Copy server link")
            .w_full()
            .h(button_h(phone))
            .on_press_tx(|s: &mut State, tx: &mut Tx| s.copy_pairing_link(tx)),
    )
}

/// The web Connect another device card. Same states as React `ServerQrPanel`.
pub(crate) fn panel(s: &State, t: &'static Tokens, phone: bool) -> El {
    let policy = s.first_run.remote_policy.as_deref();
    if policy == Some("off") || s.about.pairing.status == Status::PolicyOff {
        return policy_off(t, phone);
    }
    if !matches!(policy, Some("unrestricted" | "view-only")) {
        return checking(t);
    }
    match s.about.pairing.status {
        Status::Error => error_panel(s, t),
        Status::Ready if s.about.pairing.url.is_some() => ready(s, t, phone),
        _ => loading(s, t),
    }
}

#[cfg(test)]
#[path = "settings_pairing_tests.rs"]
mod tests;
