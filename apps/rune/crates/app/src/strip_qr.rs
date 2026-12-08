//! The web tool strip's server QR (`ServerQrPopover`).
//!
//! React shows it on a standalone `troupe-server` and hides it on the desktop
//! app. The code comes from `pairing.create`. The one-time URL is drawn and
//! copied, and it is not logged.

use model::setup::share;
use rune::{El, Tx, col, el, row, text};
use serde_json::{Value, json};
use theme::Tokens;
use troupe_protocol::ws::WsRequestType;
use ui::overlay::{Placement, ToastKind, at_anchor};
use ui::settings::segmented;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;
use crate::sync::Pending;

pub const BUTTON: &str = "tool-strip-server-qr";
const QR_SIDE: f32 = 160.0;
const QR_SCALE: usize = 8;

/// React shows the control on the web client of a standalone server only.
pub(crate) fn show_server_qr(web: bool, standalone: bool) -> bool {
    web && standalone
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Access {
    ViewOnly,
    FullControl,
}

impl Access {
    fn wire(self) -> &'static str {
        match self {
            Access::ViewOnly => "view-only",
            Access::FullControl => "full-control",
        }
    }
}

/// A minted code. The URL stays out of logs.
struct Code {
    origin: String,
    url: String,
    /// Frame time when the code expires.
    deadline: f64,
    qr: Option<rune::Pixels>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Face {
    Closed,
    Checking,
    Loading,
    Unavailable,
    PolicyOff,
    NotAllowed,
    Network,
    Ready,
}

#[derive(Default)]
pub struct StripQr {
    pub open: bool,
    face: Face,
    access: Option<Access>,
    code: Option<Code>,
}

impl Default for Face {
    fn default() -> Self {
        Face::Closed
    }
}

impl StripQr {
    fn clear_code(&mut self) {
        self.code = None;
    }

    pub(crate) fn face(&self) -> Face {
        self.face
    }
}

fn qr_image(url: &str) -> Option<rune::Pixels> {
    let (side, dark) = share::qr_modules(url)?;
    let pixels = rune::Pixels::new();
    let px = (side * QR_SCALE) as u32;
    pixels.set(px, px, share::qr_rgba(side, &dark, QR_SCALE));
    Some(pixels)
}

fn origin_of(url: &str) -> String {
    url.split('#').next().unwrap_or(url).to_owned()
}

fn countdown(now: f64, deadline: f64) -> String {
    let total = (deadline - now).ceil().max(0.0) as u64;
    format!("Expires in {}:{:02}", total / 60, total % 60)
}

fn banner(key: &str, message: &str, ink: rune::Color, fill: rune::Color, edge: rune::Color) -> El {
    row()
        .key(key)
        .w_full()
        .gap(8.0)
        .px(12.0)
        .py(8.0)
        .radius(6.0)
        .fill(fill)
        .border(1.0, edge)
        .items_start()
        .child(
            text(message)
                .font(sans(12.0, 400.0, 16.0))
                .color(ink)
                .wrap()
                .grow(1.0)
                .min_w(0.0),
        )
}

impl State {
    pub(crate) fn toggle_strip_qr(&mut self) {
        if self.strip_qr.open {
            self.close_strip_qr();
        } else {
            self.strip_qr.open = true;
            self.mint_strip_pairing();
        }
    }

    pub(crate) fn close_strip_qr(&mut self) {
        self.strip_qr.open = false;
        self.strip_qr.face = Face::Closed;
        self.strip_qr.clear_code();
    }

    /// Remint when the open code has expired.
    pub(crate) fn strip_qr_tick(&mut self) -> bool {
        let Some(code) = &self.strip_qr.code else {
            return false;
        };
        if self.strip_qr.open && self.strip_qr.face == Face::Ready && self.now >= code.deadline {
            self.mint_strip_pairing();
            return true;
        }
        false
    }

    fn chosen_access(&self) -> Access {
        if let Some(access) = self.strip_qr.access {
            return if self.remote_writes_allowed() {
                access
            } else {
                Access::ViewOnly
            };
        }
        if self.remote_writes_allowed() {
            Access::FullControl
        } else {
            Access::ViewOnly
        }
    }

    fn mint_strip_pairing(&mut self) {
        self.strip_qr.clear_code();
        match self.first_run.remote_policy.as_deref() {
            None => {
                self.strip_qr.face = Face::Checking;
            }
            Some("off") => {
                self.strip_qr.face = Face::PolicyOff;
            }
            _ => {
                self.strip_qr.face = Face::Loading;
                let access = self.chosen_access().wire();
                log::info!("[shell] strip asks for a pairing code");
                self.call(
                    WsRequestType::PairingCreate,
                    json!({ "access": access }),
                    Pending::StripPairing,
                );
            }
        }
    }

    pub(crate) fn strip_pairing_replied(
        &mut self,
        result: Result<Option<Value>, troupe_protocol::ws::WsError>,
    ) {
        if !self.strip_qr.open {
            return;
        }
        match result {
            Ok(Some(body)) => {
                let url = body["url"].as_str().unwrap_or("");
                let expires_at = body["expiresAt"].as_u64().unwrap_or(0);
                if url.is_empty() {
                    self.strip_qr.face = Face::Network;
                    return;
                }
                let left_ms = expires_at as f64 - unix_ms();
                self.strip_qr.code = Some(Code {
                    origin: origin_of(url),
                    deadline: self.now + (left_ms / 1000.0).max(0.0),
                    qr: qr_image(url),
                    url: url.to_owned(),
                });
                self.strip_qr.face = Face::Ready;
                log::info!("[shell] strip pairing code is ready");
            }
            Ok(None) => self.strip_qr.face = Face::Network,
            Err(error) => {
                log::warn!("[shell] strip pairing code refused ({})", error.code);
                self.strip_qr.face = match error.code.as_str() {
                    "PAIRING_UNAVAILABLE" => Face::Unavailable,
                    "REMOTE_POLICY_OFF" => Face::PolicyOff,
                    "PAIRING_NOT_AUTHORIZED" | "forbidden" | "permission_denied" => {
                        Face::NotAllowed
                    }
                    _ => Face::Network,
                };
            }
        }
    }
}

fn unix_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as f64)
        .unwrap_or(0.0)
}

/// The open popover, anchored to the strip button.
pub(crate) fn overlay(s: &State, t: &'static Tokens, layer: &mut Vec<El>) {
    if !s.strip_qr.open {
        return;
    }
    let surface = col()
        .key("tool-strip-server-qr-content")
        .role("dialog")
        .label("Connect another device")
        .w(288.0)
        .padding(16.0)
        .gap(12.0)
        .child(
            col()
                .w_full()
                .gap(4.0)
                .child(
                    text("Connect another device")
                        .font(sans(14.0, 500.0, 20.0))
                        .color(t.colors.foreground),
                )
                .child(
                    text("Scan the QR code to pair a phone or tablet with this Troupe server.")
                        .font(sans(12.0, 400.0, 16.0))
                        .color(t.colors.muted_foreground)
                        .wrap(),
                ),
        )
        .child(body(s, t));
    at_anchor(BUTTON, Placement::Left, 4.0, surface, layer);
}

pub(crate) fn body(s: &State, t: &'static Tokens) -> El {
    let c = &t.colors;
    match s.strip_qr.face {
        Face::Closed | Face::Checking => text("Checking remote access policy")
            .font(sans(12.0, 400.0, 16.0))
            .color(c.muted_foreground),
        Face::Loading => text("Creating pairing code")
            .font(sans(12.0, 400.0, 16.0))
            .color(c.muted_foreground),
        Face::PolicyOff => policy_off(t),
        Face::Unavailable => failure(
            s,
            t,
            "Pairing is unavailable until a LAN listener or tunnel is running.",
            true,
        ),
        Face::NotAllowed => failure(
            s,
            t,
            "This device isn't allowed to pair new devices.",
            false,
        ),
        Face::Network => failure(
            s,
            t,
            "Could not reach the server to create a pairing code.",
            true,
        ),
        Face::Ready => ready(s, t),
    }
}

fn policy_off(t: &'static Tokens) -> El {
    let c = &t.colors;
    col()
        .w_full()
        .gap(10.0)
        .child(banner(
            "strip-qr-policy",
            "Turned off by your administrator",
            c.muted_foreground,
            c.muted.alpha(0.5),
            c.border,
        ))
        .child(copy_button(t, true, "Copy link"))
}

fn failure(s: &State, t: &'static Tokens, message: &str, retry: bool) -> El {
    let c = &t.colors;
    let mut col = col()
        .w_full()
        .gap(10.0)
        .child(access_row(s, t))
        .child(banner(
            "strip-qr-error",
            message,
            c.destructive,
            c.destructive.alpha(0.1),
            c.destructive.alpha(0.3),
        ));
    if retry {
        col = col.child(
            Button::new("Try again")
                .variant(ButtonVariant::Outline)
                .size(ButtonSize::Xs)
                .build(t)
                .key("strip-qr-retry")
                .on_press(|s: &mut State| s.mint_strip_pairing()),
        );
    }
    col
}

fn ready(s: &State, t: &'static Tokens) -> El {
    let c = &t.colors;
    let Some(code) = &s.strip_qr.code else {
        return text("Creating pairing code")
            .font(sans(12.0, 400.0, 16.0))
            .color(c.muted_foreground);
    };
    let mut panel = col()
        .key("strip-qr-ready")
        .w_full()
        .gap(10.0)
        .child(access_row(s, t));
    if let Some(pixels) = &code.qr {
        panel = panel.child(
            row().w_full().justify_center().child(
                row()
                    .padding(8.0)
                    .radius(8.0)
                    .fill(rune::Color::WHITE)
                    .child(
                        el().key("strip-qr-image")
                            .role("img")
                            .label("QR code for this server's link")
                            .w(QR_SIDE)
                            .h(QR_SIDE)
                            .pixels(pixels),
                    ),
            ),
        );
    }
    panel = panel.child(
        text(code.origin.clone())
            .key("strip-qr-origin")
            .font(sans(12.0, 400.0, 16.0))
            .color(c.muted_foreground)
            .wrap()
            .w_full()
            .align(rune::Align::Center),
    );
    let label = countdown(s.now, code.deadline);
    panel = panel.child(
        row()
            .w_full()
            .items_center()
            .justify_between()
            .child(
                text(label)
                    .key("strip-qr-countdown")
                    .font(sans(12.0, 400.0, 16.0))
                    .color(c.muted_foreground),
            )
            .child(
                Button::new("New code")
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Xs)
                    .build(t)
                    .key("strip-qr-new")
                    .on_press(|s: &mut State| s.mint_strip_pairing()),
            ),
    );
    if s.first_run.remote_policy.as_deref() == Some("view-only") {
        panel = panel.child(
            text("Limited to view-only by your administrator")
                .font(sans(12.0, 400.0, 16.0))
                .color(c.muted_foreground),
        );
    }
    let warning = if s.chosen_access() == Access::FullControl {
        "This single-use link grants full control: prompt agents, run commands, and edit files. Share it only with devices you trust."
    } else {
        "This single-use link grants view-only access to live sessions on this server. Share it only with devices you trust."
    };
    panel = panel.child(banner(
        "strip-qr-warning",
        warning,
        c.warning,
        c.warning.alpha(0.1),
        c.warning.alpha(0.3),
    ));
    let url = code.url.clone();
    panel.child(copy_button(t, false, "Copy link").on_press_tx(
        move |s: &mut State, tx: &mut Tx| {
            tx.copy(url.clone());
            log::info!("[shell] strip copied a pairing link");
            s.toasts
                .push(s.now, ToastKind::Success, "Link copied", None);
        },
    ))
}

/// The same sunk Access control the About card uses (`SettingsSegmented`).
fn access_row(s: &State, t: &'static Tokens) -> El {
    let full = s.remote_writes_allowed();
    let chosen = usize::from(s.chosen_access() == Access::FullControl);
    let locked = s.strip_qr.face() == Face::NotAllowed;
    let selector = segmented(
        t,
        "strip-qr-access",
        "Device access",
        &[("View only", None), ("Full control", None)],
        chosen,
        false,
        move |idx, item| {
            if locked || (idx == 1 && !full) {
                item.disabled(true).opacity(0.45)
            } else {
                let next = if idx == 1 {
                    Access::FullControl
                } else {
                    Access::ViewOnly
                };
                item.on_press(move |s: &mut State| {
                    s.strip_qr.access = Some(next);
                    s.mint_strip_pairing();
                })
            }
        },
    );
    row()
        .key("strip-qr-access-row")
        .w_full()
        .items_center()
        .justify_between()
        .gap(8.0)
        .child(
            text("Access")
                .font(sans(12.0, 500.0, 16.0))
                .color(t.colors.foreground),
        )
        .child(selector)
}

fn copy_button(t: &'static Tokens, disabled: bool, label: &str) -> El {
    Button::new(label)
        .variant(ButtonVariant::Secondary)
        .size(ButtonSize::Xs)
        .icon(theme::icons::named("Copy").unwrap_or(&theme::icons::X))
        .disabled(disabled)
        .build(t)
        .key("strip-qr-copy")
        .label("Copy server link")
        .w_full()
}
