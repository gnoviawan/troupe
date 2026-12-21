//! Connects the Rune browser pane (`ui::browser` + `model::browser`) to the server's
//! browser host (`browser_tab_*` `/ws` requests and the `browser_screencast` watch).

mod annotate_drag;
mod capture;
mod capture_chrome;
mod chrome;
mod console_gate;
mod controls;
mod debug_console;
mod offline;
mod replies;
mod restore;
mod start_page;
mod state;
mod tab_mark;
mod view;

use client::ws::Command;
use model::browser::{
    BrowserTabView, ControlEvent, SessionEvent, ViewportPreset, normalize_browser_input_url,
    resolve_viewport_dimensions, step_control, step_session,
};
use model::workspace::Event as WorkspaceEvent;
use rune::TextEdit;
use serde_json::{Value, json};
use troupe_protocol::ws::WsWatchName;
use ui::browser::{decode_base64_jpeg_capped, frame_cap};

use crate::State;
use crate::editor_host::epoch_ms;
use crate::sync::Pending;

use console_gate::ReloadGate;
#[cfg(test)]
pub(crate) use state::BrowserConsoleEntry;
pub(crate) use state::{BrowserUi, BrowserWsPending};
use state::{PaneRuntime, is_move, moves_page_focus};

pub(super) fn now_u64() -> u64 {
    epoch_ms().max(0.0) as u64
}

impl State {
    /// Opens a new browser tab in `pane` (or the active pane), optionally navigating to `url`.
    pub fn open_browser_tab(&mut self, pane: Option<String>, url: Option<String>) {
        self.leave_ssh_workspace_if_open();
        let Some(project_id) = self.active_project().map(|p| p.id.clone()) else {
            self.toast_error("Browser unavailable", "Select a project first.");
            return;
        };
        self.leave_quick_view("new-browser-tab");
        let tab_id = format!("browser-{}", self.session.workspace.ids().next_id());
        let initial_url = url
            .as_deref()
            .and_then(normalize_browser_input_url)
            .unwrap_or_default();
        step_session(
            &mut self.browser.session,
            SessionEvent::CreateTab(tab_id.clone(), initial_url.clone()),
            now_u64(),
        );
        self.browser
            .panes
            .insert(tab_id.clone(), PaneRuntime::new(project_id, &initial_url));
        self.browser.focused = Some(tab_id.clone());
        self.session.workspace
            .step(WorkspaceEvent::AddBrowserTab(tab_id.clone(), pane));
        log::info!("[browser] opened pane tab");
        if !initial_url.is_empty() {
            self.browser_open_user_url(&tab_id, &initial_url);
        } else {
            self.browser_refresh_local_servers();
        }
    }

    /// A link the user confirmed, opened where "Open links in" says.
    pub(crate) fn open_user_link(&mut self, url: &str, tx: &mut rune::Tx) {
        self.open_confirmed_link(url, tx);
    }

    /// A browser pane `tab_id` that another view draws (see [`PaneRuntime::embedded`]),
    /// for the active project; false without one.
    pub(crate) fn open_embedded_browser(&mut self, tab_id: &str) -> bool {
        let Some(project_id) = self.active_project().map(|p| p.id.clone()) else {
            return false;
        };
        step_session(
            &mut self.browser.session,
            SessionEvent::CreateTab(tab_id.to_owned(), String::new()),
            now_u64(),
        );
        let mut rt = PaneRuntime::new(project_id, "");
        rt.embedded = true;
        self.browser.panes.insert(tab_id.to_owned(), rt);
        true
    }

    /// Drops the pane `id`: stops its screencast and closes its host tab.
    pub(crate) fn close_browser_runtime(&mut self, id: &str) {
        self.sync_browser_watch(id, false);
        if let Some(rt) = self.browser.panes.remove(id) {
            match rt.host_tab_id {
                Some(host_tab_id) => self.close_host_tab(host_tab_id, rt.project_id, rt.session_id),
                // The open reply closes the tab it names (`BrowserWsPending::Open`).
                None if rt.opening => {
                    self.browser
                        .closed_opening
                        .insert(id.to_owned(), (rt.project_id, rt.session_id));
                }
                None => {}
            }
        }
        step_session(
            &mut self.browser.session,
            SessionEvent::RemoveTab(id.to_owned()),
            now_u64(),
        );
        self.browser.reported_visible.remove(id);
        self.browser.restored.remove(id);
        if self.browser.focused.as_deref() == Some(id) {
            self.browser.focused = None;
        }
    }

    fn close_host_tab(
        &mut self,
        host_tab_id: String,
        project_id: String,
        session_id: Option<String>,
    ) {
        let mut payload = json!({ "tabId": host_tab_id });
        if !project_id.is_empty() {
            payload["projectId"] = json!(project_id);
        }
        if let Some(sid) = session_id {
            payload["sessionId"] = json!(sid);
        }
        self.raw_call(
            "browser_tab_close",
            payload,
            Pending::Browser(BrowserWsPending::Close { host_tab_id }),
        );
    }

    /// Shows an HTML preview session's page in the embedded pane `tab_id`. The server
    /// builds the page's URL on its own loopback listener from the token, the one own-port
    /// URL its browser host loads (`browser_tab_navigate {preview}`).
    pub(crate) fn browser_show_preview(&mut self, tab_id: &str, token: &str, reload: u64) {
        let host_epoch = self
            .browser
            .session
            .tabs
            .get(tab_id)
            .and_then(|tab| tab.epoch);
        if let Some(rt) = self.browser.panes.get_mut(tab_id) {
            rt.console.clear();
            rt.console_generation += 1;
            let known = host_epoch.into_iter().chain(rt.console_epoch).max();
            rt.start_reload(known, reload);
        }
        let nav = json!({ "preview": { "token": token, "reload": reload } });
        self.browser_navigate_with(tab_id, nav, "about:blank");
    }

    /// Polls the console of a pane's host tab (`browser_tab_console`).
    pub(crate) fn request_browser_console(&mut self, tab_id: &str) {
        let Some(rt) = self.browser.panes.get(tab_id) else { return };
        let Some(host_tab_id) = rt.host_tab_id.clone() else { return };
        let cursor = rt.console_cursor;
        let generation = rt.console_generation;
        let payload = self.browser_tab_payload(tab_id, &host_tab_id, json!({ "cursor": cursor, "limit": 200 }));
        self.raw_call(
            "browser_tab_console",
            payload,
            Pending::Browser(BrowserWsPending::Console { tab_id: tab_id.to_owned(), generation }),
        );
    }

    /// Sends `nav` (`browser_tab_navigate`'s `url` or `preview`) to the pane's host tab;
    /// before the tab exists it opens one at `open_url` and keeps `nav` for its reply, so
    /// a navigation asked for while the open is on its way is not dropped.
    fn browser_navigate_with(&mut self, tab_id: &str, nav: Value, open_url: &str) {
        let Some(rt) = self.browser.panes.get_mut(tab_id) else {
            return;
        };
        match rt.host_tab_id.clone() {
            Some(host_tab_id) => {
                let generation = rt.console_generation;
                let payload = self.browser_tab_payload(tab_id, &host_tab_id, nav);
                self.raw_call(
                    "browser_tab_navigate",
                    payload,
                    Pending::Browser(BrowserWsPending::Navigate { tab_id: tab_id.to_owned(), generation }),
                );
            }
            None if rt.opening => rt.queued_nav = Some(nav),
            None => {
                if nav.get("url").is_none() {
                    rt.queued_nav = Some(nav);
                }
                self.request_browser_open(tab_id, open_url);
            }
        }
    }

    /// Ensures a restored workspace `Tab::Browser` has a runtime entry in `self.browser`.
    pub(super) fn ensure_browser_tab(&mut self, tab_id: &str) {
        let project_id = self
            .active_project()
            .map(|p| p.id.clone())
            .unwrap_or_default();
        // A restored tab starts at the page it was saved at, which opens once it is shown.
        let page = self.browser.restored.get(tab_id).cloned().unwrap_or_default();
        if !self.browser.session.tabs.contains_key(tab_id) {
            step_session(
                &mut self.browser.session,
                SessionEvent::CreateTab(tab_id.to_owned(), page.clone()),
                now_u64(),
            );
        }
        self.browser
            .panes
            .entry(tab_id.to_owned())
            .or_insert_with(|| PaneRuntime::new(project_id, &page));
    }

    /// Navigates `tab_id` to `raw_url` (normalizing shorthand inputs like `:3000`).
    pub fn browser_navigate(&mut self, tab_id: &str, raw_url: &str) {
        if self.browser_read_only(tab_id) {
            return;
        }
        let Some(url) = normalize_browser_input_url(raw_url) else {
            return;
        };
        self.ensure_browser_tab(tab_id);
        step_session(
            &mut self.browser.session,
            SessionEvent::UpdateUrl(tab_id.to_owned(), url.clone()),
            now_u64(),
        );
        if let Some(rt) = self.browser.panes.get_mut(tab_id) {
            rt.url_edit = TextEdit::new(&url);
            rt.url_dirty = false;
            rt.status_note = None;
        }
        self.browser_open_user_url(tab_id, &url);
    }

    pub(super) fn request_browser_open(&mut self, tab_id: &str, url: &str) {
        let Some(rt) = self.browser.panes.get_mut(tab_id) else {
            return;
        };
        if rt.opening {
            return;
        }
        rt.opening = true;
        rt.status_note = None;
        let project_id = rt.project_id.clone();
        let session_id = rt.session_id.clone();
        let (w, h) = rt.measured;
        let mut payload = json!({
            "projectId": project_id,
            "url": url,
        });
        if let Some(sid) = session_id {
            payload["sessionId"] = json!(sid);
        }
        if w >= 64.0 && h >= 64.0 {
            payload["width"] = json!(w.round() as u32);
            payload["height"] = json!(h.round() as u32);
        }
        self.raw_call(
            "browser_tab_open",
            payload,
            Pending::Browser(BrowserWsPending::Open {
                tab_id: tab_id.to_owned(),
            }),
        );
    }

    /// Whether `tab_id` is read-only to the user: an agent controls it and the
    /// user has not stopped that agent. Mirrors React's `BrowserControls`
    /// (`agentControlled && !agentStopped`) and the server's drive gate.
    #[must_use]
    pub fn browser_read_only(&self, tab_id: &str) -> bool {
        let agent_controlled = self
            .browser
            .session
            .tabs
            .get(tab_id)
            .and_then(|t| t.agent_controlled)
            .unwrap_or(false);
        if !agent_controlled {
            return false;
        }
        let host_tab = self
            .browser
            .panes
            .get(tab_id)
            .and_then(|rt| rt.host_tab_id.as_deref());
        let session = self
            .browser
            .control
            .agent_tab_session(tab_id)
            .or_else(|| host_tab.and_then(|h| self.browser.control.agent_tab_session(h)))
            .or_else(|| {
                self.browser
                    .panes
                    .get(tab_id)
                    .and_then(|rt| rt.session_id.as_deref())
            });
        !session.is_some_and(|sid| self.browser.control.is_session_stopped(sid))
    }

    /// Sends a history navigation or reload command (`back` | `forward` | `reload` | `hardReload`).
    pub fn browser_history(&mut self, tab_id: &str, action: &str) {
        if self.browser_read_only(tab_id) {
            return;
        }
        if action == "back" && self.browser_back_from_offline(tab_id) {
            return;
        }
        let Some(host_tab_id) = self
            .browser
            .panes
            .get(tab_id)
            .and_then(|rt| rt.host_tab_id.clone())
        else {
            if (action == "reload" || action == "hardReload")
                && let Some(url) = self
                    .browser
                    .session
                    .tabs
                    .get(tab_id)
                    .map(|t| t.url.clone())
                    .filter(|u| !u.is_empty())
            {
                self.browser_open_user_url(tab_id, &url);
            }
            return;
        };
        let payload = self.browser_tab_payload(tab_id, &host_tab_id, json!({ "action": action }));
        self.raw_call(
            "browser_tab_history",
            payload,
            Pending::Browser(BrowserWsPending::History {
                tab_id: tab_id.to_owned(),
            }),
        );
    }

    /// Runs a page clipboard operation (`copy` | `cut` | `paste` | `select_all`).
    pub fn browser_clipboard(&mut self, tab_id: &str, action: &str, text: Option<String>) {
        if matches!(action, "cut" | "paste") && self.browser_read_only(tab_id) {
            return;
        }
        let Some(host_tab_id) = self
            .browser
            .panes
            .get(tab_id)
            .and_then(|rt| rt.host_tab_id.clone())
        else {
            return;
        };
        let mut extra = json!({ "action": action });
        if let Some(t) = text {
            extra["text"] = json!(t);
        }
        let payload = self.browser_tab_payload(tab_id, &host_tab_id, extra);
        self.raw_call(
            "browser_tab_clipboard",
            payload,
            Pending::Browser(BrowserWsPending::Clipboard {
                tab_id: tab_id.to_owned(),
                action: action.to_owned(),
            }),
        );
    }

    /// Sends one `PaneInput` JSON payload to `browser_tab_input`.
    pub fn browser_send_input(&mut self, tab_id: &str, event: Value) {
        if self.browser_read_only(tab_id) {
            return;
        }
        if moves_page_focus(&event)
            && let Some(rt) = self.browser.panes.get_mut(tab_id)
        {
            rt.page_focus_seq += 1;
            rt.page_takes_text = None;
        }
        let Some(host_tab_id) = self
            .browser
            .panes
            .get(tab_id)
            .and_then(|rt| rt.host_tab_id.clone())
        else {
            return;
        };
        self.browser_track_annotate_drag(tab_id, &event);
        let Some(rt) = self.browser.panes.get_mut(tab_id) else {
            return;
        };
        if is_move(&event) {
            if rt.in_flight_move.is_some() {
                rt.queued_move = Some(event);
                return;
            }
            self.browser_send_tab_input(tab_id, &host_tab_id, event, true);
            return;
        }
        // A touch end carries no points and a key no position, so the queued
        // move goes first or the page never sees where the gesture ended.
        if let Some(queued) = rt.queued_move.take() {
            self.browser_send_tab_input(tab_id, &host_tab_id, queued, false);
        }
        self.browser_send_tab_input(tab_id, &host_tab_id, event, false);
    }

    /// Sends one input. A `tracked` move holds the pane's move slot until its reply.
    fn browser_send_tab_input(
        &mut self,
        tab_id: &str,
        host_tab_id: &str,
        event: Value,
        tracked: bool,
    ) {
        let payload = self.browser_tab_payload(tab_id, host_tab_id, json!({ "event": event }));
        let call = self.raw_call_with("browser_tab_input", payload, |call| {
            Pending::Browser(BrowserWsPending::Input {
                tab_id: tab_id.to_owned(),
                tracked_move: tracked.then_some(call),
            })
        });
        if tracked && let Some(rt) = self.browser.panes.get_mut(tab_id) {
            rt.in_flight_move = Some(call);
        }
    }

    /// The reply (or failure) of the pane's tracked move frees the slot for the
    /// move queued behind it. A reply for any other call settles nothing.
    pub(crate) fn browser_move_settled(&mut self, tab_id: &str, call: u64) {
        let Some(rt) = self.browser.panes.get_mut(tab_id) else {
            return;
        };
        if rt.in_flight_move != Some(call) {
            return;
        }
        rt.in_flight_move = None;
        if let (Some(event), Some(host_tab_id)) = (rt.queued_move.take(), rt.host_tab_id.clone()) {
            self.browser_send_tab_input(tab_id, &host_tab_id, event, true);
        }
    }

    /// Builds a pane request payload carrying `tabId`, optional `projectId`, and optional `sessionId`.
    pub(crate) fn browser_tab_payload(
        &self,
        tab_id: &str,
        host_tab_id: &str,
        mut extra: Value,
    ) -> Value {
        if let Some(obj) = extra.as_object_mut() {
            obj.insert("tabId".into(), json!(host_tab_id));
            if let Some(rt) = self.browser.panes.get(tab_id) {
                if !rt.project_id.is_empty() {
                    obj.insert("projectId".into(), json!(rt.project_id));
                }
                if let Some(sid) = &rt.session_id {
                    obj.insert("sessionId".into(), json!(sid));
                }
            }
        }
        extra
    }

    /// Applies the host's view of `tab_id` (a `tab_updated` push, or the
    /// `browser_tab_attach` reply): title, loading, agent control and the
    /// page dialog that blocks the page.
    fn browser_apply_host_view(&mut self, tab_id: &str, tab_val: &Value) {
        let Ok(mut view) = serde_json::from_value::<BrowserTabView>(tab_val.clone()) else {
            return;
        };
        view.tab_id = tab_id.to_owned();
        if self.prepare_offline_host_view(tab_id, &view.url) {
            return;
        }
        let updated_url = view.url.clone();
        let view_epoch = view.epoch;
        let was_loading = self
            .browser
            .session
            .tabs
            .get(tab_id)
            .is_some_and(|t| t.loading);
        let prev_epoch = self.browser.session.tabs.get(tab_id).map(|t| t.epoch);
        // A new epoch is a new document even when the host never reported it
        // loading (a fast same-tab replacement): the old focus report, outbox
        // poll and overlay injection all belonged to the previous document.
        let epoch_changed = prev_epoch.is_some_and(|prev| prev != view.epoch);
        let loading_now = view.loading;
        let new_document = loading_now || epoch_changed;
        let loaded = !loading_now && (was_loading || epoch_changed);
        step_session(
            &mut self.browser.session,
            SessionEvent::ApplyView(view),
            now_u64(),
        );
        self.browser_dialog_changed(tab_id);
        if new_document && let Some(rt) = self.browser.panes.get_mut(tab_id) {
            rt.annotation_injected = false;
            rt.annotate_drag = None;
            rt.annotation_outbox_inflight = false;
            rt.page_takes_text = None;
            rt.guide_revision = None;
        }
        if loaded {
            self.browser_reapply_zoom(tab_id);
            // Loading reset the overlay injection; React re-syncs the overlay
            // when a navigation completes with annotate mode still active.
            let reinject = self
                .browser
                .session
                .tabs
                .get(tab_id)
                .is_some_and(|tab| tab.annotate_mode)
                && self
                    .browser
                    .panes
                    .get(tab_id)
                    .is_some_and(|rt| !rt.annotation_injected);
            if reinject {
                let tool = self
                    .browser
                    .session
                    .tabs
                    .get(tab_id)
                    .map(|tab| tab.annotate_tool)
                    .unwrap_or_default();
                self.browser_enter_annotate(tab_id, tool, false);
            }
        }
        if let Some(rt) = self.browser.panes.get_mut(tab_id) {
            if let Some(epoch) = view_epoch {
                let newest = rt.console_epoch.map_or(epoch, |seen| seen.max(epoch));
                rt.console_epoch = Some(newest);
                rt.console.retain(|entry| entry.epoch.is_some_and(|entry_epoch| entry_epoch >= newest));
                rt.reload_view(&updated_url, epoch);
            }
            if !rt.url_dirty && !updated_url.is_empty() {
                rt.url_edit = TextEdit::new(&updated_url);
            }
        }
    }

    /// Handles a `WatchState` / `WatchDelta` frame on `WsWatchName::BrowserScreencast`.
    pub(crate) fn browser_screencast_frame(&mut self, scope: &str, mut payload: Value) {
        let Some(tab_id) = self.browser.tab_for_host(scope) else {
            return;
        };
        if let Some(event) = payload.get("event").and_then(Value::as_str) {
            match event {
                "tab_updated" => {
                    if let Some(tab_val) = payload.get("tab") {
                        self.browser_apply_host_view(&tab_id, tab_val);
                    }
                }
                "tab_closed" => {
                    log::warn!("[browser] host tab closed or renderer exited");
                    if let Some(rt) = self.browser.panes.get_mut(&tab_id) {
                        rt.host_tab_id = None;
                        rt.watching = false;
                        rt.has_frame = false;
                        rt.last_size = None;
                        rt.annotation_injected = false;
                        rt.annotation_outbox_inflight = false;
                        rt.page_takes_text = None;
                        rt.forget_moves();
                        rt.pending_frame = None;
                        rt.annotate_drag = None;
                    }
                    step_session(
                        &mut self.browser.session,
                        SessionEvent::SetCrashed(tab_id, true),
                        now_u64(),
                    );
                }
                _ => {}
            }
            return;
        }
        let Some(Value::String(encoded)) = payload.get_mut("data").map(Value::take) else {
            return;
        };
        if let Some(rt) = self.browser.panes.get_mut(&tab_id) {
            rt.pending_frame = Some(encoded);
        }
    }

    /// Decodes the newest screencast frame each pane received since the last call.
    pub(crate) fn browser_decode_pending_frames(&mut self) {
        for rt in self.browser.panes.values_mut() {
            let Some(encoded) = rt.pending_frame.take() else {
                continue;
            };
            // Bound the frame by the pane it paints into (the larger of its laid-out
            // size and the viewport last requested), before decoding allocates.
            let (lw, lh) = rt
                .last_size
                .map_or((0.0, 0.0), |(w, h, _)| (w as f32, h as f32));
            let pane = (rt.measured.0.max(lw), rt.measured.1.max(lh));
            let Some(frame) = decode_base64_jpeg_capped(&encoded, frame_cap(pane)) else {
                log::warn!("[browser] refused or failed to decode screencast frame");
                continue;
            };
            rt.pixels.set(frame.width, frame.height, frame.rgba);
            rt.has_frame = true;
            rt.status_note = None;
        }
    }

    /// Handles raw server events relevant to browser tabs. The wire names are
    /// `acp:browser_agent_tab`, `acp:browser_tab_closed` and
    /// `acp:browser_stop_changed`. The model emits the effects the pane runs.
    pub(crate) fn browser_raw_event(&mut self, _sid: Option<String>, seq: u64, kind: &str, mut payload: Value) {
        let event = match kind {
            "acp:browser_agent_tab" | "browser_agent_tab" => {
                if payload.get("action").and_then(Value::as_str) == Some("opened") {
                    payload["action"] = json!("open");
                }
                if payload.get("action").and_then(Value::as_str) == Some("closed") {
                    payload["action"] = json!("close");
                }
                json!({ "_onBrowserAgentTab": [payload, (seq > 0).then_some(seq)] })
            }
            "acp:browser_tab_closed" | "browser_tab_closed" => json!({ "_onBrowserTabClosed": payload }),
            "acp:browser_stop_changed" | "browser_stop_changed" => json!({ "_onBrowserStopChanged": payload }),
            _ => return,
        };
        match serde_json::from_value::<model::acp::Event>(event) {
            Ok(event) => self.acp_step(event),
            Err(error) => log::warn!("[browser] unreadable {kind} event: {error}"),
        }
    }

    pub(crate) fn track_agent_tab(&mut self, tab_id: &str, session_id: &str) {
        if tab_id.is_empty() || session_id.is_empty() {
            return;
        }
        step_control(
            &mut self.browser.control,
            ControlEvent::TrackAgentTab(tab_id.to_owned(), session_id.to_owned()),
        );
    }

    pub(crate) fn untrack_agent_tab(&mut self, tab_id: &str) {
        if tab_id.is_empty() {
            return;
        }
        step_control(&mut self.browser.control, ControlEvent::UntrackAgentTab(tab_id.to_owned()));
    }

    pub(crate) fn set_browser_stopped(&mut self, session_id: &str, stopped: bool) {
        if session_id.is_empty() {
            return;
        }
        step_control(
            &mut self.browser.control,
            ControlEvent::SetStopped(session_id.to_owned(), stopped),
        );
    }

    /// Show the agent's tab: a pane, an attach, and a workspace tab.
    /// `project_id` is the event's project. An empty or missing id uses the project on screen.
    /// A pane that already has a host tab is only shown again. A pane whose attach failed
    /// has no host tab, so the next open attaches it again.
    pub(crate) fn open_agent_browser_tab(&mut self, tab_id: &str, url: Option<&str>, project_id: Option<&str>) {
        if tab_id.is_empty() {
            return;
        }
        let known = self.browser.panes.get(tab_id).map(|pane| pane.host_tab_id.is_some());
        let project_id = project_id
            .filter(|id| !id.is_empty())
            .map(str::to_owned)
            .or_else(|| {
                self.browser
                    .panes
                    .get(tab_id)
                    .map(|pane| pane.project_id.clone())
                    .filter(|id| !id.is_empty())
            })
            .or_else(|| self.active_project().map(|project| project.id.clone()))
            .unwrap_or_default();
        if known == Some(true) {
            self.session.workspace.step(WorkspaceEvent::OpenAgentBrowserTab(
                tab_id.to_owned(),
                (!project_id.is_empty()).then_some(project_id),
            ));
            return;
        }
        let session_id = self.browser.control.agent_tab_session(tab_id).map(str::to_owned);
        let url = url.unwrap_or("").to_owned();
        if known.is_none() {
            step_session(
                &mut self.browser.session,
                SessionEvent::CreateTab(tab_id.to_owned(), url.clone()),
                now_u64(),
            );
            step_session(
                &mut self.browser.session,
                SessionEvent::SetAgentControlled(tab_id.to_owned(), true),
                now_u64(),
            );
            let mut rt = PaneRuntime::new(project_id.clone(), &url);
            rt.session_id = session_id;
            rt.host_tab_id = Some(tab_id.to_owned());
            self.browser.panes.insert(tab_id.to_owned(), rt);
        } else if let Some(rt) = self.browser.panes.get_mut(tab_id) {
            rt.host_tab_id = Some(tab_id.to_owned());
            rt.project_id = project_id.clone();
            rt.watching = false;
            rt.has_frame = false;
            rt.pending_frame = None;
        }
        if known.is_some() {
            step_session(
                &mut self.browser.session,
                SessionEvent::SetCrashed(tab_id.to_owned(), false),
                now_u64(),
            );
        }
        let attach = self.browser_tab_payload(tab_id, tab_id, json!({}));
        self.raw_call(
            "browser_tab_attach",
            attach,
            Pending::Browser(BrowserWsPending::Attach {
                tab_id: tab_id.to_owned(),
                host_tab_id: tab_id.to_owned(),
            }),
        );
        self.session.workspace.step(WorkspaceEvent::OpenAgentBrowserTab(
            tab_id.to_owned(),
            (!project_id.is_empty()).then_some(project_id),
        ));
    }

    pub(crate) fn close_agent_browser_tab(&mut self, tab_id: &str) {
        if tab_id.is_empty() {
            return;
        }
        self.sync_browser_watch(tab_id, false);
        self.browser.panes.remove(tab_id);
        step_session(
            &mut self.browser.session,
            SessionEvent::RemoveTab(tab_id.to_owned()),
            now_u64(),
        );
        self.session.workspace.step(WorkspaceEvent::RemoveTab(format!("browser-{tab_id}")));
    }

    /// Re-attaches every open browser pane after `/ws` reconnects.
    pub(crate) fn browser_reconnected(&mut self) {
        let tabs: Vec<(String, String)> = self
            .browser
            .panes
            .iter()
            .filter_map(|(id, rt)| rt.host_tab_id.clone().map(|h| (id.clone(), h)))
            .collect();
        // Replies of the moves sent on the old link may never come.
        for rt in self.browser.panes.values_mut() {
            rt.forget_moves();
        }
        for (tab_id, host_tab_id) in tabs {
            let payload = self.browser_tab_payload(&tab_id, &host_tab_id, json!({}));
            self.raw_call(
                "browser_tab_attach",
                payload,
                Pending::Browser(BrowserWsPending::Attach {
                    tab_id,
                    host_tab_id,
                }),
            );
        }
    }

    pub(super) fn sync_browser_watch(&mut self, tab_id: &str, want: bool) {
        let Some(rt) = self.browser.panes.get_mut(tab_id) else {
            return;
        };
        let Some(host_tab_id) = rt.host_tab_id.clone() else {
            return;
        };
        if rt.watching == want {
            return;
        }
        rt.watching = want;
        let cmd = if want {
            Command::Watch {
                watch: WsWatchName::BrowserScreencast,
                scope: host_tab_id,
            }
        } else {
            Command::Unwatch {
                watch: WsWatchName::BrowserScreencast,
                scope: host_tab_id,
            }
        };
        self.send(cmd);
    }

    pub(super) fn maybe_resize_browser(&mut self, tab_id: &str) {
        let phone = *self.browser.phone_now.borrow();
        let Some(rt) = self.browser.panes.get(tab_id) else {
            return;
        };
        let Some(host_tab_id) = rt.host_tab_id.clone() else {
            return;
        };
        let tab = self.browser.session.tabs.get(tab_id);
        let preset = tab.map_or(ViewportPreset::Desktop, |t| t.viewport_preset);
        let (target_w, target_h, mobile) = if let Some(tab) = tab
            && preset != ViewportPreset::Desktop
        {
            let dims = resolve_viewport_dimensions(
                tab.viewport_preset,
                tab.viewport_orientation,
                tab.custom_viewport_width,
            );
            (
                dims.target_width.unwrap_or(390),
                dims.target_height.unwrap_or(844),
                preset == ViewportPreset::Mobile || phone,
            )
        } else {
            let w = rt.measured.0.round() as u32;
            let h = rt.measured.1.round() as u32;
            if w < 64 || h < 64 {
                return;
            }
            (w.min(4096), h.min(4096), phone)
        };
        if rt.last_size == Some((target_w, target_h, mobile)) {
            return;
        }
        if let Some(rt_mut) = self.browser.panes.get_mut(tab_id) {
            rt_mut.last_size = Some((target_w, target_h, mobile));
        }
        let payload = self.browser_tab_payload(
            tab_id,
            &host_tab_id,
            json!({ "width": target_w, "height": target_h, "mobile": mobile }),
        );
        self.raw_call(
            "browser_tab_resize",
            payload,
            Pending::Browser(BrowserWsPending::Resize {
                tab_id: tab_id.to_owned(),
            }),
        );
    }
}

#[cfg(test)]
mod annotate_drag_tests;
#[cfg(test)]
mod annotate_keys_tests;
#[cfg(test)]
mod controls_tests;
#[cfg(test)]
mod input_tests;
#[cfg(test)]
mod offline_tests;
#[cfg(test)]
mod tab_mark_tests;
#[cfg(test)]
mod tests;
