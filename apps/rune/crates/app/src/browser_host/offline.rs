//! The local-dev-server offline page (`BrowserOfflineView`) and the port
//! probe that shows it (`browserCheckLocalPort`).
//!
//! A navigation to `localhost` or `127.0.0.1` asks the host whether that port
//! accepts a connection before the pane opens a Chromium tab. A closed port
//! draws "Cannot connect to {host}" with Retry and, when the project has a
//! folder, Open terminal. While that page is on screen the pane probes again
//! every 2 seconds and reloads when the port starts listening.

use model::browser::{BrowserLoadError, SessionEvent, parse_localhost_port, step_session};
use model::workspace::Tab;
use rune::{El, Tx, col, el, icon, row, text};
use serde_json::{Value, json};
use theme::Tokens;
use theme::icons as i;
use troupe_protocol::ws::WsError;
use ui::type_::{mono, sans};
use ui::{Button, ButtonSize, ButtonVariant};

use super::state::{PortProbe, ProbeKind};
use super::{BrowserWsPending, now_u64};
use crate::State;
use crate::sync::Pending;

/// React's `setInterval` cadence for the offline page.
const REPROBE_SECS: f64 = 2.0;

const REFUSED: &str = "ERR_CONNECTION_REFUSED";

fn refused_message(port: u16) -> String {
    format!(
        "No local server is listening on port {port}. Start your dev server or check the port number."
    )
}

/// `error.host.startsWith('localhost') || error.host.startsWith('127.0.0.1')`.
fn host_is_local(host: &str) -> bool {
    host.starts_with("localhost") || host.starts_with("127.0.0.1")
}

impl State {
    /// The host view is the page it was already showing when the offline
    /// page opened. A different address is a new navigation and is applied.
    pub(super) fn offline_keeps_url(&self, tab_id: &str, host_url: &str) -> bool {
        let Some(stale) = self
            .browser
            .panes
            .get(tab_id)
            .and_then(|rt| rt.stale_host_url.clone())
        else {
            return false;
        };
        self.browser.session.tabs.get(tab_id).is_some_and(|tab| {
            tab.load_error.is_some() && host_url == stale
        })
    }

    /// React's Back while the offline page is up: return to `previousUrl`
    /// instead of walking the host history past the page it never left.
    pub(super) fn browser_back_from_offline(&mut self, tab_id: &str) -> bool {
        let Some(prev) = self.browser.session.tabs.get(tab_id).and_then(|tab| {
            if tab.load_error.is_some() {
                tab.previous_url.clone()
            } else {
                None
            }
        }) else {
            return false;
        };
        log::info!("[browser] back leaves the offline page for the previous address");
        if let Some(rt) = self.browser.panes.get_mut(tab_id) {
            rt.stale_host_url = None;
        }
        self.browser_navigate(tab_id, &prev);
        true
    }

    /// Drops a host view of the page already on screen. A different address
    /// clears the offline error so the caller can apply that view.
    /// Returns true when the caller should ignore the view.
    pub(super) fn prepare_offline_host_view(&mut self, tab_id: &str, host_url: &str) -> bool {
        if self.offline_keeps_url(tab_id, host_url) {
            log::info!(
                "[browser] keeping the offline page; the host view is the page it already showed"
            );
            return true;
        }
        let replaced = self.browser.session.tabs.get(tab_id).is_some_and(|tab| {
            tab.load_error.is_some() && tab.url != host_url
        });
        if !replaced {
            return false;
        }
        log::info!("[browser] a host navigation replaced the offline page");
        step_session(
            &mut self.browser.session,
            SessionEvent::SetLoadError(tab_id.to_owned(), None),
            now_u64(),
        );
        if let Some(rt) = self.browser.panes.get_mut(tab_id) {
            rt.stale_host_url = None;
        }
        false
    }

    /// Probes `port` before opening or reloading `url` on `tab_id`.
    pub(super) fn start_port_probe(
        &mut self,
        tab_id: &str,
        url: &str,
        host: &str,
        port: u16,
        notify: bool,
        kind: ProbeKind,
    ) {
        let Some(rt) = self.browser.panes.get_mut(tab_id) else {
            return;
        };
        rt.probe_seq = rt.probe_seq.saturating_add(1);
        let seq = rt.probe_seq;
        rt.probe_inflight = true;
        log::info!("[browser] probing local port {port}");
        self.raw_call(
            "browser_check_local_port",
            json!({ "port": port }),
            Pending::Browser(BrowserWsPending::CheckPort(PortProbe {
                tab_id: tab_id.to_owned(),
                url: url.to_owned(),
                host: host.to_owned(),
                port,
                seq,
                notify,
                kind,
            })),
        );
    }

    /// Sends `url` on, or probes first when it is a loopback address.
    pub(super) fn browser_open_user_url(&mut self, tab_id: &str, url: &str) {
        if let Some((host, port)) = parse_localhost_port(url) {
            self.start_port_probe(tab_id, url, &host, port, false, ProbeKind::Gate);
        } else {
            self.browser_navigate_with(tab_id, json!({ "url": url }), url);
        }
    }

    /// Applies one port-probe reply. A stale `seq` or a url the user has left is ignored.
    pub(super) fn browser_port_probe_reply(
        &mut self,
        probe: PortProbe,
        result: Result<Option<Value>, WsError>,
    ) {
        let current = self
            .browser
            .panes
            .get(&probe.tab_id)
            .is_some_and(|rt| rt.probe_seq == probe.seq);
        if !current {
            log::info!("[browser] ignoring a superseded local port probe");
            return;
        }
        if let Some(rt) = self.browser.panes.get_mut(&probe.tab_id) {
            rt.probe_inflight = false;
        }
        let url_now = self
            .browser
            .session
            .tabs
            .get(&probe.tab_id)
            .map(|t| t.url.clone())
            .unwrap_or_default();
        if url_now != probe.url {
            log::info!("[browser] ignoring a local port probe for a url the tab has left");
            return;
        }
        match result {
            Ok(Some(v)) => {
                let listening = v.get("listening").and_then(Value::as_bool).unwrap_or(false);
                if listening {
                    log::info!(
                        "[browser] local port {} is listening; loading the page",
                        probe.port
                    );
                    self.load_probed_url(&probe);
                } else {
                    log::info!("[browser] local port {} is not listening", probe.port);
                    self.show_port_offline(&probe);
                }
            }
            Ok(None) => {
                log::warn!("[browser] local port probe returned no payload");
                if probe.kind == ProbeKind::Gate {
                    self.load_probed_url(&probe);
                } else {
                    self.schedule_reprobe(&probe.tab_id);
                }
            }
            Err(e) => {
                log::warn!("[browser] local port probe failed: {}", e.code);
                if probe.kind == ProbeKind::Gate {
                    self.load_probed_url(&probe);
                } else {
                    self.schedule_reprobe(&probe.tab_id);
                }
            }
        }
    }

    fn load_probed_url(&mut self, probe: &PortProbe) {
        step_session(
            &mut self.browser.session,
            SessionEvent::SetLoadError(probe.tab_id.clone(), None),
            now_u64(),
        );
        self.browser_navigate_with(&probe.tab_id, json!({ "url": probe.url }), &probe.url);
    }

    fn show_port_offline(&mut self, probe: &PortProbe) {
        let has_host = self
            .browser
            .panes
            .get(&probe.tab_id)
            .is_some_and(|rt| rt.host_tab_id.is_some());
        let stale = if has_host {
            self.browser
                .session
                .tabs
                .get(&probe.tab_id)
                .and_then(|tab| tab.previous_url.clone())
        } else {
            None
        };
        if let Some(rt) = self.browser.panes.get_mut(&probe.tab_id) {
            rt.queued_nav = None;
            rt.status_note = None;
            rt.next_probe_at = self.now + REPROBE_SECS;
            rt.stale_host_url = stale;
        }
        step_session(
            &mut self.browser.session,
            SessionEvent::SetLoadError(
                probe.tab_id.clone(),
                Some(BrowserLoadError {
                    code: REFUSED.to_owned(),
                    host: probe.host.clone(),
                    port: Some(probe.port),
                    message: refused_message(probe.port),
                }),
            ),
            now_u64(),
        );
        if probe.notify {
            self.toast_error(&format!("Port {} is still not responding.", probe.port), "");
        }
    }

    fn schedule_reprobe(&mut self, tab_id: &str) {
        if let Some(rt) = self.browser.panes.get_mut(tab_id) {
            rt.next_probe_at = self.now + REPROBE_SECS;
        }
    }

    /// Retry on the offline page. A port probes again and toasts when it is
    /// still closed. A page with no port reloads at once.
    pub fn browser_retry_offline(&mut self, tab_id: &str) {
        if self.browser_read_only(tab_id) {
            return;
        }
        let Some(tab) = self.browser.session.tabs.get(tab_id) else {
            return;
        };
        let url = tab.url.clone();
        let error = tab.load_error.clone();
        if let Some(error) = error.filter(|e| e.port.is_some()) {
            let port = error.port.expect("filtered");
            self.start_port_probe(tab_id, &url, &error.host, port, true, ProbeKind::Recover);
            return;
        }
        step_session(
            &mut self.browser.session,
            SessionEvent::SetLoadError(tab_id.to_owned(), None),
            now_u64(),
        );
        if !url.is_empty() {
            self.browser_navigate_with(tab_id, json!({ "url": url }), &url);
        }
    }

    /// Opens a terminal in the tab's project folder (`openTerminalAtCwd`).
    pub fn browser_open_terminal(&mut self, tab_id: &str) {
        let Some(project_id) = self
            .browser
            .panes
            .get(tab_id)
            .map(|rt| rt.project_id.clone())
        else {
            return;
        };
        let Some(path) = self
            .session.projects
            .store
            .projects
            .iter()
            .find(|p| p.id == project_id)
            .and_then(|p| p.path.clone())
            .filter(|p| !p.is_empty())
        else {
            return;
        };
        log::info!("[browser] opening a terminal because the local server is not running");
        match self.open_terminal_at(&project_id, path) {
            crate::worktree_switcher::TerminalOpen::Opened
            | crate::worktree_switcher::TerminalOpen::Deferred => {}
            crate::worktree_switcher::TerminalOpen::NoPane => {
                self.toast_error(
                    "No active pane",
                    "Cannot open terminal without an active workspace pane.",
                );
            }
        }
    }

    /// Probes visible offline tabs whose wait has elapsed.
    pub(super) fn pump_offline_ports(&mut self, tx: &mut Tx) {
        let now = self.now;
        let visible: Vec<String> = self.browser.reported_visible.iter().cloned().collect();
        let mut due = Vec::new();
        let mut wake: Option<f64> = None;
        for id in &visible {
            if self
                .browser
                .panes
                .get(id)
                .is_some_and(|rt| rt.embedded || rt.probe_inflight)
            {
                continue;
            }
            let Some(tab) = self.browser.session.tabs.get(id) else {
                continue;
            };
            let Some(error) = tab.load_error.as_ref() else {
                continue;
            };
            let Some(port) = error.port else {
                continue;
            };
            if !host_is_local(&error.host) {
                continue;
            }
            let next = self
                .browser
                .panes
                .get(id)
                .map(|rt| rt.next_probe_at)
                .unwrap_or(0.0);
            if next <= now {
                due.push((id.clone(), tab.url.clone(), error.host.clone(), port));
            } else {
                wake = Some(wake.map_or(next, |at| at.min(next)));
            }
        }
        for (id, url, host, port) in due {
            self.start_port_probe(&id, &url, &host, port, false, ProbeKind::Recover);
        }
        if let Some(at) = wake {
            tx.wake_at(at);
        }
    }

    /// The active pane's browser tab, when that tab is the one on screen.
    pub(crate) fn active_browser_tab(&self) -> Option<String> {
        if self.session.workspace.record().is_none() {
            return None;
        }
        let tree = self.session.workspace.tree();
        let leaf = model::workspace::find_leaf(self.session.workspace.root(), &tree.active_pane_id)?;
        let tab = leaf
            .tabs
            .iter()
            .find(|t| Some(t.id()) == leaf.active_tab_id.as_deref())?;
        match tab {
            Tab::Browser { browser_tab_id, .. } => Some(browser_tab_id.clone()),
            _ => None,
        }
    }

    /// Cmd/Ctrl+L focuses the address bar and selects its text.
    /// Returns false when the active tab is not an editable browser tab.
    pub(crate) fn browser_focus_address(&mut self, tx: &mut Tx) -> bool {
        let Some(tab_id) = self.active_browser_tab() else {
            return false;
        };
        if self
            .browser
            .panes
            .get(&tab_id)
            .is_some_and(|rt| rt.embedded)
        {
            return false;
        }
        if self.browser_read_only(&tab_id) {
            return false;
        }
        if let Some(rt) = self.browser.panes.get_mut(&tab_id) {
            let end = rt.url_edit.text.len();
            rt.url_edit.set_selection(0, end);
        }
        tx.focus(format!("browser-url-input-{tab_id}"), true);
        true
    }

    /// `is_command('l')` with no Shift or Alt: the address-bar chord.
    pub(crate) fn browser_address_key(&mut self, key: &rune::KeyEvent, tx: &mut Tx) -> bool {
        if key.is_command('l') && !key.mods.shift && !key.mods.alt {
            return self.browser_focus_address(tx);
        }
        false
    }

    /// The "Cannot connect" page. `embedded` previews keep their own note.
    pub(super) fn browser_offline_page(&self, t: &'static Tokens, tab_id: &str, phone: bool) -> El {
        let c = &t.colors;
        let error = self
            .browser
            .session
            .tabs
            .get(tab_id)
            .and_then(|tab| tab.load_error.clone());
        let Some(error) = error else {
            return col().key(format!("browser-offline-{tab_id}"));
        };
        let local = host_is_local(&error.host);
        let message = if error.message.is_empty() {
            match error.port {
                Some(port) => refused_message(port),
                None => "Check that the server is running and reachable.".to_owned(),
            }
        } else {
            error.message.clone()
        };
        let code = match error.port {
            Some(port) => format!("{} · 127.0.0.1:{port}", error.code),
            None => error.code.clone(),
        };
        let size = if phone {
            ButtonSize::Touch
        } else {
            ButtonSize::Sm
        };
        let title = if phone { 18.0 } else { 16.0 };
        let mut actions = row().gap(8.0).items_center();
        let has_folder = self.browser.panes.get(tab_id).is_some_and(|rt| {
            self.session.projects.store.projects.iter().any(|p| {
                p.id == rt.project_id && p.path.as_ref().is_some_and(|path| !path.is_empty())
            })
        });
        if local && has_folder {
            let id = tab_id.to_owned();
            actions = actions.child(
                Button::new("Open terminal")
                    .variant(ButtonVariant::Outline)
                    .size(size)
                    .icon(&i::TERMINAL)
                    .build(t)
                    .key(format!("browser-offline-terminal-{tab_id}"))
                    .on_press(move |s: &mut State| s.browser_open_terminal(&id)),
            );
        }
        let retry = tab_id.to_owned();
        actions = actions.child(
            Button::new("Retry")
                .variant(ButtonVariant::Default)
                .size(size)
                .icon(&i::ROTATE_CW)
                .build(t)
                .key(format!("browser-offline-retry-{tab_id}"))
                .on_press(move |s: &mut State| s.browser_retry_offline(&retry)),
        );
        let mut body = col()
            .w(380.0)
            .gap(16.0)
            .child(
                col()
                    .gap(10.0)
                    .child(icon(&i::PLUG, 20.0).color(c.muted_foreground))
                    .child(
                        col()
                            .gap(4.0)
                            .child(
                                text(format!("Cannot connect to {}", error.host))
                                    .font(sans(title, 500.0, 24.0))
                                    .color(c.foreground),
                            )
                            .child(
                                text(message)
                                    .font(sans(14.0, 400.0, 20.0))
                                    .color(c.muted_foreground),
                            ),
                    )
                    .child(
                        text(code)
                            .font(mono(12.0, 400.0, 16.0))
                            .color(c.muted_foreground),
                    ),
            )
            .child(actions);
        if local && let Some(port) = error.port {
            body = body.child(
                row()
                    .key(format!("browser-offline-waiting-{tab_id}"))
                    .gap(8.0)
                    .items_center()
                    .child(el().size(6.0, 6.0).radius(3.0).fill(c.muted_foreground))
                    .child(
                        text(format!(
                            "Waiting for port {port}. Reloads automatically when ready."
                        ))
                        .font(sans(12.0, 500.0, 16.0))
                        .color(c.muted_foreground),
                    ),
            );
        }
        col()
            .key(format!("browser-offline-{tab_id}"))
            .role("status")
            .label(format!("Cannot connect to {}", error.host))
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .center()
            .fill(c.card)
            .px(44.0)
            .py(44.0)
            .child(body)
    }
}
