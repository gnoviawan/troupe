//! The Automations panel's "Suggested" section (`SuggestedAutomations.tsx`,
//! `useAutomationSuggestions`, `useSuggestionActions`): repeated asks the host lists for the
//! project, above its automations. Nothing is read while the Suggest automations setting is
//! off. The section is silent while the list loads, fails or is empty, as React's returns
//! `null` for each. Create automation, Not now and Don't suggest this again answer a card the
//! way the chat's card does.

use client::http::HttpError;
use model::automation_suggestion::Suggestion;
use model::automations::routes::Call;
use model::automations::suggestions::{open, parse_list};
use rune::{El, col, text};
use theme::Tokens;
use ui::type_::{MICRO, sans};

use crate::State;
use crate::automations::{AutoFetch, Query, message};
use crate::chat_strips::{SnoozeRead, user_timezone};

/// What the panel's cards keep their busy state and launch wait under (React's one `busy`).
const PANEL_KEY: &str = "automations-panel";

/// The suggestion reads and answers of the Automations panel.
#[derive(Debug, Default)]
pub struct SuggestedUi {
    pub list: Query<Vec<Suggestion>>,
    /// The fingerprint whose Don't suggest this again is in flight.
    dismissing: Option<String>,
}

/// A suggestion call's purpose, carried on its reply.
#[derive(Clone, Debug, PartialEq)]
pub enum SuggestFetch {
    List { project: String, request: u64 },
    Dismiss { project: String, fingerprint: String },
}

impl State {
    /// The open suggestion with `fingerprint`, from the panel's list.
    pub(crate) fn panel_suggestion(&self, fingerprint: &str) -> Option<&Suggestion> {
        self.session.automations.suggested.list.data.as_ref()?.iter().find(|s| s.fingerprint == fingerprint)
    }

    /// Keeps the list read for the project the panel shows: read when the project or the
    /// setting turns on, dropped when it turns off, and the saved snoozes read once first.
    pub(crate) fn panel_suggestions_sync(&mut self) {
        let Some(project) = self.session.automations.project.clone() else { return };
        if !self.suggestions_on() {
            self.session.automations.suggested = SuggestedUi::default();
            return;
        }
        if self.session.strips.snoozes_read == SnoozeRead::Unasked {
            self.read_snoozes();
        }
        if self.session.automations.suggested.list.key.as_deref() != Some(&project) {
            self.panel_suggestions_load(&project);
        }
    }

    fn panel_suggestions_load(&mut self, project: &str) {
        let request = self.session.automations.next();
        self.session.automations.suggested.list.start(project, request);
        let call = Call::ListSuggestions { project_id: project.to_owned(), timezone: user_timezone() };
        self.automation_send(call, AutoFetch::Suggest(SuggestFetch::List { project: project.to_owned(), request }));
    }

    /// `suggestions.reload()`: read again, when the panel asks at all.
    pub(crate) fn panel_suggestions_reload(&mut self) {
        let Some(project) = self.session.automations.project.clone() else { return };
        if self.suggestions_on() && self.session.automations.suggested.list.key.is_some() {
            self.panel_suggestions_load(&project);
        }
    }

    /// The suggestions the section draws: this project's, not snoozed here.
    pub(crate) fn panel_suggestions_open(&self) -> Vec<&Suggestion> {
        let (Some(project), Some(list)) = (self.session.automations.project.as_deref(), self.session.automations.suggested.list.data.as_ref()) else {
            return Vec::new();
        };
        if self.session.automations.suggested.list.key.as_deref() != Some(project) || !self.suggestions_on() {
            return Vec::new();
        }
        open(list, project, &self.session.strips.snoozes, crate::ids::now_ms())
    }

    /// Whether an answer is in flight (`busy`).
    pub(crate) fn panel_suggestions_busy(&self) -> bool {
        self.session.automations.suggested.dismissing.is_some() || self.session.strips.offers.is_busy(PANEL_KEY)
    }

    /// Create automation: the same launch as a chat's card; the host's accept follows it.
    pub(crate) fn panel_suggestion_create(&mut self, fingerprint: &str) {
        let (Some(project), Some(s)) = (self.session.automations.project.clone(), self.panel_suggestion(fingerprint).cloned()) else { return };
        if self.panel_suggestions_busy() || !self.writes_admitted() {
            return;
        }
        log::info!("[automations.suggestions] create from the Automations tab");
        self.suggestion_launch(PANEL_KEY, &project, &s);
    }

    /// Not now: local to this device, so a read-only server keeps it.
    pub(crate) fn panel_suggestion_later(&mut self, fingerprint: &str) {
        let (Some(project), true) = (self.session.automations.project.clone(), !self.panel_suggestions_busy()) else { return };
        self.snooze_suggestion(&project, fingerprint);
        self.panel_suggestions_reload();
    }

    /// Don't suggest this again: the host forgets it; the section re-reads once it did.
    pub(crate) fn panel_suggestion_dismiss(&mut self, fingerprint: &str) {
        let Some(project) = self.session.automations.project.clone() else { return };
        if self.panel_suggestions_busy() || !self.writes_admitted() {
            return;
        }
        self.session.automations.suggested.dismissing = Some(fingerprint.to_owned());
        let call = Call::DismissSuggestion { project_id: project.clone(), fingerprint: fingerprint.to_owned() };
        self.automation_send(call, AutoFetch::Suggest(SuggestFetch::Dismiss { project, fingerprint: fingerprint.to_owned() }));
    }

    pub(crate) fn suggest_replied(&mut self, fetch: SuggestFetch, result: Result<serde_json::Value, HttpError>) {
        match fetch {
            SuggestFetch::List { project, request } => {
                if self.session.automations.suggested.list.key.as_deref() != Some(&project) {
                    return;
                }
                let parsed = match result {
                    Ok(reply) => parse_list(&reply).inspect_err(|e| log::warn!("[automations.suggestions] list returned an unexpected shape: {e}")),
                    Err(e) => {
                        let why = message(e);
                        log::warn!("[automations.suggestions] list failed: {why}");
                        Err(why)
                    }
                };
                self.session.automations.suggested.list.land(request, parsed);
            }
            SuggestFetch::Dismiss { project, fingerprint } => {
                let ui = &mut self.session.automations.suggested;
                if ui.dismissing.as_deref() == Some(&fingerprint) {
                    ui.dismissing = None;
                }
                match result {
                    Ok(_) => {
                        log::info!("[automations.suggestions] dismissed a suggestion of {project}");
                        self.panel_suggestions_reload();
                    }
                    Err(e) => {
                        let why = message(e);
                        log::warn!("[automations.suggestions] dismiss failed: {why}");
                        self.toast_error(&format!("Could not dismiss the suggestion: {why}"), "");
                    }
                }
            }
        }
    }
}

/// The "Suggested" section, none while there is nothing to offer (`open.length === 0`).
pub fn section(s: &State, t: &'static Tokens, phone: bool) -> Option<El> {
    let open = s.panel_suggestions_open();
    if open.is_empty() {
        return None;
    }
    let c = &t.colors;
    let busy = s.panel_suggestions_busy();
    let gated = !s.writes_admitted();
    let answers = || ui::chat::suggestion::Answers {
        create: |s: &mut State, fp| s.panel_suggestion_create(&fp),
        later: |s: &mut State, fp| s.panel_suggestion_later(&fp),
        dismiss: |s: &mut State, fp| s.panel_suggestion_dismiss(&fp),
    };
    let heading = text("SUGGESTED").font(sans(MICRO, 500.0, 18.0).tracking(0.025 * MICRO)).color(c.muted_foreground).px(4.0);
    let mut section = col().key("automation-suggested").role("region").label("Suggested").w_full().padding(8.0).gap(8.0).child(heading);
    for suggestion in open {
        let copy = model::automation_suggestion::copy(suggestion);
        section = section.child(ui::chat::suggestion::card(t, &suggestion.fingerprint, &copy, busy, gated, phone, answers()));
    }
    Some(section)
}
