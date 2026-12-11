//! The Troupe Connect fleet on the access token screen (`HostedFleetLobby`): once signed in
//! there, the user's computers are listed and any online one opens without a server token.

use model::connect::human_fleet_status;
use model::setup::AuthGate;
use rune::{El, col, el, icon, row, text};
use theme::Tokens;
use ui::type_::{mono, sans};
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;

impl State {
    /// A boot that lands on the token screen with a saved Connect session lists its fleet.
    pub(crate) fn first_run_token_gate_fleet(&mut self) {
        if self.first_run.auth == AuthGate::Unauthorized && self.troupe_connect.model.session.is_some() {
            log::info!("[first-run] the token screen lists the signed-in Troupe Connect fleet");
            self.troupe_connect_fetch_control_plane();
        }
    }

    /// A computer opened from the token screen replaces the refused server, so the screen
    /// gives way to the shell; a refusal from the new computer brings it back.
    pub(crate) fn first_run_leave_token_gate(&mut self) {
        if self.first_run.auth == AuthGate::Unauthorized {
            log::info!("[first-run] a Troupe Connect computer was opened from the token screen");
            self.first_run.auth = AuthGate::Ok;
            self.first_run.token_error = None;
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
                .child(icon(monitor, 14.0).color(c.muted_foreground))
                .child(
                    col()
                        .gap(2.0)
                        .min_w(0.0)
                        .child(text(host.display_name.clone()).font(sans(14.0, 500.0, 20.0)).color(c.foreground))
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

/// The signed-in card that takes the place of "Sign in to Troupe Connect" on the token screen.
pub(crate) fn card(s: &State, t: &'static Tokens) -> El {
    let c = &t.colors;
    let m = &s.troupe_connect.model;
    let login = m.session.as_ref().and_then(|s| s.user.as_ref()).map_or("you", |u| u.github_login.as_str());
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
                .child(
                    row()
                        .gap(6.0)
                        .items_center()
                        .child(dot(c.success))
                        .child(text(format!("@{login}")).font(sans(14.0, 500.0, 20.0)).color(c.foreground)),
                )
                .child(
                    text("Pick an online computer to open its workspace.")
                        .font(sans(12.0, 400.0, 16.0))
                        .color(c.muted_foreground)
                        .wrap(),
                ),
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
    let rows = if m.fleet_hosts.is_empty() {
        vec![
            col()
                .key("token-fleet-empty")
                .w_full()
                .px(16.0)
                .py(16.0)
                .gap(8.0)
                .child(text("No computers linked yet").font(sans(14.0, 500.0, 20.0)).color(c.foreground))
                .child(
                    text("In Troupe Desktop, open Settings → Troupe Connect and include this computer, or run this on your server:")
                        .font(sans(12.0, 400.0, 16.0))
                        .color(c.muted_foreground)
                        .wrap(),
                )
                .child(
                    text(format!("troupe-server connect request --for {login}"))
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
    let mut out = col()
        .key("token-fleet")
        .w_full()
        .gap(12.0)
        .child(header)
        .child(ui::settings::card(t, "token-fleet-list", rows));
    if let Some(error) = &m.error {
        out = out.child(text(error.clone()).font(sans(12.0, 400.0, 16.0)).color(c.destructive).role("alert").wrap());
    }
    out
}
