//! Tunnel selection uses the server's host-local administration routes on every client. Its
//! row is Remote access > How devices connect > Web address (`settings_remote_access_connection_view`).
use client::http::{HttpError, HttpRequest, Method};
use rune::TextEdit;
use serde_json::{Value, json};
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
    /// Off may stop a running address: the desktop, whose host-local `/ws` can send
    /// `listeners_set_tunnel {enabled: false}` (React `canTurnOff = isDesktop`).
    pub can_turn_off: bool,
    /// Off is picked while an address runs; Save stops it.
    pub off_picked: bool,
    /// Same Wi-Fi: the host's LAN listener (`settings_lan`).
    pub lan: crate::settings_lan::LanUi,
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
    /// The Web address select (#2840 spec, How devices connect): each option's copy key and
    /// the tunnel mode it picks; `None` is Off. Off is offered while no address runs, and on the
    /// desktop also while one runs (saving it stops the address). The Troupe Connect address
    /// shows when the host may select it.
    pub fn web_address_options(&self) -> Vec<(&'static str, Option<usize>)> {
        let mut options = Vec::new();
        if !self.running || self.can_turn_off { options.push(("connection.webAddress.off", None)); }
        if self.connect_hostname.is_some() || self.mode == MANAGED { options.push(("connection.webAddress.connect", Some(MANAGED))); }
        options.push(("connection.webAddress.quick", Some(0)));
        options.push(("connection.webAddress.named", Some(1)));
        options.push(("connection.webAddress.custom", Some(2)));
        options
    }
    /// Off is the choice while no address runs and none was picked.
    pub fn web_address_off(&self) -> bool {
        (!self.running && !self.dirty) || self.off_picked
    }
    /// The select's chosen option in [`Self::web_address_options`].
    pub fn web_address_index(&self) -> usize {
        let chosen = (!self.web_address_off()).then_some(self.mode);
        self.web_address_options().iter().position(|(_, mode)| *mode == chosen).unwrap_or(0)
    }
    /// Pick option `index` of the select.
    pub fn pick_web_address(&mut self, index: usize) {
        let Some((_, mode)) = self.web_address_options().get(index).copied() else { return };
        self.error = None;
        self.success = false;
        match mode {
            // Off while an address runs is a change Save applies (it stops the address).
            None => { self.off_picked = self.running; self.dirty = self.running; }
            Some(mode) => { self.off_picked = false; self.dirty = true; self.mode = mode; }
        }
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

    /// The web address follows the saved End-to-end encrypted only switch, as the host and React's
    /// `addressBlocked` do; `relay_only` alone misses it once the computer is unlinked.
    pub(crate) fn web_address_blocked(&self) -> bool {
        self.about.tunnel.relay_only || self.troupe_connect.model.host_status.as_ref().is_some_and(|h| h.e2ee_only)
    }

    pub(crate) fn tunnel_allowed(&self) -> bool {
        self.remote_writes_allowed() && self.about.tunnel.credential_available
    }
    pub(crate) fn tunnel_tick(&mut self, mut wake_at: impl FnMut(f64)) {
        let open = self.remote_access_open();
        self.poll_tunnel(open);
        if open { wake_at(self.about.tunnel.next_poll.max(self.now + 0.1)); }
    }
    pub(crate) fn poll_tunnel(&mut self, open: bool) {
        if open && self.now >= self.about.tunnel.next_poll { self.load_tunnel(); }
    }
    pub(crate) fn load_tunnel(&mut self) {
        if self.about.tunnel.loading || self.about.tunnel.busy || self.about.tunnel.share_pending { return; }
        self.about.tunnel.credential_available = self.first_run.config.as_ref().and_then(|c| c.host_local.as_ref()).and_then(|c| c.read()).is_some();
        self.about.tunnel.can_turn_off = !crate::settings_about::is_web(self);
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
        // Saving while the address runs restarts only the address (the host stops and reopens the
        // tunnel on a mode change); open devices reconnect (#2840: no more "turn it off first").
        if !self.tunnel_allowed() || self.about.tunnel.loading || self.about.tunnel.busy || self.about.tunnel.load_failed || self.web_address_blocked() { return; }
        if self.about.tunnel.off_picked {
            self.stop_tunnel();
            return;
        }
        if let Some(error) = self.about.tunnel.validation_error() { self.about.tunnel.error = Some(error.into()); return; }
        self.about.tunnel.generation += 1;
        self.about.tunnel.busy = true;
        self.about.tunnel.error = None;
        self.about.tunnel.success = false;
        log::info!("[TunnelAddress] saving tunnel address");
        self.about_send(AboutFetch::TunnelSave, post("/server/tunnel", self.about.tunnel.payload()));
    }
    /// Web address Off on the desktop while an address runs: the host stops it
    /// (`listeners_set_tunnel {enabled: false}` over the host-local `/ws`, as React's desktop
    /// restart does with no tunnel mode).
    fn stop_tunnel(&mut self) {
        self.about.tunnel.busy = true;
        self.about.tunnel.error = None;
        self.about.tunnel.success = false;
        log::info!("[TunnelAddress] stopping the web address");
        self.call(
            troupe_protocol::ws::WsRequestType::ListenersSetTunnel,
            json!({ "enabled": false }),
            crate::sync::Pending::StopTunnel,
        );
    }
    /// The host answered the stop: the address is off; read the status again.
    pub(crate) fn tunnel_stopped(&mut self, result: Result<Option<Value>, troupe_protocol::ws::WsError>) {
        self.about.tunnel.busy = false;
        match result {
            Ok(_) => {
                log::info!("[TunnelAddress] web address stopped");
                let t = &mut self.about.tunnel;
                t.off_picked = false;
                t.dirty = false;
                t.running = false;
                t.success = true;
                if let Some(status) = t.status.as_mut() { status["tunnel"] = Value::Null; status["tunnelRunning"] = json!(false); }
                t.generation += 1;
                t.next_poll = self.now;
                self.load_tunnel();
            }
            Err(error) => {
                log::warn!("[TunnelAddress] stopping the web address failed");
                self.about.tunnel.error = Some(error.message.clone());
            }
        }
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
        // An answer older than the last confirmed "Let my devices make changes" change, or one
        // that lands while a change is saving, does not touch the host-writes state.
        let writes_fresh = !matches!(tag, AboutFetch::TunnelStatus | AboutFetch::TunnelShare) || self.host_writes_read_fresh();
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
            if writes_fresh { self.device_trust_host_writes_updated(host_writes); }
            if result.is_err() { log::warn!("[TunnelAddress] share read failed"); return; }
            // The full status carries the LAN listener (Same Wi-Fi).
            if let Ok(data) = result.as_ref() { self.about.tunnel.lan.read_status(data); }
        }
        let data = match result {
            Ok(data) => data,
            Err(error) => {
                self.about.tunnel.load_failed = tag == AboutFetch::TunnelStatus;
                if tag == AboutFetch::TunnelStatus && writes_fresh { self.host_writes_unreadable(); }
                log::warn!("[TunnelAddress] request failed");
                self.about.tunnel.error = Some(if saving { match error { HttpError::Refused { message, .. } => message, other => other.to_string() } } else { "Could not load the tunnel address.".into() });
                return;
            }
        };
        if data["tunnelConfigError"].as_str().is_some() {
            if tag == AboutFetch::TunnelStatus && writes_fresh { self.host_writes_unreadable(); }
            self.about.tunnel.error = Some("Could not load the tunnel address.".into());
            self.about.tunnel.load_failed = true;
            return;
        }
        if let Some(writes) = data["remoteWrites"].as_bool().filter(|_| writes_fresh || saving) {
            self.about.allow_writes = writes;
            // Remote access's "Let my devices make changes" follows the same host setting.
            self.troupe_connect.notice_host_writes = Some(writes);
        }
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
        if saving {
            // The cached status still names the previous address: drop it and read the new one,
            // so the Web address row never shows or copies the old URL.
            if let Some(status) = self.about.tunnel.status.as_mut() { status["tunnel"] = Value::Null; }
            self.about.tunnel.generation += 1;
            // In flight like a load: no second save starts before the new status lands.
            self.about.tunnel.loading = true;
            self.about_send(AboutFetch::TunnelStatus, post("/server/tunnel/status", json!({})));
        }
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

#[cfg(test)]
#[path = "settings_tunnel_tests.rs"]
mod tests;
