//! Tunnel selection uses the server's host-local administration routes on every client.
use crate::{State, settings_server::AboutFetch};
use client::http::{HttpError, HttpRequest, Method};
use rune::{El, TextEdit, col, text};
use serde_json::{Value, json};
use theme::Tokens;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

#[derive(Default)]
pub struct TunnelUi {
    pub credential_available: bool,
    pub generation: u64,
    pub share_generation: u64,
    pub next_poll: f64,
    pub status: Option<Value>,
    pub health_received: bool,
    pub status_received: bool,
    pub mode: usize,
    pub id: TextEdit,
    pub credentials: TextEdit,
    pub hostname: TextEdit,
    pub url: TextEdit,
    pub loading: bool,
    pub load_failed: bool,
    pub busy: bool,
    pub running: bool,
    pub error: Option<String>,
    pub success: bool,
    pub stable_share: Option<String>,
    pub dirty: bool,
    pub share_pending: bool,
    pub share_requested: bool,
}
impl TunnelUi {
    pub fn warning(&self) -> &'static str {
        if self.mode == 0 {
            "This address changes every time the tunnel restarts"
        } else {
            "This address stays the same across restarts"
        }
    }
    pub fn preview(&self) -> Option<String> {
        (self.mode == 1 && !self.hostname.text.is_empty())
            .then(|| format!("https://{}", self.hostname.text))
    }
    pub fn validation_error(&self) -> Option<&'static str> {
        if self.mode == 2 {
            let Ok(url) = url::Url::parse(&self.url.text) else {
                return Some("invalid public URL");
            };
            if url.scheme() != "https"
                || url.host_str().is_none()
                || !url.username().is_empty()
                || url.password().is_some()
                || self.url.text.contains(['?', '#'])
            {
                return Some("public URL requires HTTPS without userinfo, query or fragment");
            }
        }
        if self.mode == 1
            && (self.id.text.trim().is_empty()
                || self.credentials.text.trim().is_empty()
                || self.hostname.text.is_empty()
                || !self
                    .hostname
                    .text
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'.' || c == b'-'))
        {
            return Some("invalid named tunnel configuration");
        }
        None
    }
    pub fn payload(&self) -> Value {
        match self.mode {
            1 => {
                json!({"mode":"named", "tunnelId":self.id.text, "credentialsFile":self.credentials.text, "hostname":self.hostname.text})
            }
            2 => json!({"mode":"external", "url":self.url.text}),
            _ => json!({"mode":"quick"}),
        }
    }
}
fn post(path: &str, body: Value) -> HttpRequest {
    HttpRequest {
        method: Method::Post,
        path: path.into(),
        body: Some(body),
        command_id: None,
    }
}
impl State {
    pub(crate) fn tunnel_allowed(&self) -> bool {
        self.remote_writes_allowed() && self.about.tunnel.credential_available
    }
    pub(crate) fn tunnel_tick(&mut self, mut wake_at: impl FnMut(f64)) {
        let open = self.overlays.is_open(crate::settings_view::APP)
            && self.settings_ui.page == Some("about");
        self.poll_tunnel(open);
        if open {
            wake_at(self.about.tunnel.next_poll.max(self.now + 0.1));
        }
    }
    pub(crate) fn poll_tunnel(&mut self, open: bool) {
        if open && self.now >= self.about.tunnel.next_poll {
            self.load_tunnel();
        }
    }
    pub(crate) fn load_tunnel(&mut self) {
        if self.about.tunnel.loading || self.about.tunnel.busy || self.about.tunnel.share_pending {
            return;
        }
        self.about.tunnel.credential_available = self
            .first_run
            .config
            .as_ref()
            .and_then(|c| c.host_local.as_ref())
            .and_then(|c| c.read())
            .is_some();
        self.about.tunnel.next_poll = self.now + 3.0;
        self.about.tunnel.loading = true;
        self.about.tunnel.health_received = false;
        self.about.tunnel.status_received = false;
        self.about.tunnel.share_requested = false;
        self.about.tunnel.load_failed = false;
        self.about_send(AboutFetch::TunnelHealth, HttpRequest::get("/health"));
        self.about_send(
            AboutFetch::TunnelStatus,
            post("/server/tunnel/status", json!({})),
        );
    }
    pub(crate) fn save_tunnel(&mut self) {
        if !self.tunnel_allowed()
            || self.about.tunnel.loading
            || self.about.tunnel.busy
            || self.about.tunnel.running
            || self.about.tunnel.load_failed
        {
            return;
        }
        if let Some(error) = self.about.tunnel.validation_error() {
            self.about.tunnel.error = Some(error.into());
            return;
        }
        self.about.tunnel.generation += 1;
        self.about.tunnel.busy = true;
        self.about.tunnel.error = None;
        self.about.tunnel.success = false;
        log::info!("[TunnelAddress] saving tunnel address");
        self.about_send(
            AboutFetch::TunnelSave,
            post("/server/tunnel", self.about.tunnel.payload()),
        );
    }
    fn request_tunnel_share(&mut self) {
        if self.about.tunnel.health_received
            && self.about.tunnel.status_received
            && self.tunnel_allowed()
            && !self.about.tunnel.share_pending
            && !self.about.tunnel.share_requested
        {
            self.about.tunnel.share_generation = self.about.tunnel.generation;
            self.about.tunnel.share_pending = true;
            self.about.tunnel.share_requested = true;
            self.about_send(
                AboutFetch::TunnelShare,
                post("/server/tunnel/share", json!({})),
            );
        }
    }
    pub(crate) fn tunnel_fetched(&mut self, tag: AboutFetch, result: Result<Value, HttpError>) {
        if tag == AboutFetch::TunnelHealth {
            self.about.tunnel.health_received = result.is_ok();
            self.first_run.remote_policy = result
                .ok()
                .and_then(|data| data["remotePolicy"].as_str().map(str::to_owned));
            self.refresh_connect_link();
            self.request_tunnel_share();
            self.ensure_pairing();
            return;
        }
        let saving = tag == AboutFetch::TunnelSave;
        if tag == AboutFetch::TunnelStatus {
            self.about.tunnel.loading = false;
        }
        if saving {
            self.about.tunnel.busy = false;
        }
        if tag == AboutFetch::TunnelShare {
            self.about.tunnel.share_pending = false;
            if self.about.tunnel.share_generation != self.about.tunnel.generation {
                self.about.tunnel.share_requested = false;
                return;
            }
            if result.is_err() {
                log::warn!("[TunnelAddress] share read failed");
                return;
            }
        }
        let data = match result {
            Ok(data) => data,
            Err(error) => {
                self.about.tunnel.load_failed = tag == AboutFetch::TunnelStatus;
                log::warn!("[TunnelAddress] request failed");
                self.about.tunnel.error = Some(if saving {
                    match error {
                        HttpError::Refused { message, .. } => message,
                        other => other.to_string(),
                    }
                } else {
                    "Could not load the tunnel address.".into()
                });
                return;
            }
        };
        if data["tunnelConfigError"].as_str().is_some() {
            self.about.tunnel.error = Some("Could not load the tunnel address.".into());
            self.about.tunnel.load_failed = true;
            return;
        }
        if let Some(writes) = data["remoteWrites"].as_bool() {
            self.about.allow_writes = writes;
        }
        if tag == AboutFetch::TunnelStatus && self.about.tunnel.status.as_ref() != Some(&data) {
            self.about.tunnel.generation += 1;
            self.about.tunnel.status = Some(data.clone());
            self.about.tunnel.share_requested = false;
            self.about.tunnel.stable_share = None;
            self.about.clear_connect_link();
        }
        let t = &mut self.about.tunnel;
        if tag != AboutFetch::TunnelShare {
            t.error = None;
            t.load_failed = false;
        }
        if tag != AboutFetch::TunnelShare {
            t.running = data["tunnelRunning"].as_bool().unwrap_or(false);
        }
        if tag == AboutFetch::TunnelStatus && !t.dirty {
            let mode = &data["tunnelMode"];
            t.mode = match mode["mode"].as_str() {
                Some("named") => 1,
                Some("external") => 2,
                _ => 0,
            };
            t.id = TextEdit::new(mode["tunnelId"].as_str().unwrap_or_default());
            t.credentials = TextEdit::new(mode["credentialsFile"].as_str().unwrap_or_default());
            t.hostname = TextEdit::new(mode["hostname"].as_str().unwrap_or_default());
            t.url = TextEdit::new(mode["url"].as_str().unwrap_or_default());
        }
        if saving {
            t.dirty = false;
            t.success = true;
            log::info!("[TunnelAddress] tunnel address saved");
        }
        if tag == AboutFetch::TunnelStatus {
            self.about.tunnel.status_received = true;
            self.request_tunnel_share();
        }
        if data["tunnel"]
            .as_str()
            .or_else(|| data["tunnelUrl"].as_str())
            .is_none()
            && self.about.tunnel.stable_share.take().is_some()
        {
            self.about.clear_connect_link();
        }
        if let Some(url) = data["tunnel"]
            .as_str()
            .or_else(|| data["tunnelUrl"].as_str())
        {
            let external = data["tunnelMode"]["mode"].as_str() == Some("external");
            let url = if external && !url.contains('#') {
                self.first_run
                    .config
                    .as_ref()
                    .and_then(|c| c.token.as_ref())
                    .map_or_else(
                        || url.to_owned(),
                        |token| {
                            format!("{url}#token={}", model::setup::encode_uri_component(token))
                        },
                    )
            } else {
                url.to_owned()
            };
            if external || url.contains("#token=") {
                self.about.tunnel.stable_share = Some(url.clone());
                let pixels = rune::Pixels::new();
                self.about.qr = model::setup::share::qr_modules(&url).map(|(side, dark)| {
                    pixels.set(
                        (side * 8) as u32,
                        (side * 8) as u32,
                        model::setup::share::qr_rgba(side, &dark, 8),
                    );
                    pixels
                });
                self.about.share = Some(model::setup::share::Share::Ready {
                    display_origin: url.split('#').next().unwrap_or(&url).into(),
                    has_token: url.contains("#token="),
                    share_url: url,
                });
            } else if self
                .about
                .tunnel
                .stable_share
                .as_deref()
                .is_some_and(|previous| previous.split('#').next() != Some(url.as_str()))
            {
                self.about.tunnel.stable_share = None;
                self.about.clear_connect_link();
                self.refresh_connect_link();
            }
        }
    }
}

pub(crate) fn view(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) -> El {
    let state = &s.about.tunnel;
    let disabled =
        !s.tunnel_allowed() || state.loading || state.busy || state.running || state.load_failed;
    let words = |value: String| {
        text(value)
            .font(sans(12.0, 400.0, 16.0))
            .color(t.colors.muted_foreground)
            .wrap()
    };
    let mut body = col().w_full().gap(12.0).padding(16.0);
    if !s.remote_policy_message().is_empty() {
        body = body.child(words(s.remote_policy_message().into()));
    }
    if state.loading {
        body = body.child(words("Loading tunnel address".into()));
    }
    if state.running {
        body = body.child(words(
            "Turn remote access off to change the address.".into(),
        ));
    }
    let select = crate::settings_pages::select(
        s,
        t,
        layer,
        ("tunnel-mode", "Tunnel address"),
        &["Quick tunnel", "Named Cloudflare tunnel", "Use my own URL"],
        Some(state.mode),
        |s, i| {
            if s.tunnel_allowed()
                && !s.about.tunnel.running
                && !s.about.tunnel.busy
                && !s.about.tunnel.loading
                && !s.about.tunnel.load_failed
            {
                s.about.tunnel.dirty = true;
                s.about.tunnel.mode = i;
                s.about.tunnel.error = None;
                s.about.tunnel.success = false;
            }
        },
    )
    .disabled(disabled);
    body = body.child(select);
    macro_rules! field {
        ($label:expr, $member:ident) => {
            let control = ui::panel_field(t, &state.$member, $label, phone).disabled(disabled);
            let control = if disabled {
                control
            } else {
                control.on_edit(|s: &mut State| {
                    s.about.tunnel.dirty = true;
                    &mut s.about.tunnel.$member
                })
            };
            body = body.child(words($label.into())).child(control);
        };
    }
    if state.mode == 1 {
        field!("Tunnel ID", id);
        field!("Credentials file path", credentials);
        field!("Hostname", hostname);
        body = body.child(words(
            "Provision DNS and Cloudflare credentials on the host. Enter only the file path."
                .into(),
        ));
        if let Some(preview) = state.preview() {
            body = body.child(words(preview));
        }
    } else if state.mode == 2 {
        field!("HTTPS URL", url);
        body = body.child(words(
            "Route this address to the host before saving.".into(),
        ));
    }
    body = body.child(words(state.warning().into())).child(
        Button::new(if state.busy {
            "Saving…"
        } else {
            "Save and start tunnel"
        })
        .variant(ButtonVariant::Secondary)
        .size(ButtonSize::Xs)
        .disabled(disabled)
        .build(t)
        .on_press(|s: &mut State| s.save_tunnel()),
    );
    if let Some(error) = &state.error {
        body = body.child(words(error.clone()).role("alert"));
    }
    if state.error.is_some() && !state.busy {
        body = body.child(
            Button::new("Try again")
                .variant(ButtonVariant::Secondary)
                .size(ButtonSize::Xs)
                .build(t)
                .on_press(|s: &mut State| s.load_tunnel()),
        );
    }
    if !crate::settings_about::is_web(s)
        && state.stable_share.is_some()
        && s.remote_writes_allowed()
    {
        body = body.child(crate::settings_server::qr_panel(s, t, phone));
    }
    if state.success {
        body = body.child(words("Tunnel address saved".into()).role("status"));
    }
    ui::settings::group(
        t,
        "tunnel-address",
        "Tunnel address",
        vec![],
        vec![ui::settings::card(t, "tunnel-address-card", vec![body])],
    )
}

#[cfg(test)]
#[path = "settings_tunnel_tests.rs"]
mod tests;
