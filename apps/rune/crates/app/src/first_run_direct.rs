//! A server opened directly through its own address (for example a cloudflared tunnel at
//! `https://troupe.example.com`) is not the hosted app's fleet lobby. The page is the server:
//! with a Troupe Connect session whose fleet lists the host `/health` named, that host opens
//! straight away (`troupe_connect_switch_to_host`); without one, the token screen is a focused
//! screen for this computer, with Connect sign-in first and the server token second.
//!
//! The server trusts none of this. The direct origin is not a credential: the browser still
//! proves its owner once, through a Connect grant or the server token.

use model::connect::FleetHostRecord;
use model::remote_access::{copy, fill};
use model::setup::AuthGate;
use rune::{El, col, text};
use theme::Tokens;
use ui::settings::{Tone, toned_notice};
use ui::type_::{TEXT_SM_MEDIUM, TEXT_XS};
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;
use crate::settings_troupe_connect_oauth_route::DEFAULT_APP_PUBLIC_URL;

/// What the token screen does for a page whose server refused the boot probe.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum DirectOpen {
    /// Not a direct origin (the hosted app, or a saved host switched to): the fleet lobby.
    Lobby,
    /// A direct origin with nothing to open yet: the focused screen for this computer.
    ThisComputer,
    /// A direct origin whose host is in the signed-in fleet: open it.
    Open(String),
}

/// This page's origin (`location.origin`) on web; `None` natively.
pub(crate) fn page_origin() -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window().and_then(|w| w.location().origin().ok())
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        None
    }
}

fn origin_of(url: &str) -> Option<String> {
    let parsed = url::Url::parse(url).ok()?;
    let origin = parsed.origin();
    origin.is_tuple().then(|| origin.ascii_serialization())
}

/// True when this page is the server itself: the page's origin is the base URL and the page is
/// not Connect's web app. `/health` may or may not name a host id (a server that never set up
/// remote access answers `null`); the page is this computer either way.
pub(crate) fn is_direct_origin(base_url: &str, page_origin: Option<&str>, app_public_url: Option<&str>) -> bool {
    let Some(page) = page_origin.and_then(origin_of) else {
        return false;
    };
    if origin_of(base_url).as_deref() != Some(page.as_str()) {
        return false;
    }
    let app = app_public_url.filter(|u| !u.trim().is_empty()).unwrap_or(DEFAULT_APP_PUBLIC_URL);
    origin_of(app).as_deref() != Some(page.as_str())
}

/// The decision for the token screen. `host_id` is the id `/health` named, if any.
pub(crate) fn decide(direct: bool, host_id: Option<&str>, signed_in: bool, fleet: &[FleetHostRecord]) -> DirectOpen {
    if !direct {
        return DirectOpen::Lobby;
    }
    match host_id {
        Some(id) if signed_in && fleet.iter().any(|h| h.host_id == id) => DirectOpen::Open(id.to_owned()),
        _ => DirectOpen::ThisComputer,
    }
}

impl State {
    /// True when this page is the server it talks to (not the hosted app, not a switched host).
    pub(crate) fn first_run_is_direct(&self) -> bool {
        let Some(base) = self.first_run.config.as_ref().map(|c| c.base_url.as_str()) else {
            return false;
        };
        let app = self.troupe_connect.model.meta.as_ref().map(|m| m.app_public_url.as_str());
        is_direct_origin(base, self.first_run.page_origin.as_deref(), app)
    }

    /// True when this page is Troupe Connect's web app (React `isHostedWebClient`): it has no
    /// server of its own, so its token screen signs in and never asks for a server token.
    pub(crate) fn first_run_is_hosted(&self) -> bool {
        let Some(page) = self.first_run.page_origin.as_deref().and_then(origin_of) else {
            return false;
        };
        let app = self.troupe_connect.model.meta.as_ref().map(|m| m.app_public_url.as_str());
        let app = app.filter(|u| !u.trim().is_empty()).unwrap_or(DEFAULT_APP_PUBLIC_URL);
        origin_of(app).as_deref() == Some(page.as_str())
    }

    /// On the token screen of a server opened directly, open it through the signed-in fleet
    /// once. Runs when the boot probe is refused and on every fleet read.
    pub(crate) fn first_run_direct_open(&mut self) {
        if self.first_run.auth != AuthGate::Unauthorized || self.first_run.direct_opened {
            return;
        }
        let direct = self.first_run_is_direct();
        let decision = decide(
            direct,
            self.first_run.health_host_id.as_deref(),
            self.troupe_connect.model.session.is_some(),
            &self.troupe_connect.model.fleet_hosts,
        );
        if let DirectOpen::Open(host_id) = decision {
            log::info!("[first-run] this page is host {host_id} and the signed-in fleet lists it; opening it directly");
            self.first_run.direct_opened = true;
            self.troupe_connect_switch_to_host(&host_id);
        } else if direct && !self.first_run.direct_logged {
            self.first_run.direct_logged = true;
            let why = match (self.troupe_connect.model.session.is_some(), self.first_run.health_host_id.is_some()) {
                (false, _) => "no Connect session",
                (true, false) => "signed in, but the server names no host id",
                (true, true) => "signed in, host not in the fleet yet",
            };
            log::info!("[first-run] this page is the server ({why}); showing this computer's sign-in instead of the fleet lobby");
        }
    }
}

/// The computer whose refused key this device dropped, when the link halted on it (#2983
/// review): its id, if known, and the name the screen gives it.
pub(crate) fn refused_key_host(s: &State) -> Option<(Option<String>, String)> {
    let client::link::Status::Halted { code, .. } = &s.session.status else {
        return None;
    };
    if !s.halt_needs_pairing(code) {
        return None;
    }
    let active = &s.host_switcher.active_host_id;
    let saved = (active != model::remote_cache::LOCAL_HOST_ID)
        .then(|| s.remote_hosts.hosts().iter().find(|h| &h.id == active).cloned())
        .flatten();
    let host_id = saved.as_ref().map(|h| h.id.clone()).or_else(|| s.first_run.health_host_id.clone());
    let name = saved
        .map(|h| h.display_name)
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| computer_name(s, host_id.as_deref()));
    let name = if name.trim().is_empty() { "This computer".to_owned() } else { name };
    Some((host_id, name))
}

/// The name the screen gives this computer: the fleet's name for it, else the page's host.
fn computer_name(s: &State, host_id: Option<&str>) -> String {
    if let Some(host) = host_id.and_then(|id| s.troupe_connect.model.fleet_hosts.iter().find(|h| h.host_id == id))
        && !host.display_name.trim().is_empty()
    {
        return host.display_name.clone();
    }
    let origin = s.first_run.page_origin.clone().unwrap_or_default();
    url::Url::parse(&origin)
        .ok()
        .and_then(|u| u.host_str().map(|h| match u.port() {
            Some(p) => format!("{h}:{p}"),
            None => h.to_owned(),
        }))
        .unwrap_or(origin)
}

/// The card above the server token form on a server opened directly.
pub(crate) fn card(s: &State, t: &'static Tokens, phone: bool, submitting: bool) -> El {
    let host_id = s.first_run.health_host_id.as_deref();
    let c = &t.colors;
    let m = &s.troupe_connect.model;
    let name = computer_name(s, host_id);
    let mut out = col()
        .key("token-direct")
        .w_full()
        .px(16.0)
        .py(16.0)
        .gap(12.0)
        .radius(8.0)
        .fill(c.card)
        .border(1.0, c.border)
        .child(
            col()
                .gap(4.0)
                .child(
                    text(fill("direct.title", &[("name", &name)]))
                        .key("token-direct-title")
                        .font(TEXT_SM_MEDIUM)
                        .color(c.foreground)
                        .role("heading")
                        .wrap(),
                )
                .child(text(copy("direct.body")).font(TEXT_XS).color(c.muted_foreground).wrap()),
        );
    let Some(session) = m.session.as_ref() else {
        let polling = s.troupe_connect.oauth_poll.is_some();
        out = out.child(
            Button::new(if polling { copy("direct.signingIn") } else { copy("direct.signIn") })
                .disabled(submitting || polling)
                .size(if phone { ButtonSize::Touch } else { ButtonSize::Sm })
                .build(t)
                .key("token-direct-signin")
                .w_full()
                .on_press(|s: &mut State| s.troupe_connect_sign_in_oauth()),
        );
        if polling {
            out = out.child(crate::first_run_view::signing_in_status(s, t));
        }
        if let Some(error) = &m.error {
            out = out.child(toned_notice(t, "token-direct-error", Tone::Danger, error));
        }
        return out;
    };
    let login = session.user.as_ref().map_or("you", |u| u.github_login.as_str());
    let in_fleet = host_id.is_some_and(|id| m.fleet_hosts.iter().any(|h| h.host_id == id));
    let fleet_read = s.troupe_connect.fleet_floor > 0;
    if let Some(open_id) = host_id.filter(|_| in_fleet).map(str::to_owned) {
        out = out.child(
            Button::new(fill("direct.open", &[("name", &name)]))
                .size(if phone { ButtonSize::Touch } else { ButtonSize::Sm })
                .build(t)
                .key("token-direct-open")
                .w_full()
                .on_press(move |s: &mut State| s.troupe_connect_switch_to_host(&open_id)),
        );
    } else if fleet_read || host_id.is_none() {
        out = out.child(toned_notice(
            t,
            "token-direct-not-linked",
            Tone::Warning,
            &fill("direct.notLinked", &[("login", login)]),
        ));
    } else {
        out = out.child(
            text(copy("direct.checking"))
                .key("token-direct-checking")
                .role("status")
                .font(TEXT_XS)
                .color(c.muted_foreground),
        );
    }
    out.child(
        Button::new(copy("account.signOut"))
            .variant(ButtonVariant::Ghost)
            .build(t)
            .key("token-direct-signout")
            .on_press(|s: &mut State| s.troupe_connect_sign_out()),
    )
}
