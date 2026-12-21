//! `/ws` reply handling for server-hosted browser panes.

use crate::sync::Pending;
use client::ws::Output;
use model::browser::{BrowserLoadError, BrowserTabView, SessionEvent, step_session};
use serde_json::Value;
use troupe_protocol::ws::WsError;

use super::{BrowserWsPending, ReloadGate, now_u64};
use crate::State;

impl State {
    /// Whether `output` answers a browser request with nothing the view shows:
    /// an input ack, or an annotation outbox poll that found no items. These
    /// come several times a second while the pointer moves or a tab annotates,
    /// so they must not rebuild the view.
    pub(crate) fn browser_reply_is_quiet(&self, output: &Output) -> bool {
        let Output::Reply { call, result } = output else {
            return false;
        };
        match self.session.sync.pending.get(call) {
            Some(Pending::Browser(BrowserWsPending::Input { .. })) => true,
            Some(Pending::Browser(BrowserWsPending::AnnotationOutbox { .. })) => {
                let items = result
                    .as_ref()
                    .ok()
                    .and_then(Option::as_ref)
                    .and_then(|reply| reply.get("items"))
                    .and_then(Value::as_array);
                items.is_none_or(Vec::is_empty)
            }
            _ => false,
        }
    }

    /// Handles `/ws` replies for browser pane requests.
    pub(crate) fn browser_ws_reply(
        &mut self,
        pending: BrowserWsPending,
        result: Result<Option<Value>, WsError>,
    ) {
        if self.browser_capture_ws_reply(pending.clone(), result.clone()) {
            return;
        }
        match pending {
            BrowserWsPending::Open { tab_id } => {
                let closed = self.browser.closed_opening.remove(&tab_id);
                if let Some(rt) = self.browser.panes.get_mut(&tab_id) {
                    rt.opening = false;
                }
                match result {
                    Ok(Some(v)) => {
                        let Some(host_tab_id) =
                            v.get("tabId").and_then(Value::as_str).map(str::to_owned)
                        else {
                            log::warn!("[browser] browser_tab_open reply missing tabId");
                            return;
                        };
                        let Some(rt) = self.browser.panes.get_mut(&tab_id) else {
                            // The pane closed while the tab opened: nobody claims it, so close it.
                            if let Some((project_id, session_id)) = closed {
                                log::info!("[browser] closing a host tab opened for a closed pane");
                                self.close_host_tab(host_tab_id, project_id, session_id);
                            }
                            return;
                        };
                        rt.host_tab_id = Some(host_tab_id.clone());
                        rt.last_size = None;
                        rt.status_note = None;
                        rt.console.clear();
                        rt.console_cursor = 0;
                        rt.console_generation += 1;
                        rt.console_epoch = None;
                        rt.console_reload = ReloadGate::Open;
                        rt.console_held.clear();
                        rt.console_last_reload = None;
                        let generation = rt.console_generation;
                        if let Some(nav) = rt.queued_nav.take() {
                            let payload = self.browser_tab_payload(&tab_id, &host_tab_id, nav);
                            self.raw_call(
                                "browser_tab_navigate",
                                payload,
                                Pending::Browser(BrowserWsPending::Navigate {
                                    tab_id: tab_id.clone(),
                                    generation,
                                }),
                            );
                        }
                        if let Some(tab_val) = v.get("tab")
                            && let Ok(mut view) =
                                serde_json::from_value::<BrowserTabView>(tab_val.clone())
                        {
                            view.tab_id = tab_id.clone();
                            // A newer loopback navigation that is already showing the
                            // offline page must keep its url. Applying the open's page
                            // would replace it with the url the open started on.
                            if !self.offline_keeps_url(&tab_id, &view.url) {
                                step_session(
                                    &mut self.browser.session,
                                    SessionEvent::ApplyView(view),
                                    now_u64(),
                                );
                            }
                        }
                        log::info!("[browser] opened host tab");
                        self.sync_browser_watch(&tab_id, true);
                        self.maybe_resize_browser(&tab_id);
                    }
                    Ok(None) => {}
                    Err(e) => {
                        log::warn!("[browser] browser_tab_open failed: {}", e.code);
                        if let Some(rt) = self.browser.panes.get_mut(&tab_id) {
                            rt.status_note = Some(e.message.clone());
                            rt.queued_nav = None;
                        }
                        let host = self
                            .browser
                            .session
                            .tabs
                            .get(&tab_id)
                            .map(|t| model::browser::display_host(&t.url))
                            .unwrap_or_default();
                        step_session(
                            &mut self.browser.session,
                            SessionEvent::SetLoadError(
                                tab_id,
                                Some(BrowserLoadError {
                                    code: e.code,
                                    host,
                                    port: None,
                                    message: e.message,
                                }),
                            ),
                            now_u64(),
                        );
                    }
                }
            }
            BrowserWsPending::Attach {
                tab_id,
                host_tab_id,
            } => match result {
                Ok(reply) => {
                    log::info!("[browser] re-attached host tab");
                    if let Some(rt) = self.browser.panes.get_mut(&tab_id) {
                        rt.host_tab_id = Some(host_tab_id);
                        rt.watching = false;
                    }
                    // The tab as the host holds it now: a dialog the page
                    // opened while the pane was away shows at once.
                    if let Some(tab_val) = reply.as_ref().and_then(|r| r.get("tab")) {
                        self.browser_apply_host_view(&tab_id, tab_val);
                    }
                    if self.browser.reported_visible.contains(&tab_id) {
                        self.sync_browser_watch(&tab_id, true);
                    }
                }
                Err(e) => {
                    log::warn!("[browser] browser_tab_attach failed: {}", e.code);
                    if let Some(rt) = self.browser.panes.get_mut(&tab_id) {
                        rt.host_tab_id = None;
                        rt.watching = false;
                        rt.has_frame = false;
                        rt.pending_frame = None;
                        rt.forget_moves();
                        rt.annotate_drag = None;
                    }
                    step_session(
                        &mut self.browser.session,
                        SessionEvent::SetCrashed(tab_id, true),
                        now_u64(),
                    );
                }
            },
            BrowserWsPending::Navigate { tab_id, generation } => {
                // A reply from an older generation was overtaken by a later reload: its
                // failure must not mark the page the newer navigate loaded.
                let current = self.browser.panes.get_mut(&tab_id).is_none_or(|rt| {
                    rt.reload_committed(generation, result.is_ok());
                    rt.console_generation == generation
                });
                if let Err(e) = result {
                    log::warn!("[browser] browser_tab_navigate failed: {}", e.code);
                    if !current {
                        log::info!("[browser] ignoring a superseded navigate failure");
                        return;
                    }
                    let host = self
                        .browser
                        .session
                        .tabs
                        .get(&tab_id)
                        .map(|t| model::browser::display_host(&t.url))
                        .unwrap_or_default();
                    step_session(
                        &mut self.browser.session,
                        SessionEvent::SetLoadError(
                            tab_id,
                            Some(BrowserLoadError {
                                code: e.code,
                                host,
                                port: None,
                                message: e.message,
                            }),
                        ),
                        now_u64(),
                    );
                }
            }
            BrowserWsPending::History { tab_id } => match result {
                Ok(Some(v)) => {
                    let back = v.get("canGoBack").and_then(Value::as_bool).unwrap_or(false);
                    let fwd = v
                        .get("canGoForward")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    step_session(
                        &mut self.browser.session,
                        SessionEvent::SetNavCapabilities(tab_id, back, fwd),
                        now_u64(),
                    );
                }
                Ok(None) => {}
                Err(e) => log::warn!("[browser] browser_tab_history failed: {}", e.code),
            },
            BrowserWsPending::Clipboard { action, .. } => match result {
                Ok(Some(v)) => {
                    if let Some(text) = v
                        .get("text")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                    {
                        self.browser.pending_copy.push(text.to_owned());
                    }
                }
                Ok(None) => {}
                Err(e) => log::warn!(
                    "[browser] browser_tab_clipboard({action}) failed: {}",
                    e.code
                ),
            },
            BrowserWsPending::Console { tab_id, generation } => {
                if let Ok(Some(v)) = result
                    && let Some(rt) = self.browser.panes.get_mut(&tab_id)
                    && rt.console_generation == generation
                {
                    rt.apply_console_reply(&v);
                }
            }
            BrowserWsPending::Zoom { tab_id } => self.browser_zoom_reply(&tab_id, result),
            BrowserWsPending::Find { tab_id, query } => {
                self.browser_find_reply(&tab_id, &query, result)
            }
            BrowserWsPending::Dialog { tab_id } => self.browser_dialog_reply(&tab_id, result),
            BrowserWsPending::FileChooser { tab_id } => {
                self.browser_file_chooser_reply(&tab_id, result)
            }
            BrowserWsPending::DebugEval { tab_id, expression } => {
                self.browser_debug_eval_reply(&tab_id, &expression, result);
            }
            BrowserWsPending::LocalServers => self.browser_local_servers_reply(result),
            BrowserWsPending::CheckPort(probe) => self.browser_port_probe_reply(probe, result),
            // Capture, injection and outbox replies return early through
            // `browser_capture_ws_reply`; these arms only document that routing.
            BrowserWsPending::AnnotationInject { .. }
            | BrowserWsPending::AnnotationCmd { .. }
            | BrowserWsPending::AnnotationOutbox { .. }
            | BrowserWsPending::Screenshot { .. } => {}
            BrowserWsPending::Input {
                tab_id,
                tracked_move,
            } => {
                if let Err(e) = result {
                    log::warn!("[browser] browser_tab_input failed: {}", e.code);
                }
                if let Some(call) = tracked_move {
                    self.browser_move_settled(&tab_id, call);
                }
            }
            BrowserWsPending::Close { .. } | BrowserWsPending::Resize { .. } => {
                if let Err(e) = result {
                    log::warn!("[browser] pane request failed: {}", e.code);
                }
            }
        }
    }
}
