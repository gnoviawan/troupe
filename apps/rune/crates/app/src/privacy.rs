//! The host's telemetry consent as every consent surface shares it (`telemetry-consent-store.ts`):
//! Settings → Privacy (`settings_privacy`), the onboarding step (`first_run_privacy`) and the
//! one-time notice (`privacy_notice`) read one view and write through one queue, so a change
//! from any of them shows on the others. It lives with the computer's session, because consent
//! belongs to the host.

use std::cell::Cell;
use std::collections::VecDeque;

use client::http::{HttpError, HttpRequest, Method};
use model::privacy::{Answers, Change, Choice, ROUTE, StepOutcome, View};
use model::settings::policy::Failure;
use model::setup::{self, Decision, PRIVACY_STEP};
use serde_json::{Value, json};

use crate::host::Fetch;
use crate::settings_policy::failure_of;
use crate::{Route, State};

/// How long a request may hold the next one back, in seconds, from when it is sent
/// (`STALLED_REQUEST_MS`).
pub const STALLED_SECS: f64 = 10.0;
/// How long the notice must show before it counts as seen (`NOTICE_SEEN_AFTER_MS`).
pub const SEEN_SECS: f64 = 4.0;
const SEEN_TICK_SECS: f64 = 0.5;

/// What a request on [`ROUTE`] is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PrivacyFetch {
    /// A consent read or change, by its number.
    Consent(u64),
    OnboardingStep(&'static str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    Show,
    CheckNotice,
    /// An empty change, before the notice opens: a device that may only view is refused.
    MaySave,
    Resync,
    /// The last answers again, after a stalled save landed late and undid them.
    LastChoice,
    PageChange,
    Step(Answers),
    RecordNotice { with_usage: bool },
}

#[derive(Clone, Debug, PartialEq)]
struct Asked {
    change: Option<Change>,
    purpose: Purpose,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Out {
    seq: u64,
    sent_at: f64,
    saves: bool,
    purpose: Purpose,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepFailure {
    NotSaved,
    ViewOnly,
}

/// `PrivacyStep`'s state.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StepUi {
    pub edited: Option<Answers>,
    pub saving: bool,
    pub failure: Option<StepFailure>,
}

/// `PrivacyNoticeCard`'s state.
#[derive(Clone, Debug, Default)]
pub struct NoticeUi {
    pub asked_host: bool,
    pub open: bool,
    pub saving: Option<Answers>,
    pub not_saved: bool,
    seen_since: Option<f64>,
    seen_recorded: bool,
    pub drawn: Cell<bool>,
}

#[derive(Clone, Debug, Default)]
pub struct PrivacyUi {
    pub view: Option<View>,
    /// The copy key of the failure the page or step shows (`useTelemetryConsent`'s `error`).
    pub error: Option<&'static str>,
    pub view_only: bool,
    pub step: StepUi,
    pub notice: NoticeUi,
    /// Onboarding answers whose save failed, for the notice to start from
    /// (`unsavedOnboardingAnswers`).
    pub unsaved: Option<Answers>,
    waiting: VecDeque<Asked>,
    out: Option<Out>,
    pub(crate) issued: u64,
    applied: u64,
    last_choice: Change,
    stalled_saves: Vec<u64>,
    late_save_landed: bool,
    #[cfg(test)]
    pub sent: Vec<HttpRequest>,
}

impl PrivacyUi {
    #[must_use]
    pub fn reading(&self) -> bool {
        self.view.is_none() && self.error.is_none()
    }

    #[must_use]
    pub fn off(&self) -> bool {
        self.view.as_ref().is_some_and(|v| v.disabled_by.is_some())
    }

    #[must_use]
    pub fn step_locked(&self) -> bool {
        self.view.is_none() || self.off() || self.step.failure == Some(StepFailure::ViewOnly)
    }

    #[must_use]
    pub fn step_answers(&self) -> Answers {
        if self.off() {
            return Answers::ALL_OFF;
        }
        self.step.edited.unwrap_or_else(|| self.view.as_ref().map_or(Answers::ALL_OFF, View::answers))
    }

    fn noticed(&self) -> bool {
        self.view.as_ref().is_some_and(|v| v.noticed_at_ms.is_some())
    }

    fn unsaved_pending(&self) -> Option<Answers> {
        self.unsaved.filter(|_| !self.noticed())
    }

    #[must_use]
    pub fn notice_answers(&self) -> Answers {
        self.notice
            .saving
            .or_else(|| self.unsaved_pending())
            .unwrap_or_else(|| self.view.as_ref().map_or(Answers::DEFAULT, View::answers))
    }
}

fn on_off(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

impl State {
    fn privacy_send(&mut self, request: HttpRequest, tag: PrivacyFetch) {
        #[cfg(test)]
        self.session.privacy.sent.push(request.clone());
        if let Some(host) = &mut self.session.host {
            host.request(request, Fetch::Privacy(tag));
        }
    }

    fn privacy_ask(&mut self, change: Option<Change>, purpose: Purpose) {
        let p = &mut self.session.privacy;
        if let Some(change) = change {
            p.last_choice = p.last_choice.then(change);
        }
        p.waiting.push_back(Asked { change, purpose });
        self.privacy_send_next();
    }

    fn privacy_send_next(&mut self) {
        let now = self.now;
        let p = &mut self.session.privacy;
        if p.out.is_some() {
            return;
        }
        let Some(Asked { change, purpose }) = p.waiting.pop_front() else { return };
        p.issued += 1;
        let seq = p.issued;
        p.out = Some(Out { seq, sent_at: now, saves: change.is_some(), purpose });
        let request = match change {
            None => HttpRequest::get(ROUTE),
            Some(change) => HttpRequest {
                method: Method::Put,
                path: ROUTE.into(),
                body: Some(json!(change)),
                command_id: None,
            },
        };
        self.privacy_send(request, PrivacyFetch::Consent(seq));
    }

    pub(crate) fn privacy_fetched(&mut self, tag: PrivacyFetch, result: Result<Value, HttpError>) {
        let seq = match tag {
            PrivacyFetch::Consent(seq) => seq,
            PrivacyFetch::OnboardingStep(step) => {
                if let Err(e) = result {
                    log::warn!("[telemetry-api] onboarding step {step} not reported: code={}", failure_of(e).code);
                }
                return;
            }
        };
        let reply = result.map_err(failure_of).and_then(|v| {
            serde_json::from_value::<View>(v)
                .map_err(|_| Failure::new("BAD_REPLY", "The host sent privacy settings this version can't read."))
        });
        let p = &mut self.session.privacy;
        let answered = p.out.filter(|out| out.seq == seq);
        let late_save = p.stalled_saves.contains(&seq);
        p.stalled_saves.retain(|stalled| *stalled != seq);
        let mut again = false;
        let mut undone = false;
        let outcome = reply.map(|view| {
            if late_save || answered.is_some_and(|out| out.saves) {
                p.late_save_landed = late_save;
            }
            undone = late_save && !p.last_choice.holds_in(&view);
            if seq > p.applied {
                p.applied = seq;
                p.view = Some(view);
            } else {
                again = true;
            }
        });
        if let Some(out) = answered {
            p.out = None;
            self.privacy_settled(out.purpose, outcome.map_err(|failure| failure.code));
        }
        if again {
            self.privacy_ask(None, Purpose::Resync);
        }
        if undone {
            self.privacy_send_last_choice();
        }
        self.privacy_send_next();
    }

    fn privacy_send_last_choice(&mut self) {
        let choice = self.session.privacy.last_choice;
        self.privacy_ask(Some(choice), Purpose::LastChoice);
    }

    fn privacy_settled(&mut self, purpose: Purpose, outcome: Result<(), String>) {
        if let Err(code) = &outcome {
            log::warn!("[telemetry-api] consent request ({purpose:?}) failed: code={code}");
        }
        let p = &mut self.session.privacy;
        let needs_notice = p.view.as_ref().is_some_and(View::needs_notice);
        match purpose {
            Purpose::Resync | Purpose::LastChoice => {}
            Purpose::Show => p.error = outcome.err().map(|_| "error.load"),
            Purpose::CheckNotice => {
                if outcome.is_ok() && needs_notice {
                    self.privacy_ask(Some(Change::default()), Purpose::MaySave);
                }
            }
            Purpose::MaySave => {
                if outcome.is_ok() && needs_notice {
                    log::info!("[privacy-notice] shown");
                    p.notice.open = true;
                }
            }
            Purpose::PageChange => {
                if p.waiting.iter().any(|a| a.purpose == Purpose::PageChange) {
                    return;
                }
                match outcome {
                    Ok(()) => p.error = None,
                    Err(code) if code == "FORBIDDEN" => p.view_only = true,
                    Err(_) => p.error = Some("error.save"),
                }
            }
            Purpose::Step(answers) => {
                p.step.saving = false;
                match outcome {
                    Ok(()) => {
                        p.unsaved = None;
                        log::info!("[onboarding] Privacy: usage={} errors={}", on_off(answers.usage), on_off(answers.errors));
                        if self.first_run.step == PRIVACY_STEP {
                            self.leave_onboarding_step(StepOutcome::Completed);
                        }
                    }
                    Err(code) if code == "FORBIDDEN" => p.step.failure = Some(StepFailure::ViewOnly),
                    Err(_) => {
                        p.unsaved = Some(answers);
                        p.step.failure = Some(StepFailure::NotSaved);
                    }
                }
            }
            Purpose::RecordNotice { with_usage } => {
                if !p.waiting.iter().any(|a| matches!(a.purpose, Purpose::RecordNotice { .. })) {
                    p.notice.saving = None;
                }
                if outcome.is_ok() {
                    p.unsaved = None;
                    log::info!("[privacy-notice] notice recorded{}", if with_usage { " with usage" } else { "" });
                } else {
                    p.notice.not_saved = true;
                }
            }
        }
    }

    pub(crate) fn privacy_tick(&mut self, now: f64) -> (bool, Option<f64>) {
        let mut changed = false;
        if let Some(out) = self.session.privacy.out
            && now - out.sent_at >= STALLED_SECS
        {
            self.session.privacy.out = None;
            if out.saves {
                self.session.privacy.stalled_saves.push(out.seq);
            }
            self.privacy_settled(out.purpose, Err("TELEMETRY_STALLED".to_owned()));
            self.privacy_send_next();
            changed = true;
        }
        if self.session.host.is_some() && self.privacy_notice_due() {
            self.privacy_check_notice();
        }
        let next_seen = self.privacy_seen_tick(now);
        let stalls = self.session.privacy.out.map(|out| out.sent_at + STALLED_SECS);
        (changed, [stalls, next_seen].into_iter().flatten().reduce(f64::min))
    }

    pub(crate) fn privacy_notice_due(&self) -> bool {
        !self.session.privacy.notice.asked_host
            && self.first_run.latched == Some(Decision::Skip)
            && self.route == Route::Workspace
            && self.writes_admitted()
    }

    pub(crate) fn privacy_check_notice(&mut self) {
        self.session.privacy.notice.asked_host = true;
        self.privacy_ask(None, Purpose::CheckNotice);
    }

    fn privacy_seen_tick(&mut self, now: f64) -> Option<f64> {
        let visible = self.notify.visible;
        let front = visible && self.toasts.visible().is_empty();
        let p = &mut self.session.privacy;
        if !p.notice.open || p.notice.seen_recorded || p.noticed() {
            return None;
        }
        if !(front && p.notice.drawn.get()) {
            p.notice.seen_since = None;
            return visible.then_some(now + SEEN_TICK_SECS);
        }
        let since = *p.notice.seen_since.get_or_insert(now);
        if now - since < SEEN_SECS {
            return Some(now + SEEN_TICK_SECS);
        }
        p.notice.seen_recorded = true;
        let answers = p.notice_answers();
        self.privacy_record(answers, false);
        None
    }

    fn privacy_record(&mut self, answers: Answers, with_usage: bool) {
        let p = &mut self.session.privacy;
        let change = if p.unsaved_pending().is_some() {
            answers.change()
        } else {
            Change {
                noticed: Some(true),
                usage: with_usage.then(|| Choice::answered(answers.usage)),
                ..Change::default()
            }
        };
        p.notice.not_saved = false;
        self.privacy_ask(Some(change), Purpose::RecordNotice { with_usage });
    }

    pub(crate) fn privacy_notice_toggle(&mut self) {
        let p = &mut self.session.privacy;
        let answers = p.notice_answers();
        let next = Answers { usage: !answers.usage, ..answers };
        p.notice.saving = Some(next);
        self.privacy_record(next, true);
    }

    pub(crate) fn privacy_notice_close(&mut self, reason: &str) {
        let answers = self.session.privacy.notice_answers();
        if !self.session.privacy.noticed() {
            self.privacy_record(answers, false);
        }
        log::info!("[privacy-notice] {reason}: usage={}", on_off(answers.usage));
        self.session.privacy.notice.open = false;
    }

    pub(crate) fn privacy_page_opened(&mut self) {
        self.session.privacy.view_only = false;
        self.privacy_show();
    }

    fn privacy_show(&mut self) {
        self.session.privacy.error = None;
        self.privacy_reload();
    }

    pub(crate) fn privacy_reload(&mut self) {
        self.privacy_ask(None, Purpose::Show);
    }

    pub(crate) fn privacy_change(&mut self, change: Change) {
        self.privacy_ask(Some(change), Purpose::PageChange);
    }

    pub(crate) fn privacy_step_opened(&mut self) {
        self.session.privacy.step = StepUi::default();
        self.privacy_show();
    }

    pub(crate) fn privacy_step_save(&mut self) {
        let answers = self.session.privacy.step_answers();
        self.session.privacy.step.saving = true;
        self.privacy_ask(Some(answers.change()), Purpose::Step(answers));
    }

    pub(crate) fn privacy_step_next(&mut self) {
        let p = &self.session.privacy;
        if p.step.saving || p.reading() {
            return;
        }
        let not_saved = p.step.failure == Some(StepFailure::NotSaved);
        if !(p.step_locked() || not_saved) {
            self.privacy_step_save();
            return;
        }
        let why = if p.view.is_none() {
            "read failed"
        } else if p.off() {
            "telemetry off"
        } else if not_saved {
            "failed"
        } else {
            "view-only"
        };
        log::info!("[onboarding] Privacy step left without a save ({why})");
        if not_saved {
            self.privacy_leave_unsaved();
        }
        self.leave_onboarding_step(StepOutcome::Skipped);
    }

    fn privacy_leave_unsaved(&mut self) {
        let p = &mut self.session.privacy;
        let answers = p.step_answers();
        p.unsaved = Some(answers);
        p.last_choice = p.last_choice.then(answers.change());
        if p.late_save_landed && p.view.as_ref().is_some_and(|view| !p.last_choice.holds_in(view)) {
            self.privacy_send_last_choice();
        }
    }

    pub(crate) fn leave_onboarding_step(&mut self, outcome: StepOutcome) {
        let step = self.first_run.step;
        let name = setup::STEPS[step];
        let request = HttpRequest {
            method: Method::Post,
            path: format!("{ROUTE}/onboarding-step"),
            body: Some(json!({ "step": name, "outcome": outcome })),
            command_id: None,
        };
        self.privacy_send(request, PrivacyFetch::OnboardingStep(name));
        if step + 1 < setup::STEPS.len() {
            self.onboarding_step(step + 1);
        }
    }
}

#[cfg(test)]
#[path = "privacy_tests.rs"]
mod tests;
