//! Pane controls beyond the screencast: page zoom (`BrowserZoomStepper`,
//! `BrowserZoomControl`), the in-page find bar, the page's script dialogs,
//! the file chooser, and the in-pane consent strip (`BrowserConsentStrip`).
//!
//! A read-only tab (an agent drives it and the user has not pressed Stop)
//! sends none of these: the agent answers its own dialogs and picks its own
//! files (`handle_dialog`, `upload`), and the host refuses the user's
//! requests there too. Consent is the user's answer, so the strip shows on
//! every tab.

use model::browser::{
    BrowserDialogKind, MAX_CHOSEN_FILES, SessionEvent, push_debug_row, resolve_chosen_files,
    step_session,
};
use model::workspace::Tab;
use rune::TextEdit;
use serde_json::{Value, json};
use troupe_protocol::ws::WsError;
use ui::overlay::ToastKind;

use super::{BrowserWsPending, now_u64};
use crate::State;
use crate::sync::Pending;

/// Overlay key prefix of a tab's More menu (`BrowserMoreMenu`).
pub const MORE_MENU_PREFIX: &str = "browser-more-";
/// Overlay key prefix of a tab's zoom pill popover (`BrowserZoomControl`).
pub const ZOOM_POPOVER_PREFIX: &str = "browser-zoom-";
/// `CONSENT_ARM_DELAY_MS`: the host's 750 ms answer floor plus 50, in seconds.
pub const CONSENT_ARM_DELAY: f64 = 0.8;
/// `ZOOM_PRESETS` of the zoom pill.
pub const ZOOM_PRESETS: [f64; 4] = [0.75, 1.0, 1.25, 1.5];

/// The open find bar of one tab.
#[derive(Clone, Debug)]
pub struct FindBar {
    pub edit: TextEdit,
    /// The query last sent, so typing searches as it changes.
    pub sent: String,
    pub current: u32,
    pub total: u32,
    pub searched: bool,
}

impl Default for FindBar {
    fn default() -> Self {
        Self {
            edit: TextEdit::new(""),
            sent: String::new(),
            current: 0,
            total: 0,
            searched: false,
        }
    }
}

/// The file chooser opened on the file input at `(x, y)` (viewport points).
#[derive(Clone, Debug)]
pub struct FilePick {
    pub x: f32,
    pub y: f32,
    pub edit: TextEdit,
}

impl State {
    fn browser_host_tab(&self, tab_id: &str) -> Option<String> {
        self.browser
            .panes
            .get(tab_id)
            .and_then(|rt| rt.host_tab_id.clone())
    }

    /// Refreshes the loopback servers shown on empty-tab start pages.
    pub fn browser_refresh_local_servers(&mut self) {
        self.raw_call(
            "browser_list_local_servers",
            json!({}),
            Pending::Browser(BrowserWsPending::LocalServers),
        );
    }

    pub(super) fn browser_local_servers_reply(&mut self, result: Result<Option<Value>, WsError>) {
        match result {
            Ok(Some(v)) => {
                self.browser.local_servers =
                    serde_json::from_value(v.get("servers").cloned().unwrap_or_else(|| json!([])))
                        .unwrap_or_default();
            }
            Ok(None) => {}
            Err(e) => log::warn!("[browser] browser_list_local_servers failed: {}", e.code),
        }
    }

    // ---- Navigation state and responsive viewport ----------------------

    /// Stops the loading page (`browserTabStop` in the React client).
    pub fn browser_stop_loading(&mut self, tab_id: &str) {
        if self.browser_read_only(tab_id) {
            return;
        }
        step_session(
            &mut self.browser.session,
            SessionEvent::BumpStopGeneration(tab_id.to_owned()),
            now_u64(),
        );
        self.browser_history(tab_id, "stop");
    }

    /// Copies the tab's current page address from the toolbar.
    pub fn browser_copy_address(&mut self, tab_id: &str) {
        let Some(url) = self
            .browser
            .session
            .tabs
            .get(tab_id)
            .map(|t| t.url.clone())
            .filter(|u| !u.trim().is_empty())
        else {
            return;
        };
        self.browser.pending_copy.push(url);
        self.toasts
            .push(self.now, ToastKind::Info, "Page address copied", None);
    }

    /// Cycles Desktop → Tablet → Mobile → Desktop from the toolbar device control.
    pub fn browser_cycle_viewport_preset(&mut self, tab_id: &str) {
        if self.browser_read_only(tab_id) {
            return;
        }
        step_session(
            &mut self.browser.session,
            SessionEvent::CycleViewportPreset(tab_id.to_owned()),
            now_u64(),
        );
        self.maybe_resize_browser(tab_id);
    }

    /// Chooses one responsive viewport preset in the viewport bar.
    pub fn browser_set_viewport_preset(
        &mut self,
        tab_id: &str,
        preset: model::browser::ViewportPreset,
    ) {
        if self.browser_read_only(tab_id) {
            return;
        }
        step_session(
            &mut self.browser.session,
            SessionEvent::SetViewportPreset(tab_id.to_owned(), preset),
            now_u64(),
        );
        self.maybe_resize_browser(tab_id);
    }

    /// Toggles portrait/landscape in the responsive viewport bar.
    pub fn browser_toggle_viewport_orientation(&mut self, tab_id: &str) {
        if self.browser_read_only(tab_id) {
            return;
        }
        step_session(
            &mut self.browser.session,
            SessionEvent::ToggleViewportOrientation(tab_id.to_owned()),
            now_u64(),
        );
        self.maybe_resize_browser(tab_id);
    }

    // ---- Debug console ---------------------------------------------------

    /// Opens or closes the page debug console drawer.
    pub fn browser_toggle_debug_console(&mut self, tab_id: &str) {
        if self.browser_read_only(tab_id) {
            return;
        }
        if let Some(rt) = self.browser.panes.get_mut(tab_id) {
            rt.debug_open = !rt.debug_open;
        }
    }

    /// Evaluates the debug console input in the page and appends its result.
    pub fn browser_eval_debug(&mut self, tab_id: &str) {
        if self.browser_read_only(tab_id) {
            return;
        }
        let Some((host_tab_id, expression)) = self.browser.panes.get(tab_id).and_then(|rt| {
            rt.host_tab_id
                .clone()
                .map(|host| (host, rt.debug_edit.text.trim().to_owned()))
        }) else {
            return;
        };
        if expression.is_empty() {
            return;
        }
        if let Some(rt) = self.browser.panes.get_mut(tab_id) {
            push_debug_row(&mut rt.debug_entries, (true, true, expression.clone()));
            rt.debug_edit = TextEdit::new("");
        }
        let payload =
            self.browser_tab_payload(tab_id, &host_tab_id, json!({ "expression": expression }));
        self.raw_call(
            "browser_tab_debug_eval",
            payload,
            Pending::Browser(BrowserWsPending::DebugEval {
                tab_id: tab_id.to_owned(),
                expression,
            }),
        );
    }

    pub(super) fn browser_debug_eval_reply(
        &mut self,
        tab_id: &str,
        _expression: &str,
        result: Result<Option<Value>, WsError>,
    ) {
        let row = match result {
            Ok(Some(v)) if v.get("ok").and_then(Value::as_bool).unwrap_or(false) => (
                false,
                true,
                v.get("result")
                    .and_then(Value::as_str)
                    .unwrap_or("undefined")
                    .to_owned(),
            ),
            Ok(Some(v)) => (
                false,
                false,
                v.get("error")
                    .and_then(Value::as_str)
                    .unwrap_or("evaluation failed")
                    .to_owned(),
            ),
            Ok(None) => (false, false, "evaluation returned no result".to_owned()),
            Err(e) => (false, false, e.message),
        };
        if let Some(rt) = self.browser.panes.get_mut(tab_id) {
            push_debug_row(&mut rt.debug_entries, row);
        }
    }

    // ---- Zoom ----------------------------------------------------------

    /// `setZoomFactor`, then applies it to the page.
    pub fn browser_set_zoom(&mut self, tab_id: &str, factor: f64) {
        if self.browser_read_only(tab_id) {
            return;
        }
        step_session(
            &mut self.browser.session,
            SessionEvent::SetZoomFactor(tab_id.to_owned(), factor),
            now_u64(),
        );
        self.browser_send_zoom(tab_id);
    }

    /// `stepZoom(tab, 'in' | 'out')`, then applies it to the page.
    pub fn browser_step_zoom(&mut self, tab_id: &str, zoom_in: bool) {
        if self.browser_read_only(tab_id) {
            return;
        }
        let direction = if zoom_in { "in" } else { "out" };
        step_session(
            &mut self.browser.session,
            SessionEvent::StepZoom(tab_id.to_owned(), direction.to_owned()),
            now_u64(),
        );
        self.browser_send_zoom(tab_id);
    }

    /// `resetZoom`, then applies 100 % to the page.
    pub fn browser_reset_zoom(&mut self, tab_id: &str) {
        if self.browser_read_only(tab_id) {
            return;
        }
        step_session(
            &mut self.browser.session,
            SessionEvent::ResetZoom(tab_id.to_owned()),
            now_u64(),
        );
        self.browser_send_zoom(tab_id);
    }

    fn browser_send_zoom(&mut self, tab_id: &str) {
        let Some(factor) = self.browser.session.tabs.get(tab_id).map(|t| t.zoom_factor) else {
            return;
        };
        let Some(host_tab_id) = self.browser_host_tab(tab_id) else {
            return;
        };
        if let Some(rt) = self.browser.panes.get_mut(tab_id) {
            rt.applied_zoom = factor;
        }
        let payload = self.browser_tab_payload(tab_id, &host_tab_id, json!({ "factor": factor }));
        self.raw_call(
            "browser_tab_zoom",
            payload,
            Pending::Browser(BrowserWsPending::Zoom {
                tab_id: tab_id.to_owned(),
            }),
        );
    }

    /// A finished load drops the page's zoom: apply the tab's again.
    pub(super) fn browser_reapply_zoom(&mut self, tab_id: &str) {
        let zoomed = self
            .browser
            .session
            .tabs
            .get(tab_id)
            .is_some_and(|t| (t.zoom_factor - 1.0).abs() > 0.001);
        if zoomed && !self.browser_read_only(tab_id) {
            self.browser_send_zoom(tab_id);
        }
    }

    pub(super) fn browser_zoom_reply(&mut self, tab_id: &str, result: Result<Option<Value>, WsError>) {
        match result {
            Ok(Some(v)) => {
                if let Some(applied) = v.get("zoomFactor").and_then(Value::as_f64) {
                    step_session(
                        &mut self.browser.session,
                        SessionEvent::SetZoomFactor(tab_id.to_owned(), applied),
                        now_u64(),
                    );
                    if let Some(rt) = self.browser.panes.get_mut(tab_id) {
                        rt.applied_zoom = applied;
                    }
                }
            }
            Ok(None) => {}
            Err(e) => log::warn!("[browser] browser_tab_zoom failed: {}", e.code),
        }
    }

    // ---- Find ----------------------------------------------------------

    /// Opens (or refocuses) the find bar.
    pub fn browser_open_find(&mut self, tab_id: &str) {
        if self.browser_read_only(tab_id) {
            return;
        }
        if let Some(rt) = self.browser.panes.get_mut(tab_id) {
            rt.find.get_or_insert_with(FindBar::default);
        }
    }

    /// Moves to the next (or previous) match of the find bar's query.
    pub fn browser_find(&mut self, tab_id: &str, backward: bool) {
        let Some(query) = self
            .browser
            .panes
            .get(tab_id)
            .and_then(|rt| rt.find.as_ref())
            .map(|f| f.edit.text.clone())
        else {
            return;
        };
        self.browser_send_find(tab_id, &query, backward);
    }

    fn browser_send_find(&mut self, tab_id: &str, query: &str, backward: bool) {
        if self.browser_read_only(tab_id) {
            return;
        }
        let Some(host_tab_id) = self.browser_host_tab(tab_id) else {
            return;
        };
        if let Some(find) = self.browser.panes.get_mut(tab_id).and_then(|rt| rt.find.as_mut()) {
            find.sent = query.to_owned();
            if query.is_empty() {
                find.current = 0;
                find.total = 0;
                find.searched = false;
            }
        }
        let extra = if query.is_empty() {
            json!({ "query": "", "clear": true })
        } else {
            json!({ "query": query, "direction": if backward { "prev" } else { "next" } })
        };
        let payload = self.browser_tab_payload(tab_id, &host_tab_id, extra);
        self.raw_call(
            "browser_tab_find",
            payload,
            Pending::Browser(BrowserWsPending::Find {
                tab_id: tab_id.to_owned(),
                query: query.to_owned(),
            }),
        );
    }

    /// Searches again when the find bar's text changed since the last search.
    pub(super) fn browser_find_as_typed(&mut self) {
        let changed: Vec<(String, String)> = self
            .browser
            .panes
            .iter()
            .filter_map(|(id, rt)| {
                let find = rt.find.as_ref()?;
                (find.edit.text != find.sent).then(|| (id.clone(), find.edit.text.clone()))
            })
            .collect();
        for (tab_id, query) in changed {
            self.browser_send_find(&tab_id, &query, false);
        }
    }

    /// Closes the find bar and clears the page's highlighted match.
    pub fn browser_close_find(&mut self, tab_id: &str) {
        let had = self
            .browser
            .panes
            .get_mut(tab_id)
            .and_then(|rt| rt.find.take())
            .is_some_and(|f| !f.sent.is_empty());
        if !had || self.browser_read_only(tab_id) {
            return;
        }
        if let Some(host_tab_id) = self.browser_host_tab(tab_id) {
            let payload =
                self.browser_tab_payload(tab_id, &host_tab_id, json!({ "query": "", "clear": true }));
            self.raw_call(
                "browser_tab_find",
                payload,
                Pending::Browser(BrowserWsPending::Find {
                    tab_id: tab_id.to_owned(),
                    query: String::new(),
                }),
            );
        }
    }

    pub(super) fn browser_find_reply(
        &mut self,
        tab_id: &str,
        query: &str,
        result: Result<Option<Value>, WsError>,
    ) {
        let reply = match result {
            Ok(v) => v.unwrap_or(Value::Null),
            Err(e) => {
                log::warn!("[browser] browser_tab_find failed: {}", e.code);
                return;
            }
        };
        let Some(find) = self.browser.panes.get_mut(tab_id).and_then(|rt| rt.find.as_mut()) else {
            return;
        };
        // A reply to an older query than the bar now holds is stale.
        if query.is_empty() || find.edit.text != query {
            return;
        }
        let count = |k: &str| {
            reply
                .get(k)
                .and_then(Value::as_u64)
                .map_or(0, |n| u32::try_from(n).unwrap_or(u32::MAX))
        };
        find.current = count("current");
        find.total = count("total");
        find.searched = true;
    }

    // ---- Page dialogs --------------------------------------------------

    /// Primes the prompt field when a new dialog shows; forgets it when gone.
    pub(super) fn browser_dialog_changed(&mut self, tab_id: &str) {
        let dialog = self.browser.session.tabs.get(tab_id).and_then(|t| t.dialog.clone());
        let Some(rt) = self.browser.panes.get_mut(tab_id) else {
            return;
        };
        match dialog {
            Some(d) if !rt.dialog_seen => {
                rt.prompt_edit = TextEdit::new(&d.default_text);
                rt.dialog_seen = true;
                log::info!("[browser] page dialog shown");
            }
            Some(_) => {}
            None => rt.dialog_seen = false,
        }
    }

    /// Answers the page's dialog: OK (with the prompt's text) or Cancel.
    /// An agent's tab is the agent's to answer until the user stops it.
    pub fn browser_answer_dialog(&mut self, tab_id: &str, accept: bool) {
        if self.browser_read_only(tab_id) {
            return;
        }
        let Some((kind, dialog_id)) = self
            .browser
            .session
            .tabs
            .get(tab_id)
            .and_then(|t| t.dialog.as_ref())
            .map(|d| (d.kind, d.id))
        else {
            return;
        };
        let Some(host_tab_id) = self.browser_host_tab(tab_id) else {
            return;
        };
        let text = self
            .browser
            .panes
            .get(tab_id)
            .filter(|_| accept && kind == BrowserDialogKind::Prompt)
            .map(|rt| rt.prompt_edit.text.clone());
        if let Some(tab) = self.browser.session.tabs.get_mut(tab_id) {
            tab.dialog = None;
        }
        if let Some(rt) = self.browser.panes.get_mut(tab_id) {
            rt.dialog_seen = false;
        }
        let mut extra = json!({ "action": if accept { "accept" } else { "dismiss" } });
        if let Some(text) = text {
            extra["text"] = json!(text);
        }
        if let Some(id) = dialog_id {
            extra["dialogId"] = json!(id);
        }
        let payload = self.browser_tab_payload(tab_id, &host_tab_id, extra);
        self.raw_call(
            "browser_tab_dialog",
            payload,
            Pending::Browser(BrowserWsPending::Dialog {
                tab_id: tab_id.to_owned(),
            }),
        );
    }

    pub(super) fn browser_dialog_reply(&mut self, _tab_id: &str, result: Result<Option<Value>, WsError>) {
        if let Err(e) = result {
            log::warn!("[browser] browser_tab_dialog failed: {}", e.code);
            self.toast_error("Couldn't answer the page dialog", &e.message);
        }
    }

    // ---- File chooser --------------------------------------------------

    /// Opens the file chooser for the file input at the viewport point `(x, y)`.
    pub fn browser_open_file_pick(&mut self, tab_id: &str, x: f32, y: f32) {
        if self.browser_read_only(tab_id) || self.browser_host_tab(tab_id).is_none() {
            return;
        }
        if let Some(rt) = self.browser.panes.get_mut(tab_id) {
            rt.file_pick = Some(FilePick {
                x,
                y,
                edit: TextEdit::new(""),
            });
        }
    }

    pub fn browser_cancel_file_pick(&mut self, tab_id: &str) {
        if let Some(rt) = self.browser.panes.get_mut(tab_id) {
            rt.file_pick = None;
        }
    }

    /// The project folder files are chosen from: the tab's project.
    pub(crate) fn browser_project_root(&self, tab_id: &str) -> Option<String> {
        let project_id = self.browser.panes.get(tab_id)?.project_id.clone();
        self.projects
            .store
            .projects
            .iter()
            .find(|p| p.id == project_id)
            .and_then(|p| p.path.clone())
    }

    /// Sets the typed project files on the chosen file input.
    pub fn browser_submit_file_pick(&mut self, tab_id: &str) {
        if self.browser_read_only(tab_id) {
            self.browser_cancel_file_pick(tab_id);
            return;
        }
        let Some(pick) = self.browser.panes.get(tab_id).and_then(|rt| rt.file_pick.clone()) else {
            return;
        };
        let root = self.browser_project_root(tab_id).unwrap_or_default();
        let files = resolve_chosen_files(&root, &pick.edit.text);
        if files.is_empty() {
            self.toast_error("Enter a file path", "Name one or more files in this project.");
            return;
        }
        if files.len() > MAX_CHOSEN_FILES {
            self.toast_error("Too many files", "Choose at most 32 files at once.");
            return;
        }
        let Some(host_tab_id) = self.browser_host_tab(tab_id) else {
            return;
        };
        self.browser_cancel_file_pick(tab_id);
        let payload = self.browser_tab_payload(
            tab_id,
            &host_tab_id,
            json!({ "x": pick.x.max(0.0), "y": pick.y.max(0.0), "files": files }),
        );
        self.raw_call(
            "browser_tab_file_chooser",
            payload,
            Pending::Browser(BrowserWsPending::FileChooser {
                tab_id: tab_id.to_owned(),
            }),
        );
    }

    pub(super) fn browser_file_chooser_reply(
        &mut self,
        _tab_id: &str,
        result: Result<Option<Value>, WsError>,
    ) {
        match result {
            Ok(v) => {
                let n = v.as_ref().and_then(|v| v.get("count")).and_then(Value::as_u64).unwrap_or(0);
                let title = if n == 1 { "1 file chosen".to_owned() } else { format!("{n} files chosen") };
                self.toasts.push(self.now, ToastKind::Info, title, None);
            }
            Err(e) => {
                log::warn!("[browser] browser_tab_file_chooser failed: {}", e.code);
                let why = match e.code.as_str() {
                    "not_found" => "There is no file field at that spot on the page.",
                    "forbidden" => "Choose files that exist inside this project.",
                    _ => "The page did not take the files.",
                };
                self.toast_error("Couldn't choose files", why);
            }
        }
    }

    // ---- Consent strip -------------------------------------------------

    /// The browser tab that hosts the consent strip, with the ticket it
    /// shows: the focused pane's active tab when it is a browser tab
    /// (`hosting`), preferring the ticket of the session driving that tab.
    /// The in-chat card hosts every other ticket.
    pub(crate) fn browser_consent_host(&self) -> Option<(String, &Value)> {
        let pending = &self.chat.acp.pending_browser_consents;
        if pending.is_empty() || self.workspace.record().is_none() {
            return None;
        }
        let tree = self.workspace.tree();
        let leaf = model::workspace::leaves(self.workspace.root())
            .into_iter()
            .find(|l| l.id == tree.active_pane_id)?;
        let tab = leaf
            .tabs
            .iter()
            .find(|t| Some(t.id()) == leaf.active_tab_id.as_deref())?;
        let Tab::Browser { browser_tab_id, .. } = tab else {
            return None;
        };
        let rt = self.browser.panes.get(browser_tab_id);
        let host = rt.and_then(|r| r.host_tab_id.as_deref());
        let owner = self
            .browser
            .control
            .agent_tab_session(browser_tab_id)
            .or_else(|| host.and_then(|h| self.browser.control.agent_tab_session(h)))
            .or_else(|| rt.and_then(|r| r.session_id.as_deref()));
        let session_of = |v: &Value| v.get("sessionId").and_then(Value::as_str).map(str::to_owned);
        let ticket = pending
            .values()
            .find(|v| owner.is_some() && session_of(v).as_deref() == owner)
            .or_else(|| pending.values().next())?;
        Some((browser_tab_id.clone(), ticket))
    }

    /// Whether the strip's answers for `request_id` accept presses yet.
    pub(crate) fn browser_consent_armed(&self, request_id: &str) -> bool {
        self.browser
            .consent_shown
            .get(request_id)
            .is_some_and(|shown| self.now - shown >= CONSENT_ARM_DELAY)
    }

    /// Notes when the hosted ticket first showed; returns how long until it arms.
    pub(super) fn browser_track_consent(&mut self) -> Option<std::time::Duration> {
        let hosted = self
            .browser_consent_host()
            .and_then(|(_, t)| t.get("requestId").and_then(Value::as_str).map(str::to_owned));
        let pending = &self.chat.acp.pending_browser_consents;
        self.browser.consent_shown.retain(|id, _| pending.contains_key(id));
        let id = hosted?;
        let now = self.now;
        let shown = *self.browser.consent_shown.entry(id).or_insert(now);
        let left = shown + CONSENT_ARM_DELAY - now;
        (left > 0.0).then(|| std::time::Duration::from_secs_f64(left + 0.02))
    }

    /// An answer pressed on the strip: ignored until the buttons arm.
    pub(crate) fn browser_consent_answer(&mut self, request_id: String, option_id: String) {
        if !self.browser_consent_armed(&request_id) {
            log::info!("[browser] consent answer before the strip armed; ignored");
            return;
        }
        self.respond_browser_consent(request_id, option_id);
    }
}
