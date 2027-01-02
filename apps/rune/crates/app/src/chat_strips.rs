//! The chat's docks over the composer that are not prompts: the agent-control strips with Stop
//! (`BrowserAgentIndicator`, `ComuAgentIndicator`), the Computer Use consent card
//! (`ComuConsentCard`) and the automation suggestion card (`ChatAutomationSuggestion`), in
//! React's order around the browser consent card (`AgentChatPanel.tsx`).

use std::collections::BTreeSet;

use client::http::{HttpError, HttpRequest, Method};
use model::automation_suggestion::{self as suggestion, Offers, Snoozes, Suggestion};
use model::comu_control::ComuControl;
use rune::{El, col};
use serde_json::{Value, json};
use theme::Tokens;
use troupe_protocol::ws::{WsError, WsRequestType};
use ui::chat::comu_consent::Place;
use ui::chat::strips::Strip;

use crate::State;
use crate::composer::Host;
use crate::consent_host::Surface;
use crate::sync::{CLOSED, Pending};

const SUGGESTIONS: &str = "/api/automation-suggestions";

/// What a strip's HTTP call is for.
#[derive(Clone, Debug, PartialEq)]
pub enum StripFetch {
    /// `POST /host/comu/stop` for a chat.
    ComuStop(String),
    /// `POST /api/automation-suggestions/match` for a chat's sent prompt.
    Match { session: String, project: String, message: String },
    /// `POST /api/automation-suggestions/accept` after Create automation.
    Accept { fingerprint: String },
    /// `POST /api/automation-suggestions/dismiss` for a chat's card.
    Dismiss { session: String },
}

#[derive(Default)]
pub struct StripsUi {
    /// Which chats drive Computer Use and which the user stopped.
    pub(crate) comu: ComuControl,
    /// Chats whose Stop is in flight (`pending`), per control.
    browser_stopping: BTreeSet<String>,
    comu_stopping: BTreeSet<String>,
    /// Every chat's automation suggestion offer.
    pub(crate) offers: Offers,
    /// This device's "Not now" snoozes.
    pub(crate) snoozes: Snoozes,
    /// Whether the saved snoozes were read; no match is asked before, so a snoozed
    /// suggestion never shows after a reload.
    pub(crate) snoozes_read: SnoozeRead,
    /// A Create automation whose chat is still starting: the card's chat, project and
    /// fingerprint. The accept waits for the launch to finish (`finalizeChatLaunch`).
    pub(crate) launching: Option<(String, String, String)>,
    /// When each consent card on screen (browser and Computer Use) first showed; its answers
    /// arm a moment later (`useConsentArmed`).
    pub(crate) arming: model::consent_arm::Arming,
    /// The consent cards (`Surface` keys) the view drew: each surface notes itself as it
    /// draws, and the view clears the set before it builds, so after a frame it holds exactly
    /// the cards on screen (as React's mounted cards).
    pub(crate) consent_shown: std::cell::RefCell<BTreeSet<String>>,
    /// The request the browser consent strip drew in the last view (React's
    /// `browser-consent-strip-store`): a chat leaves that ticket to the strip.
    pub(crate) strip_last: std::cell::RefCell<Option<String>>,
    /// Whether an overlay covered the workspace in the last view (`useInterfaceOverlayOpen`).
    pub(crate) overlay_drawn: std::cell::Cell<bool>,
    /// `overlay_drawn` as the last arming poll saw it: a flip redraws the chats' cards.
    pub(crate) overlay_seen: bool,
    /// Consent cards drawn before the arming poll saw them, which woke the window once.
    pub(crate) consent_woke: std::cell::RefCell<BTreeSet<String>>,
    /// Every HTTP call sent, for the tests.
    #[cfg(test)]
    pub(crate) sent: Vec<(String, Option<Value>)>,
}

/// The saved snoozes' read on this device.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum SnoozeRead {
    #[default]
    Unasked,
    Asked,
    /// Read, or unreadable (then this screen keeps its own, as React's `load` falls back to
    /// none).
    Settled,
}

fn post(path: &str, body: Value) -> HttpRequest {
    HttpRequest { method: Method::Post, path: path.to_owned(), body: Some(body), command_id: None }
}

/// This device's IANA time zone, or None when it cannot be read.
pub(crate) fn device_timezone() -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        let options = js_sys::Intl::DateTimeFormat::new(&js_sys::Array::new(), &js_sys::Object::new()).resolved_options();
        js_sys::Reflect::get(&options, &"timeZone".into()).ok().and_then(|v| v.as_string())
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        iana_time_zone::get_timezone().ok()
    }
}

/// The IANA time zone the host groups asks by (`Intl.DateTimeFormat().resolvedOptions().timeZone`).
pub(crate) fn user_timezone() -> String {
    device_timezone().unwrap_or_else(|| "UTC".into())
}

/// React's `CHAT_GUTTER_X` column around a dock, `pt` above and `pb` below it.
pub(crate) fn gutter(key: String, phone: bool, narrow: bool, pt: f32, pb: f32, child: El) -> El {
    col().key(key).w_full().items_center().px(if phone { 16.0 } else { crate::composer::chat_gutter(narrow) }).pt(pt).pb(pb).child(col().w_full().max_w(ui::chat::COLUMN_MAX_W).shrink().min_h(0.0).child(child))
}

pub(crate) fn closed(s: &State, session_id: &str) -> bool {
    s.session.chat.acp.sessions.get(session_id).is_none_or(|x| x.status == model::acp::types::SessionStatus::Closed)
}

/// The browser and Computer Use strips of an open chat, each only while its agent drives it.
pub(crate) fn strips(s: &State, t: &'static Tokens, session_id: &str, phone: bool) -> Vec<El> {
    if closed(s, session_id) {
        return Vec::new();
    }
    let narrow = s.composer_narrow(&Host::Chat(session_id.to_owned()));
    let mut out = Vec::new();
    if s.browser.control.session_drives_browser(session_id) {
        let stopped = s.browser.control.is_session_stopped(session_id);
        let pending = s.session.strips.browser_stopping.contains(session_id);
        let strip = ui::chat::strips::strip(t, Strip::Browser, session_id, stopped, pending, phone, |s: &mut State, id| s.stop_browser_agent(id));
        out.push(gutter(format!("browser-strip-{session_id}"), phone, narrow, 6.0, 0.0, strip));
    }
    if s.session.strips.comu.drives(session_id) {
        let stopped = s.session.strips.comu.stopped(session_id);
        let pending = s.session.strips.comu_stopping.contains(session_id);
        let strip = ui::chat::strips::strip(t, Strip::Comu, session_id, stopped, pending, phone, |s: &mut State, id| s.stop_comu_agent(id));
        out.push(gutter(format!("comu-strip-{session_id}"), phone, narrow, 6.0, 0.0, strip));
    }
    out
}

/// The Computer Use consent an open chat's card asks. An overlay covering the workspace hands it to
/// the corner host (`showComuConsentCard`).
pub(crate) fn comu_ticket<'s>(s: &'s State, session_id: &str) -> Option<&'s Value> {
    let ticket = s.session.chat.acp.pending_comu_consents.values().find(|v| v.get("sessionId").and_then(Value::as_str) == Some(session_id));
    ticket.filter(|_| !closed(s, session_id) && !s.session.strips.overlay_drawn.get())
}

/// The Computer Use consent card and the automation suggestion card, after the browser
/// consent card.
pub(crate) fn cards(s: &State, t: &'static Tokens, session_id: &str, phone: bool) -> Vec<El> {
    if closed(s, session_id) {
        return Vec::new();
    }
    let mut out = Vec::new();
    if let Some(ticket) = comu_ticket(s, session_id) {
        let agent = s.shown_agent_name(&Host::Chat(session_id.to_owned()));
        let armed = ticket.get("requestId").and_then(Value::as_str).is_some_and(|id| s.consent_drawn(Surface::Chat, id));
        let card = ui::chat::comu_consent::card(t, ticket, agent.as_deref(), phone, Place::Chat, armed, |s: &mut State, request, option| {
            s.comu_consent_answer(Surface::Chat, request, option)
        });
        out.push(col().key(format!("comu-consent-dock-{session_id}")).w_full().child(card));
    }
    if let Some(shown) = s.shown_suggestion(session_id) {
        let busy = s.session.strips.offers.is_busy(session_id);
        let answers = ui::chat::suggestion::Answers {
            create: |s: &mut State, id| s.suggestion_create(&id),
            later: |s: &mut State, id| s.suggestion_later(&id),
            dismiss: |s: &mut State, id| s.suggestion_dismiss(&id),
        };
        let card = ui::chat::suggestion::card(t, session_id, &suggestion::copy(shown), busy, !s.writes_admitted(), phone, answers);
        out.push(col().key(format!("automation-suggestion-{session_id}")).w_full().child(card));
    }
    out
}

impl State {
    fn strip_send(&mut self, request: HttpRequest, tag: StripFetch) {
        #[cfg(test)]
        self.session.strips.sent.push((request.path.clone(), request.body.clone()));
        if let Some(host) = &mut self.session.host {
            host.request(request, crate::host::Fetch::Strip(tag));
        }
    }

    /// Whether the Stop of this chat session's agent browsing is in flight, for the chat strip
    /// and the browser tab's Stop alike.
    pub(crate) fn browser_stop_pending(&self, session_id: &str) -> bool {
        self.session.strips.browser_stopping.contains(session_id)
    }

    /// `stopBrowserAgent`: the host ends the agent's browsing until the next message.
    pub(crate) fn stop_browser_agent(&mut self, session_id: String) {
        if !self.session.strips.browser_stopping.insert(session_id.clone()) {
            return;
        }
        log::info!("[chat] stop agent browsing");
        self.call(WsRequestType::BrowserStop, json!({ "sessionId": session_id }), Pending::BrowserStop(session_id));
    }

    pub(crate) fn browser_stop_settled(&mut self, session_id: String, result: Result<Option<Value>, WsError>) {
        self.session.strips.browser_stopping.remove(&session_id);
        if let Err(e) = result {
            log::warn!("[chat] browser stop failed: {}", e.code);
            self.toast_error("Could not stop the agent browser. Try again.", "");
        }
    }

    /// The link was replaced before a Stop was answered: the button works again.
    pub(crate) fn strips_link_replaced(&mut self) -> usize {
        let strips = &mut self.session.strips;
        std::mem::take(&mut strips.comu_stopping).len() + std::mem::take(&mut strips.browser_stopping).len()
    }

    /// `stopComuAgent`: the host ends Computer Use until the next message.
    pub(crate) fn stop_comu_agent(&mut self, session_id: String) {
        if !self.session.strips.comu_stopping.insert(session_id.clone()) {
            return;
        }
        log::info!("[chat] stop Computer Use");
        self.strip_send(post("/host/comu/stop", json!({ "sessionId": session_id })), StripFetch::ComuStop(session_id));
    }

    /// `comu_session_active` and `comu_stop_changed`; true when the event was one of them.
    pub(crate) fn comu_raw_event(&mut self, kind: &str, payload: &Value) -> bool {
        if !matches!(kind, "comu_session_active" | "comu_stop_changed") {
            return false;
        }
        if self.session.strips.comu.on_event(kind, payload) {
            log::info!("[comu] {kind} applied");
        }
        true
    }

    /// The `comuState` a (re)subscribe or snapshot reply carries (`installSessionState`): an
    /// event lost while the link was down is made up for.
    pub(crate) fn comu_recovered(&mut self, session_id: &str, state: Option<&Value>) {
        if let Some(state) = state
            && self.session.strips.comu.install(session_id, state)
        {
            log::info!("[comu] session state recovered");
        }
    }

    /// `respondConsent`: the card leaves while its answer is in flight.
    pub(crate) fn respond_comu_consent(&mut self, request_id: String, option_id: String) {
        let Some(ticket) = self.session.chat.acp.pending_comu_consents.remove(&request_id) else { return };
        let session = ticket.get("sessionId").and_then(Value::as_str).unwrap_or_default();
        let agent_id = self.session.chat.acp.sessions.get(session).map(|s| s.agent_id.clone()).unwrap_or_default();
        log::info!("[comu] consent answer {option_id}");
        let payload = json!({ "agentId": agent_id, "requestId": request_id, "optionId": option_id });
        self.command(WsRequestType::RespondPermission, payload, Pending::ComuConsent(Box::new(ticket)));
    }

    /// The host's reply to a consent answer: a stale ticket stays gone, a refused one comes
    /// back and says why (`classifyConsentError`).
    pub(crate) fn comu_consent_settled(&mut self, ticket: Value, result: Result<Option<Value>, WsError>) {
        let Err(e) = result else { return };
        log::warn!("[comu] consent answer refused: {}", e.code);
        let message = match e.code.as_str() {
            "TICKET_NOT_FOUND" | "TICKET_ALREADY_RESOLVED" | "stale" | "already_resolved" => return,
            "TICKET_TOO_EARLY" | "rate_limited" => "Give the approval card a moment, then click again.",
            _ => "Could not send your Computer Use answer. Try again.",
        };
        let request_id = ticket.get("requestId").and_then(Value::as_str).unwrap_or_default().to_owned();
        // The host closed the ticket while the answer was out: it stays gone.
        if self.session.chat.acp.closed_consents.contains(&request_id) {
            return;
        }
        self.session.chat.acp.pending_comu_consents.entry(request_id).or_insert(ticket);
        self.toast_error(message, "");
    }

    pub(crate) fn suggestions_on(&self) -> bool {
        self.settings.get("suggestAutomations") != &Value::Bool(false)
    }

    fn shown_suggestion(&self, session_id: &str) -> Option<&Suggestion> {
        let project = self.session.chat.acp.session_project_id(session_id);
        self.session.strips.offers.shown(session_id, project, self.suggestions_on(), &self.session.strips.snoozes, crate::ids::now_ms())
    }

    /// `useChatAutomationSuggestion`'s effect for every open chat: a prompt this client sent
    /// asks the host whether it repeats an ask. The next snooze end on the frame clock, for the
    /// poll's wake (snoozes keep wall-clock milliseconds, as `suggestion-snooze.ts`).
    pub(crate) fn suggestions_tick(&mut self, now: f64) -> Option<f64> {
        let enabled = self.suggestions_on();
        self.suggestion_launch_settled();
        let open: BTreeSet<String> = self.open_chat_tabs().into_iter().collect();
        self.session.strips.offers.reset_failed(|session| enabled && open.contains(session));
        if enabled && !open.is_empty() && self.session.strips.snoozes_read != SnoozeRead::Settled {
            self.read_snoozes();
            return None;
        }
        for session_id in open {
            if closed(self, &session_id) {
                continue;
            }
            let project = self.session.chat.acp.session_project_id(&session_id).map(str::to_owned);
            let last = self.session.chat.acp.messages.get(&session_id).and_then(|m| suggestion::last_user_prompt(m));
            let Some((message, text)) = self.session.strips.offers.want_match(&session_id, project.as_deref(), last, enabled) else { continue };
            let project = project.unwrap_or_default();
            let body = json!({ "project_id": project, "text": text, "timezone": user_timezone() });
            self.strip_send(post(&format!("{SUGGESTIONS}/match"), body), StripFetch::Match { session: session_id, project, message });
        }
        let wall = crate::ids::now_ms();
        self.session.strips.snoozes.next_end(wall).map(|end| now + (end - wall) / 1000.0)
    }

    /// Create automation (`useSuggestionActions.create`): a new chat in the project seeded with
    /// the build prompt (`launchSuggestionChat`). It starts at once only from an empty launcher
    /// draft, so no file the user left attached rides along unasked. Otherwise, or without a
    /// ready agent, the launcher opens with the prompt as its draft. A launch that did not
    /// start keeps the card so it can be tried again; the accept is recorded only after.
    ///
    /// A failed launch used to leave that prompt in the launcher. The next click then saw a
    /// non-empty draft, opened the launcher and accepted the card (`/accept`) even though no
    /// chat had started. The leftover prompt is not the user's draft: the click retries the
    /// start, and the prompt is taken back out of the launcher.
    pub(crate) fn suggestion_create(&mut self, session_id: &str) {
        let Some((project, s)) = self.session.strips.offers.card(session_id).cloned() else { return };
        self.suggestion_launch(session_id, &project, &s);
    }

    /// `suggestion_create` for any card: `session_id` is what the card's busy state and launch
    /// wait are kept under, a chat's session id or the Automations panel's own key.
    pub(crate) fn suggestion_launch(&mut self, session_id: &str, project: &str, s: &Suggestion) {
        let (project, s) = (project.to_owned(), s.clone());
        let prompt = suggestion::prompt(&s);
        let host = Host::Launcher(project.clone());
        let untouched = self.launcher_holds_prompt(&host, &prompt)
            || self.draft(&host).is_none_or(|d| d.attachments.is_empty() && d.edit.text.trim().is_empty());
        let draft = self.draft_mut(&host);
        draft.edit = ui::composer::field::edit_of(&ui::composer::parse_display(&prompt));
        self.composer_changed(&host);
        if untouched && self.launcher_ready(&project) && self.session.composer.launching.is_none() {
            self.launch_from(&host);
            if self.session.composer.launching.is_some() {
                // The agent is starting: the card waits, busy, for the launch to finish.
                log::info!("[automations.suggestions] the build chat is starting");
                self.session.strips.offers.set_busy(session_id, true);
                self.session.strips.launching = Some((session_id.to_owned(), project, s.fingerprint));
                return;
            }
            // A warm session took the prompt at once and emptied the draft; else nothing started.
            if !self.draft(&host).is_some_and(|d| d.edit.text.is_empty()) {
                log::warn!("[automations.suggestions] the build chat did not start");
                self.retract_build_prompt(&host, &prompt);
                return;
            }
            log::info!("[automations.suggestions] launched the build chat");
        } else {
            log::info!("[automations.suggestions] opened the launcher with the build prompt");
            self.open_new_chat(Some(&project), None, "automation-suggestion");
            self.toasts.push(self.now, ui::overlay::ToastKind::Info, "Pick an agent to build the automation", None);
        }
        self.suggestion_accept(session_id, &project, s.fingerprint);
    }

    /// The launcher draft holds only this build prompt, with no attachment. A failed launch
    /// leaves the prompt there; that is not a draft the user wrote.
    fn launcher_holds_prompt(&self, host: &Host, prompt: &str) -> bool {
        self.draft(host).is_some_and(|d| d.attachments.is_empty() && d.edit.text.trim() == prompt.trim())
    }

    /// Take a failed launch's prompt back out of the launcher, so the next click starts again.
    fn retract_build_prompt(&mut self, host: &Host, prompt: &str) {
        if !self.launcher_holds_prompt(host, prompt) {
            return;
        }
        self.draft_mut(host).edit.clear();
        self.composer_changed(host);
    }

    /// A launch that ended without a chat: take its prompt back when the card is still up.
    fn retract_failed_launch(&mut self, session_id: &str, project: &str, fingerprint: &str) {
        let prompt = self.session.strips.offers.card(session_id).map(|(_, s)| suggestion::prompt(s));
        let prompt = prompt.or_else(|| self.panel_suggestion(fingerprint).map(suggestion::prompt));
        let Some(prompt) = prompt else { return };
        self.retract_build_prompt(&Host::Launcher(project.to_owned()), &prompt);
    }

    fn suggestion_accept(&mut self, session_id: &str, project: &str, fingerprint: String) {
        let body = json!({ "project_id": project, "fingerprint": fingerprint });
        self.strip_send(post(&format!("{SUGGESTIONS}/accept"), body), StripFetch::Accept { fingerprint });
        self.session.strips.offers.answered(session_id);
    }

    /// A Create automation launch finished: a chat that started (its prompt left the
    /// launcher draft) records the accept and the card goes; a failed one keeps the card.
    fn suggestion_launch_settled(&mut self) {
        if self.session.composer.launching.is_some() {
            return;
        }
        let Some((session_id, project, fingerprint)) = self.session.strips.launching.take() else { return };
        let delivered = self.draft(&Host::Launcher(project.clone())).is_none_or(|d| d.edit.text.is_empty());
        if delivered {
            log::info!("[automations.suggestions] the build chat started");
            self.suggestion_accept(&session_id, &project, fingerprint);
        } else {
            log::warn!("[automations.suggestions] the build chat failed to start; the card stays");
            self.session.strips.offers.set_busy(&session_id, false);
            self.retract_failed_launch(&session_id, &project, &fingerprint);
        }
    }

    /// Not now: hidden on this device for a day.
    pub(crate) fn suggestion_later(&mut self, session_id: &str) {
        let Some((project, s)) = self.session.strips.offers.card(session_id).cloned() else { return };
        self.snooze_suggestion(&project, &s.fingerprint);
        self.session.strips.offers.answered(session_id);
    }

    /// `useSuggestionSnoozes.snooze`: this device keeps the suggestion hidden for a day.
    pub(crate) fn snooze_suggestion(&mut self, project: &str, fingerprint: &str) {
        self.session.strips.snoozes.snooze(project, fingerprint, crate::ids::now_ms());
        let key = suggestion::SNOOZES_STORAGE_KEY;
        self.write(key, self.session.strips.snoozes.to_value(), Pending::Write(key.to_owned()));
        log::info!("[automations.suggestions] snoozed a suggestion for a day");
    }

    /// The saved snoozes, read once before the first match is asked.
    pub(crate) fn read_snoozes(&mut self) {
        let down = crate::connection::link_is_down(&self.session.status);
        if down || self.session.strips.snoozes_read != SnoozeRead::Unasked {
            return;
        }
        self.session.strips.snoozes_read = SnoozeRead::Asked;
        let key = self.device_key(suggestion::SNOOZES_STORAGE_KEY);
        self.call(WsRequestType::StoreRead, json!({ "key": key }), Pending::ReadSnoozes);
    }

    pub(crate) fn snoozes_loaded(&mut self, saved: Option<Value>) {
        if self.session.strips.snoozes_read != SnoozeRead::Asked {
            return;
        }
        self.session.strips.snoozes_read = SnoozeRead::Settled;
        self.session.strips.snoozes.restore(saved.as_ref());
        log::info!("[automations.suggestions] restored {} snoozes", self.session.strips.snoozes.0.len());
    }

    /// A lost read is asked again on the next link; any other failure starts with none.
    pub(crate) fn snoozes_unread(&mut self, code: &str) {
        log::warn!("[automations.suggestions] reading the snoozes failed: {code}");
        if self.session.strips.snoozes_read == SnoozeRead::Asked {
            self.session.strips.snoozes_read = if code == CLOSED { SnoozeRead::Unasked } else { SnoozeRead::Settled };
        }
    }

    /// Don't suggest this again: the host forgets the suggestion.
    pub(crate) fn suggestion_dismiss(&mut self, session_id: &str) {
        let Some((project, s)) = self.session.strips.offers.card(session_id).cloned() else { return };
        self.session.strips.offers.set_busy(session_id, true);
        let body = json!({ "project_id": project, "fingerprint": s.fingerprint });
        self.strip_send(post(&format!("{SUGGESTIONS}/dismiss"), body), StripFetch::Dismiss { session: session_id.to_owned() });
    }

    pub(crate) fn strip_fetched(&mut self, tag: StripFetch, result: Result<Value, HttpError>) {
        match tag {
            StripFetch::ComuStop(session_id) => {
                self.session.strips.comu_stopping.remove(&session_id);
                if let Err(e) = result {
                    log::warn!("[comu] stop failed: {}", short(&e));
                    self.toast_error("Could not stop Computer Use. Try again.", "");
                }
            }
            StripFetch::Match { session, project, message } => match result.map_err(|e| short(&e)).and_then(|v| suggestion::parse_match(&v).map_err(str::to_owned)) {
                Ok(hit) => {
                    if self.session.strips.offers.matched(&session, &project, &message, hit, &self.session.strips.snoozes, crate::ids::now_ms()) {
                        log::info!("[automations.suggestions] a chat offers a suggestion");
                    }
                }
                Err(why) => {
                    log::warn!("[automations.suggestions] match failed: {why}");
                    self.session.strips.offers.match_failed(&session, &message);
                }
            },
            StripFetch::Accept { .. } => {
                if let Err(e) = result {
                    log::warn!("[automations.suggestions] launched but not recorded: {}", short(&e));
                }
                // `onAnswered` of the Automations panel: the host no longer lists it.
                self.panel_suggestions_reload();
            }
            StripFetch::Dismiss { session } => match result {
                Ok(_) => self.session.strips.offers.answered(&session),
                Err(e) => {
                    self.session.strips.offers.set_busy(&session, false);
                    let why = match &e {
                        HttpError::Refused { message, .. } => message.clone(),
                        other => other.to_string(),
                    };
                    self.toast_error(&format!("Could not dismiss the suggestion: {why}"), "");
                }
            },
        }
    }
}

/// An HTTP failure's code, for a log line that carries no host text.
fn short(e: &HttpError) -> String {
    match e {
        HttpError::Network(_) => "network".into(),
        HttpError::Refused { code, .. } => code.clone(),
        HttpError::InProgress => "in progress".into(),
    }
}
