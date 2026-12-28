//! The host's telemetry consent as every consent surface shares it (`telemetry-consent-store.ts`):
//! Settings → Privacy (`settings_privacy`), the onboarding step (`first_run_privacy`) and the
//! one-time notice (`privacy_notice`) read one view and write through one queue, so a change
//! from any of them shows on the others. It lives with the computer's session, because consent
//! belongs to the host.

use std::cell::Cell;
use std::collections::VecDeque;

use client::http::{HttpError, HttpRequest, Method};
use model::privacy::{ACQUISITION_OPTIONS, AcquisitionSource, Answers, Change, Choice, Field, Known, LastWords, ROUTE, StepOutcome, UNSAVED_REFUSAL_KEY, View};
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
    /// The answers a stalled save granted over a newer refusal, refused again.
    RefuseAgain,
    PageChange,
    Step(Answers),
    RecordNotice { with_usage: bool },
}

#[derive(Clone, Debug, PartialEq)]
struct Asked {
    at: u64,
    change: Option<Change>,
    acted_on: Known,
    purpose: Purpose,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Out {
    seq: u64,
    /// When it was asked for: it may have waited behind other requests.
    asked: u64,
    sent_at: f64,
    change: Option<Change>,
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
    /// The option picked in [`ACQUISITION_OPTIONS`].
    pub heard_from: Option<usize>,
    pub heard_from_open: bool,
    pub saving: bool,
    pub failure: Option<StepFailure>,
}

/// `PrivacyNoticeCard`'s state.
#[derive(Clone, Debug, Default)]
pub struct NoticeUi {
    pub asked_host: bool,
    pub open: bool,
    pub saving: Option<Answers>,
    /// The usage switch's last press. After one, the notice never records itself.
    pressed: Option<bool>,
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
    asks: u64,
    last_words: LastWords,
    /// See [`Known::elsewhere`].
    elsewhere: u64,
    /// Requests that gave up waiting. Their answers may still come.
    stalled: Vec<Out>,
    /// Fields that a save granted after its stall and no save has set since.
    late_grants: Vec<Field>,
    /// An unsaved No that this device's storage did not take. It lasts until the app closes.
    refusal_in_memory: bool,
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

    /// The question shows, and its answer is sent, only while usage stats may be sent.
    #[must_use]
    pub fn asks_acquisition(&self) -> bool {
        !self.step_locked() && self.step_answers().usage
    }

    fn step_acquisition(&self) -> Option<AcquisitionSource> {
        self.step.heard_from.filter(|_| self.asks_acquisition()).and_then(|picked| ACQUISITION_OPTIONS[picked].0)
    }

    /// Notes a save that reached the host. Returns what a late one granted over a newer refusal.
    fn saved(&mut self, change: &Change, asked: u64, late: bool) -> Vec<Field> {
        self.late_grants.retain(|field| change.refuses(*field).is_none());
        if !late {
            return Vec::new();
        }
        let granted: Vec<Field> = Field::ALL.into_iter().filter(|field| change.starts(*field)).collect();
        self.late_grants.extend(&granted);
        granted.into_iter().filter(|field| self.last_words.refused_after(asked, *field)).collect()
    }

    fn known(&self) -> Known {
        Known { count: self.view.as_ref().and_then(|v| v.consent_count), elsewhere: self.elsewhere }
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

    fn usage_refusal_key(&self) -> String {
        crate::push_storage::host_key(UNSAVED_REFUSAL_KEY, Some(&self.host_switcher.active_host_id))
    }

    /// `unsavedUsageRefusal`: the user's last usage answer was No and the host has not
    /// confirmed it. Kept on this device, so it survives a restart.
    fn usage_refusal_unsaved(&self) -> bool {
        self.session.privacy.refusal_in_memory || self.push.store.get_item(&self.usage_refusal_key()).is_some()
    }

    fn keep_usage_refusal(&mut self, keep: bool) {
        if keep == self.usage_refusal_unsaved() {
            return;
        }
        let key = self.usage_refusal_key();
        let written = if keep { self.push.store.set_item(&key, "1") } else { self.push.store.remove_item(&key) };
        if let Err(e) = written {
            log::warn!("[privacy-notice] could not note the unsaved usage answer on this device: {e}");
        }
        self.session.privacy.refusal_in_memory = keep && self.push.store.get_item(&key).is_none();
    }

    fn remember_usage_answer(&mut self, change: &Change) {
        if let Some(refused) = change.refuses(Field::Usage) {
            self.keep_usage_refusal(refused);
        }
    }

    /// Recording the notice alone starts sharing by default, so it takes an unsaved No along.
    fn with_unsaved_refusal(&self, change: Change) -> Change {
        let records_notice = change.noticed == Some(true) && !self.session.privacy.noticed();
        if records_notice && change.usage.is_none() && self.usage_refusal_unsaved() {
            return Change { usage: Some(Choice::Denied), ..change };
        }
        change
    }

    /// After a restart the notice stands where a switch-off that failed left it.
    fn restore_failed_refusal(&mut self) {
        let p = &self.session.privacy;
        let onboarding_says_no = p.unsaved_pending().is_some_and(|answers| !answers.usage);
        if p.notice.pressed.is_some() || onboarding_says_no || !self.usage_refusal_unsaved() {
            return;
        }
        log::info!("[privacy-notice] reopened with a switch-off that was not saved");
        let notice = &mut self.session.privacy.notice;
        notice.pressed = Some(false);
        notice.not_saved = true;
    }

    fn privacy_ask(&mut self, change: Option<Change>, purpose: Purpose) {
        let change = change.map(|change| self.with_unsaved_refusal(change));
        if let Some(change) = &change {
            self.remember_usage_answer(change);
        }
        let p = &mut self.session.privacy;
        p.asks += 1;
        let at = p.asks;
        if let Some(change) = &change {
            p.last_words.hear_change(at, change);
        }
        let acted_on = p.known();
        p.waiting.push_back(Asked { at, change, acted_on, purpose });
        self.privacy_send_next();
    }

    fn privacy_send_next(&mut self) {
        let now = self.now;
        let p = &mut self.session.privacy;
        if p.out.is_some() {
            return;
        }
        let Some(Asked { at, change, acted_on, purpose }) = p.waiting.pop_front() else { return };
        p.issued += 1;
        let seq = p.issued;
        p.out = Some(Out { seq, asked: at, sent_at: now, change, purpose });
        let request = match change {
            None => HttpRequest::get(ROUTE),
            Some(change) => HttpRequest {
                method: Method::Put,
                path: ROUTE.into(),
                body: Some(json!(change.with_count(acted_on, p.known()))),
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
        let late = p.stalled.iter().position(|out| out.seq == seq).map(|i| p.stalled.remove(i));
        let mut again = false;
        let mut refusal_saved = false;
        let mut stale_grant = false;
        let mut undone = Vec::new();
        let outcome = reply.map(|view| {
            let Some(request) = answered.or(late) else { return };
            stale_grant = request.change.is_some_and(|change| change.ignored_in(&view));
            if seq > p.applied {
                p.applied = seq;
                p.elsewhere += u64::from(view.moved_elsewhere(p.view.as_ref(), request.change.as_ref()));
                p.last_words.hear_view(request.asked, p.view.as_ref(), &view);
                p.view = Some(view);
            } else {
                again = true;
            }
            if let Some(change) = request.change {
                // Replies to late saves can cross, so the newest one may carry an older state. A
                // late read is not repeated: a slow host would be read forever.
                again |= late.is_some();
                refusal_saved = change.refuses(Field::Usage) == Some(true) && !p.last_words.heard_after(request.asked, Field::Usage);
                undone = p.saved(&change, request.asked, late.is_some());
            }
        });
        // A late save may have landed although its reply was lost.
        if outcome.is_err()
            && let Some(Out { asked, change: Some(change), .. }) = late
        {
            undone = p.saved(&change, asked, true);
        }
        let outcome = if stale_grant {
            Err(Failure::new("TELEMETRY_STALE_GRANT", "The host kept a refusal newer than this answer."))
        } else {
            outcome
        };
        if answered.is_some() {
            p.out = None;
        }
        if refusal_saved {
            self.keep_usage_refusal(false);
        }
        if let Some(out) = answered {
            self.privacy_settled(out.purpose, outcome.map_err(|failure| failure.code));
        }
        self.privacy_refuse_again(&undone);
        if again {
            self.privacy_ask(None, Purpose::Resync);
        }
        self.privacy_send_next();
    }

    /// Never sends a grant again: that could undo a refusal this client has not seen.
    fn privacy_refuse_again(&mut self, fields: &[Field]) {
        if !fields.is_empty() {
            self.privacy_ask(Some(Change::refusing(fields)), Purpose::RefuseAgain);
        }
    }

    fn privacy_settled(&mut self, purpose: Purpose, outcome: Result<(), String>) {
        if let Err(code) = &outcome {
            log::warn!("[telemetry-api] consent request ({purpose:?}) failed: code={code}");
        }
        let p = &mut self.session.privacy;
        let needs_notice = p.view.as_ref().is_some_and(View::needs_notice);
        match purpose {
            Purpose::Resync | Purpose::RefuseAgain => {}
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
                    self.restore_failed_refusal();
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
            self.session.privacy.stalled.push(out);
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
        if !p.notice.open || p.notice.seen_recorded || p.notice.pressed.is_some() || p.noticed() {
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
        p.notice.not_saved = false;
        let change = p.unsaved_pending().map_or(Change { noticed: Some(true), ..Change::default() }, Answers::refusals);
        self.privacy_ask(Some(change), Purpose::RecordNotice { with_usage: false });
        None
    }

    /// `with_usage` saves the usage answer alone: a press on its switch answers nothing about
    /// error reports.
    fn privacy_record(&mut self, answers: Answers, with_usage: bool) {
        let p = &mut self.session.privacy;
        let change = if !with_usage && p.unsaved_pending().is_some() {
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
        p.notice.pressed = Some(next.usage);
        self.privacy_record(next, true);
    }

    pub(crate) fn privacy_notice_close(&mut self, reason: &str) {
        let p = &self.session.privacy;
        let noticed = p.noticed();
        // A switch-on that failed is not sent again: the switch shows Off by now.
        let pressed = p.notice.pressed.filter(|usage| !noticed && (!*usage || p.notice.saving.is_some()));
        let shown = p.notice_answers();
        let answers = Answers { usage: pressed.unwrap_or(shown.usage), ..shown };
        if !noticed {
            self.privacy_record(answers, pressed.is_some());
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
        let p = &mut self.session.privacy;
        let answers = p.step_answers();
        let change = Change { heard_from: p.step_acquisition(), ..answers.change() };
        p.step.saving = true;
        self.privacy_ask(Some(change), Purpose::Step(answers));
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
        let change = answers.change();
        p.asks += 1;
        p.last_words.hear_change(p.asks, &change);
        let undone: Vec<Field> = p.late_grants.iter().copied().filter(|field| change.refuses(*field) == Some(true)).collect();
        self.remember_usage_answer(&change);
        self.privacy_refuse_again(&undone);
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
