//! Tunnel selection uses the server's host-local administration routes on every client.
use ui::overlay::FieldMenu as _;
use client::http::{HttpError, HttpRequest, Method};
use rune::{El, TextEdit, col, text};
use serde_json::{Value, json};
use theme::Tokens;
use ui::{Button, ButtonSize, ButtonVariant};
use ui::type_::sans;
use crate::{State, settings_server::AboutFetch};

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
    /// A tunnel poll has read the host's remote-writes setting (`/server/tunnel/share`), so the
    /// pairing panel mints at the access the host permits instead of View only first.
    pub host_writes_read: bool,
    pub dirty: bool,
    pub share_pending: bool,
    pub share_requested: bool,
    /// The Troupe Connect address when the host may select it (`connectTunnel.hostname`).
    pub connect_hostname: Option<String>,
    /// Why the Troupe Connect address cannot be selected (`connectTunnel.unavailableReason`).
    pub connect_unavailable: Option<&'static str>,
    /// "End-to-end encrypted relay only" is on (`connectTunnel.unavailableReason == "e2ee-only"`),
    /// which keeps the tunnel off and so leaves pairing without a route (#2840).
    pub relay_only: bool,
}
/// Index of "Troupe Connect address (stable)" in the tunnel address select.
pub const MANAGED: usize = 3;
/// Mirrors the host's `ConnectTunnelUnavailable::message`.
pub fn connect_unavailable_message(reason: &str) -> Option<&'static str> {
    match reason {
        "e2ee-only" => Some("The Troupe Connect address is off while end-to-end encrypted relay only is on."),
        "not-provisioned" => Some("Troupe Connect has not assigned this host an address yet."),
        _ => None,
    }
}
impl TunnelUi {
    pub fn options(&self) -> Vec<&'static str> {
        let mut options = vec!["Quick tunnel", "Named Cloudflare tunnel", "Use my own URL"];
        if self.connect_hostname.is_some() || self.mode == MANAGED { options.push("Troupe Connect address (stable)"); }
        options
    }
    pub fn warning(&self) -> &'static str {
        if self.mode == 0 { "This address changes every time the tunnel restarts" }
        else { "This address stays the same across restarts" }
    }
    pub fn preview(&self) -> Option<String> {
        if self.mode == MANAGED { return self.connect_hostname.as_ref().map(|host| format!("https://{host}")); }
        (self.mode == 1 && !self.hostname.text.is_empty()).then(|| format!("https://{}", self.hostname.text))
    }
    pub fn validation_error(&self) -> Option<&'static str> {
        if self.mode == 2 {
            let Ok(url) = url::Url::parse(&self.url.text) else { return Some("invalid public URL") };
            if url.scheme() != "https" || url.host_str().is_none() || !url.username().is_empty() || url.password().is_some() || self.url.text.contains(['?', '#']) { return Some("public URL requires HTTPS without userinfo, query or fragment"); }
        }
        if self.mode == 1 && (self.id.text.trim().is_empty() || self.credentials.text.trim().is_empty() || self.hostname.text.is_empty() || !self.hostname.text.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'.' || c == b'-')) { return Some("invalid named tunnel configuration"); }
        None
    }
    pub fn payload(&self) -> Value {
        match self.mode {
            1 => json!({"mode":"named", "tunnelId":self.id.text, "credentialsFile":self.credentials.text, "hostname":self.hostname.text}),
            2 => json!({"mode":"external", "url":self.url.text}),
            MANAGED => json!({"mode":"managed"}),
            _ => json!({"mode":"quick"}),
        }
    }
}
fn post(path: &str, body: Value) -> HttpRequest {
    HttpRequest { method: Method::Post, path: path.into(), body: Some(body), command_id: None }
}
impl State {
    /// "Pair a device" has no route on this desktop: End-to-end encrypted relay only keeps the
    /// tunnel off, so `pairing.create` would fail with `PAIRING_UNAVAILABLE` (#2840). Connect
    /// devices enroll by signing in to Troupe Connect instead (React `relayOnlyBlocksPairing`).
    pub(crate) fn pairing_blocked_by_relay_only(&self) -> bool {
        !crate::settings_about::is_web(self) && self.about.tunnel.relay_only && !self.about.tunnel.running
    }

    pub(crate) fn tunnel_allowed(&self) -> bool {
        self.remote_writes_allowed() && self.about.tunnel.credential_available
    }
    /// The desktop Tunnel address card shows the device-trust pairing panel: remote access runs
    /// and, when the poll can read it, the host's remote-writes setting is known.
    pub(crate) fn tunnel_card_pairs(&self) -> bool {
        self.about.tunnel.running && (self.about.tunnel.host_writes_read || !self.tunnel_allowed())
    }
    pub(crate) fn tunnel_tick(&mut self, mut wake_at: impl FnMut(f64)) {
        let open = self.overlays.is_open(crate::settings_view::APP) && self.settings_ui.page == Some("about");
        self.poll_tunnel(open);
        if open { wake_at(self.about.tunnel.next_poll.max(self.now + 0.1)); }
    }
    pub(crate) fn poll_tunnel(&mut self, open: bool) {
        if open && self.now >= self.about.tunnel.next_poll { self.load_tunnel(); }
    }
    pub(crate) fn load_tunnel(&mut self) {
        if self.about.tunnel.loading || self.about.tunnel.busy || self.about.tunnel.share_pending { return; }
        self.about.tunnel.credential_available = self.first_run.config.as_ref().and_then(|c| c.host_local.as_ref()).and_then(|c| c.read()).is_some();
        // No host-local credential: this poll cannot read the host's remote-writes setting.
        if !self.about.tunnel.credential_available { self.host_writes_unreadable(); }
        self.about.tunnel.next_poll = self.now + 3.0;
        self.about.tunnel.loading = true;
        self.about.tunnel.health_received = false;
        self.about.tunnel.status_received = false;
        self.about.tunnel.share_requested = false;
        self.about.tunnel.load_failed = false;
        self.about_send(AboutFetch::TunnelHealth, HttpRequest::get("/health"));
        self.about_send(AboutFetch::TunnelStatus, post("/server/tunnel/status", json!({})));
    }
    pub(crate) fn save_tunnel(&mut self) {
        if !self.tunnel_allowed() || self.about.tunnel.loading || self.about.tunnel.busy || self.about.tunnel.running || self.about.tunnel.load_failed { return; }
        if let Some(error) = self.about.tunnel.validation_error() { self.about.tunnel.error = Some(error.into()); return; }
        self.about.tunnel.generation += 1;
        self.about.tunnel.busy = true;
        self.about.tunnel.error = None;
        self.about.tunnel.success = false;
        log::info!("[TunnelAddress] saving tunnel address");
        self.about_send(AboutFetch::TunnelSave, post("/server/tunnel", self.about.tunnel.payload()));
    }
    /// A poll could not read the host's remote-writes setting: Full control fails closed, and
    /// device trust re-mints an open Full control code as View only.
    fn host_writes_unreadable(&mut self) {
        if self.about.host_allows_writes { self.device_trust_host_writes_updated(false); }
    }
    fn request_tunnel_share(&mut self) {
        let t = &self.about.tunnel;
        if t.health_received && t.status_received && !self.tunnel_allowed() { self.host_writes_unreadable(); }
        if self.about.tunnel.health_received && self.about.tunnel.status_received && self.tunnel_allowed() && !self.about.tunnel.share_pending && !self.about.tunnel.share_requested {
            self.about.tunnel.share_generation = self.about.tunnel.generation;
            self.about.tunnel.share_pending = true;
            self.about.tunnel.share_requested = true;
            self.about_send(AboutFetch::TunnelShare, post("/server/tunnel/share", json!({})));
        }
    }
    pub(crate) fn tunnel_fetched(&mut self, tag: AboutFetch, result: Result<Value, HttpError>) {
        if tag == AboutFetch::TunnelHealth {
            // `/health` `allowRemoteWrites` is write admission for THIS peer (always true over
            // loopback), not the host's remote-writes setting, so it never feeds Full control.
            self.about.tunnel.health_received = result.is_ok();
            let failed = result.is_err();
            self.first_run.remote_policy = result.ok().and_then(|data| data["remotePolicy"].as_str().map(str::to_owned));
            // This poll cannot read the host setting; the policy is already unresolved, so the
            // reconcile below clears pairing instead of minting a View only code first.
            if failed { self.about.host_allows_writes = false; }
            self.refresh_connect_link();
            self.request_tunnel_share();
            self.device_trust_reconcile();
            return;
        }
        let saving = tag == AboutFetch::TunnelSave;
        if tag == AboutFetch::TunnelStatus { self.about.tunnel.loading = false; }
        if saving { self.about.tunnel.busy = false; }
        if tag == AboutFetch::TunnelShare {
            self.about.tunnel.share_pending = false;
            if self.about.tunnel.share_generation != self.about.tunnel.generation {
                // The status changed under this read: read the setting again for the new status.
                self.about.tunnel.share_requested = false;
                self.request_tunnel_share();
                return;
            }
            // The host's remote-writes setting (`ListenersStatus.remoteWrites`, React
            // `remoteStatus.allowWrites`); a failed or missing read fails closed to View only.
            let host_writes = result.as_ref().is_ok_and(|data| data["remoteWrites"] == json!(true));
            self.about.tunnel.host_writes_read = true;
            self.device_trust_host_writes_updated(host_writes);
            if result.is_err() { log::warn!("[TunnelAddress] share read failed"); return; }
        }
        let data = match result {
            Ok(data) => data,
            Err(error) => {
                self.about.tunnel.load_failed = tag == AboutFetch::TunnelStatus;
                if tag == AboutFetch::TunnelStatus { self.host_writes_unreadable(); }
                log::warn!("[TunnelAddress] request failed");
                self.about.tunnel.error = Some(if saving { match error { HttpError::Refused { message, .. } => message, other => other.to_string() } } else { "Could not load the tunnel address.".into() });
                return;
            }
        };
        if data["tunnelConfigError"].as_str().is_some() {
            if tag == AboutFetch::TunnelStatus { self.host_writes_unreadable(); }
            self.about.tunnel.error = Some("Could not load the tunnel address.".into());
            self.about.tunnel.load_failed = true;
            return;
        }
        if let Some(writes) = data["remoteWrites"].as_bool() { self.about.allow_writes = writes; }
        if tag == AboutFetch::TunnelStatus && self.about.tunnel.status.as_ref() != Some(&data) {
            self.about.tunnel.generation += 1;
            self.about.tunnel.status = Some(data.clone());
            self.about.tunnel.share_requested = false;
        }
        let t = &mut self.about.tunnel;
        if tag != AboutFetch::TunnelShare { t.error = None; t.load_failed = false; }
        if tag != AboutFetch::TunnelShare { t.running = data["tunnelRunning"].as_bool().unwrap_or(false); }
        if tag == AboutFetch::TunnelStatus {
            let connect = &data["connectTunnel"];
            t.connect_hostname = connect["available"].as_bool().unwrap_or(false).then(|| connect["hostname"].as_str().map(str::to_owned)).flatten();
            t.connect_unavailable = connect["unavailableReason"].as_str().and_then(connect_unavailable_message);
            t.relay_only = connect["unavailableReason"].as_str() == Some("e2ee-only");
        }
        if tag == AboutFetch::TunnelStatus && !t.dirty {
            let mode = &data["tunnelMode"];
            t.mode = match mode["mode"].as_str() { Some("named") => 1, Some("external") => 2, Some("managed") => MANAGED, _ => 0 };
            t.id = TextEdit::new(mode["tunnelId"].as_str().unwrap_or_default());
            t.credentials = TextEdit::new(mode["credentialsFile"].as_str().unwrap_or_default());
            t.hostname = TextEdit::new(mode["hostname"].as_str().unwrap_or_default());
            t.url = TextEdit::new(mode["url"].as_str().unwrap_or_default());
        }
        if saving { t.dirty = false; t.success = true; log::info!("[TunnelAddress] tunnel address saved"); }
        if tag == AboutFetch::TunnelStatus {
            self.about.tunnel.status_received = true;
            self.request_tunnel_share();
        }
        // The card never builds a share link from the tunnel address: its QR and Copy link come
        // from device trust's single-use `pairing.create` (React `RemoteAccessPopover` mounts
        // `ServerQrPanel`). Remote access starting or stopping mounts or unmounts that panel.
        if tag != AboutFetch::TunnelShare { self.device_trust_reconcile(); }
    }
}

pub(crate) fn view(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) -> El {
    let state = &s.about.tunnel;
    let disabled = !s.tunnel_allowed() || state.loading || state.busy || state.running || state.load_failed;
    let words = |value: String| text(value).font(sans(12.0, 400.0, 16.0)).color(t.colors.muted_foreground).wrap();
    let mut body = col().w_full().gap(12.0).padding(16.0);
    if !s.remote_policy_message().is_empty() { body = body.child(words(s.remote_policy_message().into())); }
    if state.loading { body = body.child(words("Loading tunnel address".into())); }
    if state.running { body = body.child(words("Turn remote access off to change the address.".into())); }
    // React draws this one with the base `SelectTrigger` (`h-10`, `text-sm`), not `SettingsSelect`.
    let options = state.options();
    let select = ui::overlay::Select::new("select-tunnel-mode", &options)
        .value(Some(state.mode))
        .label("Tunnel address")
        .width(240.0)
        .height(40.0)
        .text_size(14.0)
        .touch(phone)
        .open(s.settings_ui.select == Some("tunnel-mode"))
        .on_open(|s: &mut State| s.open_select("tunnel-mode"))
        .on_pick(|s: &mut State, i| {
            s.close_select();
            if s.tunnel_allowed() && !s.about.tunnel.running && !s.about.tunnel.busy && !s.about.tunnel.loading && !s.about.tunnel.load_failed { s.about.tunnel.dirty = true; s.about.tunnel.mode = i; s.about.tunnel.error = None; s.about.tunnel.success = false; }
        })
        .on_close(|s: &mut State| s.close_select())
        .build(t, layer)
        .disabled(disabled);
    body = body.child(select);
    if let Some(reason) = state.connect_unavailable { body = body.child(words(reason.into())); }
    if state.mode == MANAGED && let Some(preview) = state.preview() { body = body.child(words(preview)); }
    macro_rules! field {
        ($label:expr, $member:ident) => {
            let control = ui::panel_field(t, &state.$member, $label, phone).disabled(disabled);
            let control = if disabled { control } else { control.key(concat!("tunnel-", stringify!($member))).on_edit_menu(|s: &mut State| &mut s.about.tunnel.$member).on_input_change(|s: &mut State, _| s.about.tunnel.dirty = true) };
            body = body.child(words($label.into())).child(control);
        };
    }
    if state.mode == 1 {
        field!("Tunnel ID", id); field!("Credentials file path", credentials); field!("Hostname", hostname);
        body = body.child(words("Provision DNS and Cloudflare credentials on the host. Enter only the file path.".into()));
        if let Some(preview) = state.preview() { body = body.child(words(preview)); }
    } else if state.mode == 2 {
        field!("HTTPS URL", url);
        body = body.child(words("Route this address to the host before saving.".into()));
    }
    body = body.child(words(state.warning().into())).child(Button::new(if state.busy { "Saving…" } else { "Save and start tunnel" }).variant(ButtonVariant::Secondary).size(ButtonSize::Xs).disabled(disabled).build(t).on_press(|s: &mut State| s.save_tunnel()));
    if let Some(error) = &state.error { body = body.child(words(error.clone()).role("alert")); }
    if state.error.is_some() && !state.busy { body = body.child(Button::new("Try again").variant(ButtonVariant::Secondary).size(ButtonSize::Xs).build(t).on_press(|s: &mut State| s.load_tunnel())); }
    if !crate::settings_about::is_web(s) && s.device_trust_inputs().connect_card {
        body = body.child(col().key("tunnel-pairing").w_full().child(crate::device_trust_view::pairing_panel(s, t, phone)));
    }
    if state.success { body = body.child(words("Tunnel address saved".into()).role("status")); }
    ui::settings::group(t, "tunnel-address", "Tunnel address", vec![], vec![ui::settings::card(t, "tunnel-address-card", vec![body])])
}

#[cfg(test)]
#[path = "settings_tunnel_tests.rs"]
mod tests;
