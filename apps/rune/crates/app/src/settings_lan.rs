//! Remote access → Advanced → **Same Wi-Fi** (#2840 spec section 2.3; React
//! `ConnectionGroup` `lan` row): the host's LAN listener. The state comes from the tunnel share
//! read (`ListenersStatus.lan`, host-local only), and the switch sends `listeners_set_lan
//! {enabled}` over the host-local `/ws`, as Web address Off sends `listeners_set_tunnel`.
//! Desktop only, as React shows it only on the desktop while remote access runs; Rune's host
//! always runs.
//!
//! Devices → old access link → **Rotate token** goes the same way: `listeners_rotate_token {}`
//! over the host-local `/ws`, so only the host's own client offers it.
//!
//! Boundary logs record the change only, never the LAN URL (it carries the remote token).

use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

use crate::State;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LanUi {
    /// A share read has said whether the LAN listener runs: the row draws only then.
    pub read: bool,
    /// The LAN listener's first address, without its `#token=` fragment, while it runs.
    pub url: Option<String>,
    /// A Same Wi-Fi change is out.
    pub saving: bool,
    /// Why the last change failed; cleared when it is tried again.
    pub error: Option<String>,
}

/// Devices → old access link → Rotate token.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TokenRotationUi {
    /// A rotation is out.
    pub saving: bool,
    /// The host's reason the last rotation failed; cleared when it is tried again.
    pub error: Option<String>,
}

impl LanUi {
    /// Read `lan` from a `ListenersStatus` (the share read, or the `listeners_set_lan` reply).
    pub fn read_status(&mut self, status: &Value) {
        self.read = true;
        self.url = match &status["lan"] {
            Value::Null => None,
            lan => Some(
                lan["urls"]
                    .as_array()
                    .and_then(|urls| urls.first())
                    .and_then(Value::as_str)
                    .map(|url| url.split('#').next().unwrap_or(url).to_owned())
                    .unwrap_or_default(),
            ),
        };
    }

    /// The LAN listener runs.
    #[must_use]
    pub fn on(&self) -> bool {
        self.url.is_some()
    }
}

impl State {
    /// The row shows on the desktop once the host's LAN state is known (React: desktop while
    /// remote access runs).
    pub(crate) fn lan_row_shown(&self) -> bool {
        !crate::settings_about::is_web(self) && self.about.tunnel.lan.read
    }

    /// The Same Wi-Fi switch.
    pub(crate) fn set_lan(&mut self, on: bool) {
        if self.about.tunnel.lan.saving {
            return;
        }
        self.about.tunnel.lan.saving = true;
        self.about.tunnel.lan.error = None;
        log::info!("[remote-access] Same Wi-Fi -> {on}");
        self.call(WsRequestType::ListenersSetLan, json!({ "enabled": on }), crate::sync::Pending::SetLan);
    }

    /// Rotate token: a new server token, so devices on the old access link stop joining.
    pub(crate) fn rotate_server_token(&mut self) {
        if self.remote_access.rotation.saving || !self.lan_row_shown() {
            return;
        }
        self.remote_access.rotation = TokenRotationUi { saving: true, error: None };
        log::info!("[remote-access] rotating the server token");
        self.command(WsRequestType::ListenersRotateToken, json!({}), crate::sync::Pending::RotateToken);
    }

    /// The host answered `listeners_rotate_token`: read the listeners and the devices again.
    pub(crate) fn server_token_rotated(&mut self, result: Result<Option<Value>, WsError>) {
        self.remote_access.rotation.saving = false;
        match result {
            Ok(_) => {
                log::info!("[remote-access] server token rotated");
                self.about.tunnel.next_poll = self.now;
                self.load_tunnel();
                self.refresh_devices();
            }
            Err(error) => {
                log::warn!("[remote-access] rotating the server token failed");
                self.remote_access.rotation.error = Some(error.message);
            }
        }
    }

    /// The host answered `listeners_set_lan` with its listeners' status.
    pub(crate) fn lan_set_replied(&mut self, result: Result<Option<Value>, WsError>) {
        self.about.tunnel.lan.saving = false;
        match result {
            Ok(status) => {
                if let Some(status) = status {
                    self.about.tunnel.lan.read_status(&status);
                }
                log::info!("[remote-access] Same Wi-Fi changed (on={})", self.about.tunnel.lan.on());
                self.about.tunnel.next_poll = self.now;
                self.load_tunnel();
            }
            Err(error) => {
                log::warn!("[remote-access] changing Same Wi-Fi failed");
                self.about.tunnel.lan.error = Some(error.message.clone());
            }
        }
    }
}
