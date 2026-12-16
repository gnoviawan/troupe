//! The Troupe Connect fleet on the access token screen (`HostedFleetLobby`): once signed in
//! there, the user's computers are listed and any online one opens without a server token.

use model::connect::{DEFAULT_CONNECT_URL, DEFAULT_MAX_HOSTS, human_fleet_status, plan_summary_label};
use model::setup::AuthGate;
use rune::{El, col, el, icon, row, text};
use theme::Tokens;
use ui::settings::{Tone, toned_notice};
use ui::type_::{mono, sans};
use ui::{Button, ButtonSize, ButtonVariant, Spinner};

use crate::State;

/// How often the token screen re-reads the fleet while signed in (`HostedFleetLobby`'s 5 s).
pub(crate) const TOKEN_FLEET_REFRESH_SECS: f64 = 5.0;

/// The computer list before its first read (`HostedFleetLobby`'s `FLEET_LOADING`).
pub(crate) const FLEET_LOADING: &str = "Loading your computers…";

/// The `troupe-server connect request` line for a headless server: `--url` names a Connect
/// server other than the default, as React's lobby does.
pub(crate) fn connect_request_command(login: &str, connect_url: &str) -> String {
    if connect_url == DEFAULT_CONNECT_URL {
        format!("troupe-server connect request --for {login}")
    } else {
        format!("troupe-server connect request --for {login} --url {connect_url}")
    }
}

impl State {
    /// A boot that lands on the token screen with a saved Connect session lists its fleet.
    /// `troupe_connect_boot_with` already read it when the session was saved, so only a
    /// screen with no fleet read yet asks again; the 5 s refresh keeps it current.
    pub(crate) fn first_run_token_gate_fleet(&mut self) {
        if self.first_run.auth == AuthGate::Unauthorized && self.troupe_connect.model.session.is_some() {
            log::info!("[first-run] the token screen lists the signed-in Troupe Connect fleet");
            if self.troupe_connect.fleet_seq == 0 {
                self.troupe_connect_fetch_control_plane();
            }
        }
    }

    /// While the token screen is up with a Connect session the fleet is re-read every
    /// [`TOKEN_FLEET_REFRESH_SECS`] (React's lobby interval); leaving the screen or signing
    /// out stops it. Returns the next due time.
    pub(crate) fn first_run_token_fleet_tick(&mut self, now: f64) -> Option<f64> {
        let shown = self.first_run.auth == AuthGate::Unauthorized && self.troupe_connect.model.session.is_some();
        if !shown {
            if self.first_run.token_fleet_refresh_at.take().is_some() {
                log::info!("[first-run] the token screen's fleet refresh stopped");
            }
            return None;
        }
        let due = match self.first_run.token_fleet_refresh_at {
            Some(due) if now < due => return Some(due),
            Some(_) => {
                self.troupe_connect_fetch_control_plane();
                now + TOKEN_FLEET_REFRESH_SECS
            }
            // The screen just opened and already read the fleet: the first refresh is 5 s out.
            None => now + TOKEN_FLEET_REFRESH_SECS,
        };
        self.first_run.token_fleet_refresh_at = Some(due);
        Some(due)
    }

    /// "Sign in with GitHub" on the token screen (`handleConnectSignIn`): the token error goes,
    /// and a failure of the sign-in shows on the screen from now on.
    pub(crate) fn first_run_sign_in(&mut self) {
        log::info!("[first-run] Sign in with GitHub pressed on the token screen");
        self.first_run.token_error = None;
        self.first_run.sign_in_pressed = true;
        self.troupe_connect_sign_in_oauth();
    }

    /// The signed-in fleet has been read (or failed to read) at least once for this session.
    /// Before that an empty list means "not known yet", not "no computers".
    pub(crate) fn troupe_connect_fleet_read(&self) -> bool {
        self.troupe_connect.fleet_read_generation == Some(self.troupe_connect.model.sign_in_generation)
    }

    /// The failure the token screen shows for a sign-in (`model::setup::sign_in`).
    pub(crate) fn first_run_sign_in_error(&self) -> Option<String> {
        // Signed in, the fleet card shows the error itself (`token-fleet-error`).
        let pressed = self.first_run.sign_in_pressed && self.troupe_connect.model.session.is_none();
        model::setup::sign_in::error_line(pressed, self.troupe_connect.model.error.as_deref())
    }

    /// A computer opened from the token screen replaces the refused server, so the screen
    /// gives way to the shell; a refusal from the new computer brings it back.
    pub(crate) fn first_run_leave_token_gate(&mut self) {
        if self.first_run.auth == AuthGate::Unauthorized {
            log::info!("[first-run] a Troupe Connect computer was opened from the token screen");
            self.first_run.auth = AuthGate::Ok;
            self.first_run.token_error = None;
            self.first_run.sign_in_pressed = false;
        }
    }
}

fn dot(color: rune::Color) -> El {
    el().w(6.0).h(6.0).radius(3.0).fill(color).a11y_hidden()
}

fn host_row(s: &State, t: &'static Tokens, host: &model::connect::FleetHostRecord, primary: bool, is_http: bool) -> El {
    let c = &t.colors;
    let status = human_fleet_status(host, is_http);
    let subtitle = match host.repos.len() {
        0 => status.to_owned(),
        1 => format!("{status} · 1 project"),
        n => format!("{status} · {n} projects"),
    };
    let open_id = host.host_id.clone();
    let remove_id = host.host_id.clone();
    let monitor = theme::icons::named("Monitor").expect("bundled icon");
    row()
        .key(format!("token-fleet-{}", host.host_id))
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(12.0)
        .flex_wrap()
        .items_center()
        .justify_between()
        .child(
            row()
                .gap(10.0)
                .items_center()
                .min_w(0.0)
                .shrink()
                .child(icon(monitor, 14.0).color(c.muted_foreground))
                .child(
                    col()
                        .gap(2.0)
                        .min_w(0.0)
                        .child(
                            text(host.display_name.clone())
                                .font(sans(14.0, 500.0, 20.0))
                                .color(c.foreground)
                                .single_line()
                                .truncate(),
                        )
                        .child(
                            row()
                                .gap(6.0)
                                .items_center()
                                .child(dot(if host.online { c.success } else { c.muted_foreground }))
                                .child(text(subtitle).font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground)),
                        ),
                ),
        )
        .child(
            row()
                .gap(6.0)
                .items_center()
                .child(
                    Button::new("Open")
                        .variant(if primary { ButtonVariant::Default } else { ButtonVariant::Secondary })
                        .size(ButtonSize::Xs)
                        .disabled(!host.online)
                        .build(t)
                        .key(format!("token-fleet-open-{}", host.host_id))
                        .on_press(move |s: &mut State| s.troupe_connect_switch_to_host(&open_id)),
                )
                .child(
                    Button::new("Disconnect")
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Xs)
                        .disabled(s.troupe_connect.removing_hosts.contains(&host.host_id))
                        .build(t)
                        .key(format!("token-fleet-disconnect-{}", host.host_id))
                        .on_press(move |s: &mut State| s.troupe_connect_remove_fleet_host(&remove_id)),
                ),
        )
}

fn heading(t: &'static Tokens, key: &str, title: &str, description: &str, meta: Option<String>) -> El {
    let c = &t.colors;
    let mut top = row()
        .w_full()
        .gap(8.0)
        .items_center()
        .justify_between()
        .child(text(title.to_owned()).font(sans(14.0, 500.0, 20.0)).color(c.foreground).role("heading"));
    if let Some(meta) = meta {
        top = top.child(text(meta).font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground));
    }
    col()
        .key(key.to_owned())
        .w_full()
        .gap(2.0)
        .child(top)
        .child(text(description.to_owned()).font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground).wrap())
}

/// The signed-in card that takes the place of "Sign in to Troupe Connect" on the token
/// screen: React's `HostedFleetLobby` (account, notices, waiting requests, computers).
pub(crate) fn card(s: &State, t: &'static Tokens, phone: bool) -> El {
    let c = &t.colors;
    let m = &s.troupe_connect.model;
    let login = m.session.as_ref().and_then(|s| s.user.as_ref()).map_or("you", |u| u.github_login.as_str());
    let max_hosts = m
        .entitlement
        .as_ref()
        .map(|e| e.max_hosts)
        .or_else(|| m.meta.as_ref().map(|meta| meta.default_max_hosts))
        .unwrap_or(DEFAULT_MAX_HOSTS);
    let active = m.entitlement.as_ref().map_or(m.fleet_hosts.len() as u32, |e| e.active_hosts);
    let plan = m.entitlement.as_ref().map_or("free", |e| e.plan.as_str());
    let fleet_loading = !s.troupe_connect_fleet_read() && m.fleet_hosts.is_empty();
    let header = row()
        .key("token-fleet-account")
        .w_full()
        .gap(12.0)
        .flex_wrap()
        .items_center()
        .justify_between()
        .child(
            col()
                .gap(2.0)
                .min_w(0.0)
                .shrink()
                .child(
                    row()
                        .gap(6.0)
                        .items_center()
                        .child(dot(c.success))
                        .child(text(format!("@{login}")).font(sans(14.0, 500.0, 20.0)).color(c.foreground)),
                )
                .child(
                    text(m.connect_url.clone())
                        .key("token-fleet-connect-url")
                        .font(mono(12.0, 400.0, 16.0))
                        .color(c.muted_foreground)
                        .single_line()
                        .truncate(),
                )
                .children((!fleet_loading || m.entitlement.is_some()).then(|| {
                    text(plan_summary_label(plan, active, max_hosts))
                        .key("token-fleet-plan")
                        .font(sans(12.0, 400.0, 16.0))
                        .color(c.muted_foreground)
                })),
        )
        .child(
            row()
                .gap(6.0)
                .items_center()
                .child(
                    Button::new("Refresh")
                        .variant(ButtonVariant::Secondary)
                        .size(ButtonSize::Xs)
                        .disabled(m.loading)
                        .build(t)
                        .key("token-fleet-refresh")
                        .on_press(|s: &mut State| s.troupe_connect_fetch_control_plane()),
                )
                .child(
                    Button::new("Sign out")
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Xs)
                        .build(t)
                        .key("token-fleet-signout")
                        .on_press(|s: &mut State| s.troupe_connect_sign_out()),
                ),
        );
    let mut out = col().key("token-fleet").w_full().gap(12.0).child(header);
    // `SettingsNotice`: the quota warning stands over a plain error, as in React's lobby.
    if let Some(quota) = &m.quota_exceeded {
        out = out.child(toned_notice(
            t,
            "token-fleet-quota-warning",
            Tone::Warning,
            &format!("Computer limit reached ({} of {}). {}", quota.active_hosts, quota.max_hosts, quota.message),
        ));
    } else if let Some(error) = &m.error {
        out = out.child(toned_notice(t, "token-fleet-error", Tone::Danger, error));
    }
    if !m.pending_requests.is_empty() {
        out = out
            .child(heading(
                t,
                "token-fleet-pending-heading",
                "Waiting for approval",
                "Enter the 6-digit verification code shown on your server terminal.",
                None,
            ))
            .child(ui::settings::card(
                t,
                "token-fleet-pending",
                crate::settings_troupe_connect_view::pending_request_rows(s, t, phone),
            ));
    }
    let rows = if fleet_loading {
        vec![
            row()
                .key("token-fleet-loading")
                .w_full()
                .px(16.0)
                .py(16.0)
                .gap(8.0)
                .items_center()
                .role("status")
                .child(Spinner::new().size(14.0).decorative().build(c.muted_foreground, false))
                .child(text(FLEET_LOADING).font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground)),
        ]
    } else if m.fleet_hosts.is_empty() {
        vec![
            col()
                .key("token-fleet-empty")
                .w_full()
                .px(16.0)
                .py(16.0)
                .gap(8.0)
                .child(text("No computers linked yet").font(sans(14.0, 500.0, 20.0)).color(c.foreground))
                .child(
                    text("In Troupe Desktop, open Settings → Troupe Connect and include this computer, or run this on your server, then approve its 6-digit code above:")
                        .font(sans(12.0, 400.0, 16.0))
                        .color(c.muted_foreground)
                        .wrap(),
                )
                .child(
                    text(connect_request_command(login, &m.connect_url))
                        .key("token-fleet-command")
                        .font(mono(11.0, 400.0, 16.0))
                        .color(c.foreground)
                        .wrap(),
                ),
        ]
    } else {
        let is_http = crate::remote_hosts::page_protocol().as_deref() == Some("http:");
        let first_online = m.fleet_hosts.iter().find(|h| h.online).map(|h| h.host_id.as_str());
        m.fleet_hosts
            .iter()
            .map(|host| host_row(s, t, host, first_online == Some(host.host_id.as_str()), is_http))
            .collect()
    };
    out.child(heading(
        t,
        "token-fleet-hosts-heading",
        "Your computers",
        "Pick an online computer to open its workspace.",
        (!fleet_loading).then(|| format!("{} of {max_hosts}", m.fleet_hosts.len())),
    ))
    .child(ui::settings::card(t, "token-fleet-list", rows))
}
