//! Settings → About on the web client: Connect another device (`ServerQrPanel`) and Server
//! (`ServerSection`, `ServerSetupWizard` in reconfigure mode). The answers come from
//! `GET /server/config`; Save and restart posts them back to `POST /server/config`, which checks
//! them itself, and the restart handoff is first run's (`RestartingScreen`). The form edits the
//! same wizard state first run uses: the web client is past its setup gate here.
//!
//! The log row's Copy on the web copies the server's redacted log tail (`POST /log/diagnostics`).
//!
//! Boundary logs name the step and the outcome only: never the answers, the URL or the token.

use client::http::{HttpError, HttpRequest, Method};
use model::bug_report::Context;
use model::setup::share::{self, Share};
use model::setup::{self, Answers};
use rune::{El, TextEdit, Tx, col, el, icon, row, text};
use serde_json::{Value, json};
use theme::Tokens;
use ui::overlay::ToastKind;
use ui::settings::{card, described, group, setting};
use ui::type_::{mono, sans};
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;

/// The Advanced disclosure's id.
const ADVANCED: &str = "server-advanced";
/// The QR code's side on the page (`size={160}`) and the bitmap's pixels a module.
const QR_SIDE: f32 = 160.0;
const QR_SCALE: usize = 8;

/// What an About request answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AboutFetch {
    ServerConfig,
    Apply,
    CopyLog,
    TunnelHealth,
    TunnelStatus,
    TunnelShare,
    TunnelSave,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Load {
    #[default]
    Idle,
    Loading,
    Failed,
    Ready,
}

#[derive(Default)]
pub struct AboutUi {
    pub tunnel: crate::settings_tunnel::TunnelUi,
    pub load: Load,
    /// The server's answers as loaded (the QR reads these, not the form's edits).
    pub config: Option<Answers>,
    pub share: Option<Share>,
    /// The LAN address `/server/config` detected, kept so a policy retry can build the link.
    pub lan_host: Option<String>,
    pub allow_writes: bool,
    pub(crate) pairing: crate::settings_pairing::PairingUi,
    pub qr: Option<rune::Pixels>,
    pub copying_log: bool,
    /// A log tail waiting for the next frame's clipboard.
    copy_text: Option<String>,
    /// Every request sent, for the tests.
    #[cfg(test)]
    pub(crate) sent: Vec<(AboutFetch, HttpRequest)>,
}

impl AboutUi {
    pub(crate) fn clear_connect_link(&mut self) {
        self.share = None;
        self.qr = None;
    }
}

fn number_text(value: Option<f64>) -> String {
    value.map_or(String::new(), |v| format!("{v}"))
}

fn connect_link_allowed(s: &State) -> bool {
    s.remote_controls_allowed()
}

/// The page's origin and host name (`window.location`); empty off the web.
fn page_location() -> (String, String) {
    #[cfg(target_arch = "wasm32")]
    {
        if let Some(location) = web_sys::window().map(|w| w.location()) {
            return (
                location.origin().unwrap_or_default(),
                location.hostname().unwrap_or_default(),
            );
        }
    }
    (String::new(), String::new())
}

impl State {
    pub(crate) fn about_send(&mut self, tag: AboutFetch, request: HttpRequest) {
        #[cfg(test)]
        self.about.sent.push((tag.clone(), request.clone()));
        if let Some(host) = &mut self.host {
            host.request(request, crate::host::Fetch::About(tag));
        }
    }

    /// About opened: the web client reads the server's answers each time, as the page mounts.
    pub(crate) fn about_opened(&mut self) {
        self.load_tunnel();
        // A save in flight keeps its form: a reload would reset the guard against a second save.
        let w = &self.first_run.wizard;
        if !crate::settings_about::is_web(self)
            || w.applied.is_some()
            || w.submitting
            || matches!(self.about.load, Load::Loading)
        {
            self.ensure_pairing();
            return;
        }
        self.load_server_config();
        self.ensure_pairing();
    }

    /// The Server group's load and its Try again.
    pub(crate) fn load_server_config(&mut self) {
        self.about.load = Load::Loading;
        self.about_send(AboutFetch::ServerConfig, HttpRequest::get("/server/config"));
    }

    pub(crate) fn about_fetched(&mut self, tag: AboutFetch, result: Result<Value, HttpError>) {
        match tag {
            AboutFetch::TunnelHealth
            | AboutFetch::TunnelStatus
            | AboutFetch::TunnelShare
            | AboutFetch::TunnelSave => self.tunnel_fetched(tag, result),
            AboutFetch::ServerConfig => self.server_config_loaded(result),
            AboutFetch::Apply => {
                self.apply_replied(result);
                // An error on a field the closed Advanced card holds opens it, so it shows.
                let hidden = ["sessionsDir", "projectsFile", "updateIntervalSecs"];
                if hidden
                    .iter()
                    .any(|k| self.first_run.wizard.errors.contains_key(*k))
                    && !self.settings_ui.open.contains(&ADVANCED)
                {
                    self.settings_ui.open.push(ADVANCED);
                }
            }
            AboutFetch::CopyLog => self.server_log_read(result),
        }
    }

    fn server_config_loaded(&mut self, result: Result<Value, HttpError>) {
        let parsed = result.map_err(|e| e.to_string()).and_then(|data| {
            let config = serde_json::from_value::<Answers>(data["config"].clone())
                .map_err(|e| e.to_string())?;
            Ok((config, data["lanHost"].as_str().map(str::to_owned)))
        });
        let (config, lan_host) = match parsed {
            Ok(loaded) => loaded,
            Err(e) => {
                log::warn!("[ServerSection] GET /server/config failed ({e})");
                self.about.clear_connect_link();
                self.about.load = Load::Failed;
                return;
            }
        };
        let answers = config.clone().normalized();
        let w = &mut self.first_run.wizard;
        w.port = TextEdit::new(number_text(answers.port));
        w.sessions_dir = TextEdit::new(&answers.sessions_dir);
        w.projects_file = TextEdit::new(&answers.projects_file);
        w.interval = TextEdit::new(number_text(answers.update_interval_secs));
        w.errors.clear();
        w.form_error = None;
        w.submitting = false;
        w.answers = Some(answers);
        self.coerce_remote_policy_answers();
        self.about.lan_host = lan_host;
        self.about.config = Some(config);
        self.refresh_connect_link();
        self.about.load = Load::Ready;
        self.ensure_pairing();
    }

    /// Builds the share link when the confirmed policy allows remote access. This client's own
    /// write admission only decides what the link's warning says, never whether the link exists.
    pub(crate) fn refresh_connect_link(&mut self) {
        if self.about.tunnel.stable_share.is_some() && self.remote_controls_allowed() {
            return;
        }
        self.about.clear_connect_link();
        let Some(config) = self.about.config.clone() else {
            return;
        };
        let (origin, hostname) = page_location();
        let admits = self.first_run.writes == model::setup::Writes::Admitted;
        self.about.allow_writes = self.remote_writes_allowed()
            && share::link_allows_writes(&origin, &hostname, admits, config.allow_remote_writes);
        // Admission can change the access a live code is allowed to grant.
        self.ensure_pairing();
        // The web card asks `pairing.create` for the route. It does not keep a `#token=` share URL.
        if crate::settings_about::is_web(self) {
            return;
        }
        if !connect_link_allowed(self) {
            return;
        }
        let token = self.first_run.config.as_ref().and_then(|c| c.token.clone());
        let found = share::share_url(
            &origin,
            &hostname,
            Some(&config),
            self.about.lan_host.as_deref(),
            token.as_deref(),
        );
        self.about.qr = match &found {
            Share::Ready { share_url, .. } => share::qr_modules(share_url).map(|(side, dark)| {
                let pixels = rune::Pixels::new();
                let px = (side * QR_SCALE) as u32;
                pixels.set(px, px, share::qr_rgba(side, &dark, QR_SCALE));
                pixels
            }),
            Share::Unavailable(_) => None,
        };
        if let Share::Ready { has_token, .. } = &found {
            log::info!("[ServerQrPanel] connect link ready (hasToken={has_token})");
        }
        self.about.share = Some(found);
    }

    /// Save and restart: the port check here; the server checks the rest.
    pub(crate) fn submit_server_config(&mut self) {
        if self.first_run.wizard.submitting {
            return;
        }
        let Some(answers) = self.wizard_answers() else {
            return;
        };
        let w = &mut self.first_run.wizard;
        w.form_error = None;
        if let Some(error) = answers.port_error() {
            w.errors.insert("port".into(), error.into());
            return;
        }
        w.submitting = true;
        log::info!("[ServerSection] saving the server settings");
        let request = HttpRequest {
            method: Method::Post,
            path: "/server/config".into(),
            body: Some(answers.to_request()),
            command_id: None,
        };
        self.about_send(AboutFetch::Apply, request);
    }

    /// The web log row's Copy: the server's redacted log tail.
    pub(crate) fn copy_server_log(&mut self) {
        if self.about.copying_log {
            return;
        }
        self.about.copying_log = true;
        let request = HttpRequest {
            method: Method::Post,
            path: "/log/diagnostics".into(),
            body: Some(json!({})),
            command_id: None,
        };
        self.about_send(AboutFetch::CopyLog, request);
    }

    fn server_log_read(&mut self, result: Result<Value, HttpError>) {
        self.about.copying_log = false;
        match result
            .ok()
            .and_then(|data| serde_json::from_value::<Context>(data).ok())
        {
            Some(context) if context.log_available && !context.log_tail.is_empty() => {
                self.about.copy_text = Some(context.log_tail)
            }
            Some(_) => {
                log::warn!("[About] the server has no log to copy");
                self.toast_error("Could not copy the log", "The server has no log yet.");
            }
            None => {
                log::warn!("[About] reading the server log failed");
                self.toast_error("Could not copy the log", "");
            }
        }
    }

    /// Puts a read log on the clipboard and advances the pairing countdown.
    pub(crate) fn about_tick(&mut self, tx: &mut Tx) -> bool {
        self.tunnel_tick(|due| tx.wake_at(due));
        let pairing_changed = self.pairing_tick(tx);
        if let Some(log) = self.about.copy_text.take() {
            tx.copy(log);
            self.toasts
                .push(self.now, ToastKind::Success, "Log contents copied", None);
            return true;
        }
        pairing_changed
    }
}

fn small(t: &'static Tokens, words: &str) -> El {
    Button::new(words)
        .variant(ButtonVariant::Secondary)
        .size(ButtonSize::Xs)
        .build(t)
}

fn glyph(name: &str) -> &'static rune::Icon {
    theme::icons::named(name).unwrap_or(&theme::icons::X)
}

/// `ServerQrPanel`: the QR, the address, the token warning and Copy link; or why there is none.
pub(crate) fn qr_panel(s: &State, t: &'static Tokens, phone: bool) -> El {
    let c = &t.colors;
    if !s.remote_controls_allowed() {
        let message = if s.first_run.remote_policy.is_some() {
            s.remote_policy_message()
        } else {
            "Turned off by your administrator"
        };
        return col()
            .w_full()
            .gap(10.0)
            .child(
                row()
                    .key("server-qr-policy")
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
                        text(message)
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
                    .h(if phone { 44.0 } else { 32.0 }),
            );
    }
    let Some(Share::Ready {
        share_url,
        display_origin,
        has_token,
    }) = &s.about.share
    else {
        let reason = match &s.about.share {
            Some(Share::Unavailable(reason)) => reason,
            _ => share::NO_CONFIG,
        };
        return row()
            .key("server-qr-unavailable")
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
                text(reason.to_string())
                    .font(sans(12.0, 400.0, 16.0))
                    .color(c.muted_foreground)
                    .wrap()
                    .grow(1.0)
                    .min_w(0.0),
            );
    };
    let mut panel = col().key("server-qr-panel").w_full().gap(10.0);
    if let Some(qr) = &s.about.qr {
        // A white pad keeps the black modules readable in dark themes.
        panel = panel.child(
            row().w_full().justify_center().child(
                row()
                    .padding(8.0)
                    .radius(8.0)
                    .fill(rune::Color::WHITE)
                    .child(
                        el().key("server-qr")
                            .role("img")
                            .label("QR code for this server's link")
                            .w(QR_SIDE)
                            .h(QR_SIDE)
                            .pixels(qr),
                    ),
            ),
        );
    }
    panel = panel.child(
        text(display_origin.clone())
            .key("server-qr-origin")
            .font(mono(12.0, 400.0, 16.0))
            .color(c.muted_foreground)
            .wrap()
            .w_full()
            .align(rune::Align::Center),
    );
    if s.first_run.remote_policy.as_deref() == Some("view-only") {
        panel = panel.child(
            text(s.remote_policy_message())
                .font(sans(12.0, 400.0, 16.0))
                .color(c.muted_foreground),
        );
    }
    if *has_token {
        panel = panel.child(
            row()
                .key("server-qr-token-warning")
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
                    text(share::token_warning(s.about.allow_writes))
                        .font(sans(12.0, 400.0, 16.0))
                        .color(c.warning)
                        .wrap()
                        .grow(1.0)
                        .min_w(0.0),
                ),
        );
    }
    let url = share_url.clone();
    let has_token = *has_token;
    panel.child(
        Button::new("Copy link")
            .variant(ButtonVariant::Secondary)
            .size(ButtonSize::Xs)
            .icon(glyph("Copy"))
            .build(t)
            .key("server-copy-link")
            .label("Copy server link")
            .w_full()
            .h(if phone { 44.0 } else { 32.0 })
            .on_press_tx(move |s: &mut State, tx: &mut Tx| {
                tx.copy(url.clone());
                log::info!("[ServerQrPanel] copied server connect link (hasToken={has_token})");
                s.toasts
                    .push(s.now, ToastKind::Success, "Link copied", None);
            }),
    )
}

/// A form row: the help, and the field's error under the row.
fn form_row(
    t: &Tokens,
    key: &str,
    label: &str,
    help: &str,
    error: Option<&String>,
    control: El,
) -> El {
    let row = setting(t, key, label, help, Some(control));
    match error {
        Some(message) => col().key(format!("{key}-field")).w_full().child(row).child(
            text(message.clone())
                .key("error")
                .font(sans(12.0, 400.0, 16.0))
                .color(t.colors.destructive)
                .role("alert")
                .wrap()
                .w_full()
                .px(16.0)
                .pb(12.0),
        ),
        None => row,
    }
}

fn field(t: &'static Tokens, edit: &TextEdit, name: &str, phone: bool, wide: bool) -> El {
    let f = ui::panel_field(t, edit, name, phone).h(if phone { 44.0 } else { 32.0 });
    if wide { f.w_full() } else { f.w(240.0) }
}

/// The reconfigure form (`ServerSetupWizard` `mode="reconfigure"`).
fn form(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) -> Option<El> {
    let w = &s.first_run.wizard;
    let a = w.answers.as_ref()?;
    let err = |key: &str| w.errors.get(key);
    let host_index = setup::HOSTS
        .iter()
        .position(|(v, _)| *v == a.host)
        .unwrap_or(0);
    let host = crate::settings_pages::select(
        s,
        t,
        layer,
        ("server-host", "Where can Troupe be reached?"),
        &[setup::HOSTS[0].1, setup::HOSTS[1].1],
        Some(host_index),
        |s, i| s.wizard_set_host(setup::HOSTS[i].0),
    );
    let host = host.disabled(!s.remote_controls_allowed());
    let host_help = if !s.remote_policy_message().is_empty() {
        s.remote_policy_message()
    } else if a.host == setup::ALL {
        "Phones, tablets and computers that can reach this machine can connect."
    } else {
        "Safest. Nothing else on the network can connect."
    };
    let port = field(t, &w.port, "Port", phone, false)
        .key("server-port")
        .on_edit(|s: &mut State| {
            s.wizard_edited("port");
            &mut s.first_run.wizard.port
        });
    let channel = a.update_channel.as_deref().unwrap_or("none");
    let channel_index = setup::CHANNELS
        .iter()
        .position(|(v, ..)| *v == channel)
        .unwrap_or(0);
    let channels = crate::settings_pages::select(
        s,
        t,
        layer,
        ("server-channel", "Updates"),
        &[
            setup::CHANNELS[0].1,
            setup::CHANNELS[1].1,
            setup::CHANNELS[2].1,
        ],
        Some(channel_index),
        |s, i| s.wizard_set_channel(setup::CHANNELS[i].0),
    );
    let mut rows = vec![
        form_row(
            t,
            "server-host-row",
            "Where can Troupe be reached?",
            host_help,
            err("host"),
            host,
        ),
        form_row(
            t,
            "server-port-row",
            "Port",
            "The part after the colon in the address, like :8080.",
            err("port"),
            port,
        ),
    ];
    if a.host == setup::ALL {
        let toggle = ui::Switch::new(a.allow_remote_writes)
            .disabled(!s.remote_writes_allowed())
            .label("Let other devices make changes")
            .build(t)
            .key("server-remote-writes")
            .on_press(|s: &mut State| s.wizard_toggle_remote());
        rows.push(form_row(
            t,
            "server-remote-writes-row",
            "Let other devices make changes",
            if s.remote_policy_message().is_empty() {
                "Off: other devices can watch terminals and browse files, but can't type or edit."
            } else {
                s.remote_policy_message()
            },
            err("allowRemoteWrites"),
            toggle,
        ));
    }
    rows.push(form_row(
        t,
        "server-channel-row",
        "Updates",
        setup::CHANNELS[channel_index].2,
        err("updateChannel"),
        channels,
    ));
    let stacked = |key: &str, label: &str, help: &str, error: Option<&String>, control: El| {
        let words = col()
            .w_full()
            .gap(2.0)
            .child(
                text(label.to_owned())
                    .font(sans(12.0, 500.0, 16.0))
                    .color(t.colors.foreground),
            )
            .child(
                text(help.to_owned())
                    .font(sans(12.0, 400.0, 16.0))
                    .color(t.colors.muted_foreground)
                    .wrap(),
            );
        let mut r = col()
            .key(key.to_owned())
            .role("group")
            .label(label.to_owned())
            .w_full()
            .px(16.0)
            .py(12.0)
            .gap(10.0)
            .child(words)
            .child(control);
        if let Some(message) = error {
            r = r.child(
                text(message.clone())
                    .font(sans(12.0, 400.0, 16.0))
                    .color(t.colors.destructive)
                    .role("alert")
                    .wrap()
                    .w_full(),
            );
        }
        r
    };
    let sessions = field(t, &w.sessions_dir, "Folder for terminal data", phone, true).on_edit(
        |s: &mut State| {
            s.wizard_edited("sessionsDir");
            &mut s.first_run.wizard.sessions_dir
        },
    );
    let projects =
        field(t, &w.projects_file, "Projects list file", phone, true).on_edit(|s: &mut State| {
            s.wizard_edited("projectsFile");
            &mut s.first_run.wizard.projects_file
        });
    let mut advanced = vec![
        stacked(
            "server-sessions-dir",
            "Folder for terminal data",
            "Where Troupe keeps terminal sessions.",
            err("sessionsDir"),
            sessions,
        ),
        stacked(
            "server-projects-file",
            "Projects list file",
            "Where Troupe stores your project list.",
            err("projectsFile"),
            projects,
        ),
    ];
    if a.update_channel.is_some() {
        let interval = field(
            t,
            &w.interval,
            "How often to check for updates",
            phone,
            false,
        )
        .on_edit(|s: &mut State| {
            s.wizard_edited("updateIntervalSecs");
            &mut s.first_run.wizard.interval
        });
        advanced.push(form_row(
            t,
            "server-interval-row",
            "How often to check for updates",
            "Seconds between checks. 21600 is every 6 hours.",
            err("updateIntervalSecs"),
            interval,
        ));
    }
    let advanced = crate::settings_pages::disclosure(
        s,
        t,
        ADVANCED,
        "Advanced",
        "",
        "Where the server keeps terminal data and the project list.",
        advanced,
    );
    let mut foot = row()
        .key("server-save-row")
        .w_full()
        .gap(12.0)
        .items_center()
        .justify_end();
    if let Some(problem) = &w.form_error {
        foot = foot.child(
            text(problem.clone())
                .font(sans(12.0, 400.0, 16.0))
                .color(t.colors.destructive)
                .role("alert")
                .wrap()
                .grow(1.0)
                .min_w(0.0),
        );
    }
    let save = Button::new(if w.submitting {
        "Saving…"
    } else {
        "Save and restart"
    })
    .size(ButtonSize::Xs)
    .disabled(w.submitting)
    .build(t)
    .key("server-save")
    .on_press(|s: &mut State| s.submit_server_config());
    foot = foot.child(if phone { save.h(44.0) } else { save });
    Some(
        col()
            .key("server-form")
            .w_full()
            .gap(12.0)
            .child(card(t, "server-card", rows))
            .child(advanced)
            .child(foot),
    )
}

/// The web client's Connect another device and Server groups.
pub(crate) fn groups(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) -> Vec<El> {
    let c = &t.colors;
    let mut out = vec![crate::settings_tunnel::view(s, t, phone, layer)];
    if s.about.config.is_some() {
        let panel = col()
            .key("server-qr")
            .w_full()
            .px(16.0)
            .py(12.0)
            .child(crate::settings_pairing::panel(s, t, phone));
        out.push(described(
            t,
            "connect",
            "Connect another device",
            "Scan the QR code to open this Troupe server on a phone or tablet.",
            vec![],
            vec![card(t, "server-qr-card", vec![panel])],
        ));
    }
    let body = match s.about.load {
        Load::Failed => card(
            t,
            "server-config-error",
            vec![
                row()
                    .w_full()
                    .px(16.0)
                    .py(12.0)
                    .gap(12.0)
                    .items_center()
                    .child(
                        text("Could not load the server settings.")
                            .font(sans(12.0, 400.0, 16.0))
                            .color(c.destructive)
                            .role("alert")
                            .grow(1.0)
                            .min_w(0.0),
                    )
                    .child(
                        small(t, "Try again")
                            .key("server-retry")
                            .on_press(|s: &mut State| s.load_server_config()),
                    ),
            ],
        ),
        Load::Ready => form(s, t, phone, layer).unwrap_or_else(col),
        Load::Idle | Load::Loading => card(
            t,
            "server-config-loading",
            vec![
                row()
                    .w_full()
                    .py(24.0)
                    .gap(8.0)
                    .center()
                    .child(
                        ui::Spinner::new()
                            .size(14.0)
                            .build(c.muted_foreground, false),
                    )
                    .child(
                        text("Loading server settings")
                            .font(sans(12.0, 400.0, 16.0))
                            .color(c.muted_foreground),
                    ),
            ],
        ),
    };
    out.push(group(
        t,
        "server",
        "Server",
        vec![],
        vec![crate::settings_about::restart_warning(t), body],
    ));
    out
}
