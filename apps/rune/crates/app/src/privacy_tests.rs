//! The consent queue, the onboarding step and the one-time notice, against
//! `telemetry-consent-store.ts`, `PrivacyStep.tsx` and `PrivacyNoticeCard.tsx`.

use std::sync::Arc;

use client::http::{HttpError, Method};
use client::ws::Output;
use model::privacy::{AcquisitionSource, Answers, Change, Choice};
use model::setup::{Decision, PRIVACY_STEP, PROJECT_STEP};
use rune::Runtime;
use serde_json::{Value, json};

use super::{PrivacyFetch, SEEN_SECS, STALLED_SECS, StepFailure};
use crate::State;
use crate::push_tests::MemoryStore;
use crate::tests::{connected, loaded, present, runtime_with, showing_alpha, tap, tap_settled, with_history};

/// A desktop window tall enough for the whole step: a tap below the window's edge misses.
const WHOLE_STEP: (f32, f32) = (1280.0, 1200.0);

fn view(noticed: bool) -> Value {
    json!({
        "install_id": "11111111-2222-4333-8444-555555555555", "anonymous": true, "usage": "undecided", "errors": "undecided",
        "noticed_at_ms": if noticed { json!(1) } else { Value::Null }, "disabled_by": null, "disabled_by_var": null
    })
}

fn failure(code: &str) -> HttpError {
    HttpError::Refused { code: code.into(), message: "no".into(), status: 403 }
}

fn answer(s: &mut State, result: Result<Value, HttpError>) {
    let seq = s.session.privacy.issued;
    s.privacy_fetched(PrivacyFetch::Consent(seq), result);
}

fn redraw(rt: &mut Runtime<State>) {
    rt.update_if(|_, _| true);
    rt.frame(0.05);
    rt.frame(1.0);
}

/// The saves that change something: the empty one before the notice only asks whether this device may save.
fn saves(s: &State) -> Vec<Value> {
    let sent = s.session.privacy.sent.iter().filter(|r| r.path == "/api/telemetry");
    sent.filter_map(|r| r.body.clone()).filter(|body| *body != json!({})).collect()
}

/// Asks for the notice of a host that never showed it, on a device that may save.
fn open_notice(s: &mut State) {
    s.privacy_check_notice();
    answer(s, Ok(view(false)));
    assert!(!s.session.privacy.notice.open, "not before the host admits a save");
    answer(s, Ok(view(false)));
    assert!(s.session.privacy.notice.open);
}

fn steps(s: &State) -> Vec<Value> {
    s.session.privacy.sent.iter().filter(|r| r.path == "/api/telemetry/onboarding-step").filter_map(|r| r.body.clone()).collect()
}

fn on_privacy_step(size: (f32, f32)) -> Runtime<State> {
    let mut s = connected();
    s.first_run.latched = Some(Decision::Show);
    s.onboarding_step(PRIVACY_STEP);
    runtime_with(s, size)
}

#[test]
fn continue_waits_for_the_read_then_saves_the_defaults() {
    let mut rt = on_privacy_step(WHOLE_STEP);
    assert!(present(&rt, "privacy-loading"));
    tap(&mut rt, "onboarding-privacy-continue");
    assert_eq!(rt.state.first_run.step, PRIVACY_STEP, "nothing to save before the host answers");
    assert!(saves(&rt.state).is_empty());

    answer(&mut rt.state, Ok(view(false)));
    redraw(&mut rt);
    assert!(!present(&rt, "privacy-loading"));
    tap(&mut rt, "onboarding-privacy-continue");
    assert_eq!(saves(&rt.state), [json!({ "noticed": true, "usage": "granted", "errors": "denied" })]);
    assert_eq!(rt.state.first_run.step, PRIVACY_STEP, "it goes on once the answers are saved");
    answer(&mut rt.state, Ok(view(true)));
    assert_eq!(rt.state.first_run.step, PROJECT_STEP);
    assert_eq!(steps(&rt.state), [json!({ "step": "privacy", "outcome": "completed" })]);
}

#[test]
fn the_steps_switches_set_what_continue_saves() {
    let mut rt = on_privacy_step((390.0, 844.0));
    answer(&mut rt.state, Ok(view(false)));
    redraw(&mut rt);
    tap(&mut rt, "onboarding-privacy-usage-switch");
    tap(&mut rt, "onboarding-privacy-errors-switch");
    rt.state.privacy_step_next();
    assert_eq!(saves(&rt.state), [json!({ "noticed": true, "usage": "denied", "errors": "granted" })]);
}

fn pick_source(rt: &mut Runtime<State>, option: &str) {
    tap_settled(rt, "heard-from-trigger");
    tap_settled(rt, option);
    assert!(!present(rt, "heard-from-listbox"), "a pick closes the list");
}

#[test]
fn continue_sends_the_picked_source_with_the_usage_grant() {
    let mut rt = on_privacy_step(WHOLE_STEP);
    assert!(!present(&rt, "heard-from-trigger"), "no question before the host answers");
    answer(&mut rt.state, Ok(view(false)));
    redraw(&mut rt);
    pick_source(&mut rt, "option2");
    tap(&mut rt, "onboarding-privacy-continue");
    assert_eq!(saves(&rt.state), [json!({ "noticed": true, "usage": "granted", "errors": "denied", "heard_from": "youtube" })]);
}

#[test]
fn prefer_not_to_say_sends_no_source() {
    let mut rt = on_privacy_step(WHOLE_STEP);
    answer(&mut rt.state, Ok(view(false)));
    redraw(&mut rt);
    pick_source(&mut rt, "option2");
    pick_source(&mut rt, "option7");
    tap(&mut rt, "onboarding-privacy-continue");
    assert_eq!(saves(&rt.state), [json!({ "noticed": true, "usage": "granted", "errors": "denied" })]);
}

#[test]
fn turning_usage_off_hides_the_question_and_drops_the_picked_source() {
    let mut rt = on_privacy_step(WHOLE_STEP);
    answer(&mut rt.state, Ok(view(false)));
    redraw(&mut rt);
    pick_source(&mut rt, "option2");
    tap(&mut rt, "onboarding-privacy-usage-switch");
    redraw(&mut rt);
    assert!(!present(&rt, "heard-from-trigger"));
    tap(&mut rt, "onboarding-privacy-continue");
    assert_eq!(saves(&rt.state), [json!({ "noticed": true, "usage": "denied", "errors": "denied" })]);
}

#[test]
fn an_off_switch_leaves_no_question() {
    let mut rt = on_privacy_step(WHOLE_STEP);
    let mut off = view(false);
    off["disabled_by"] = json!("env");
    off["disabled_by_var"] = json!("DO_NOT_TRACK");
    answer(&mut rt.state, Ok(off));
    redraw(&mut rt);
    assert!(present(&rt, "privacy-off-card"));
    assert!(!present(&rt, "heard-from-trigger"));
}

#[test]
fn a_read_that_never_answers_ends_in_an_error_and_continue_goes_on() {
    let mut rt = on_privacy_step(WHOLE_STEP);
    rt.state.privacy_tick(rt.state.now + STALLED_SECS);
    redraw(&mut rt);
    assert!(present(&rt, "privacy-read-error"));
    tap(&mut rt, "privacy-read-error-retry");
    assert_eq!(rt.state.session.privacy.issued, 2, "Try again reads again");
    tap(&mut rt, "onboarding-privacy-continue");
    assert_eq!(rt.state.first_run.step, PROJECT_STEP);
    assert_eq!(steps(&rt.state), [json!({ "step": "privacy", "outcome": "skipped" })]);
}

#[test]
fn a_failed_save_keeps_the_answers_for_the_notice() {
    let mut rt = on_privacy_step(WHOLE_STEP);
    answer(&mut rt.state, Ok(view(false)));
    redraw(&mut rt);
    tap(&mut rt, "onboarding-privacy-usage-switch");
    tap(&mut rt, "onboarding-privacy-continue");
    answer(&mut rt.state, Err(HttpError::Network("down".into())));
    redraw(&mut rt);
    assert_eq!(rt.state.session.privacy.step.failure, Some(StepFailure::NotSaved));
    assert!(present(&rt, "privacy-save-error"));
    tap(&mut rt, "onboarding-privacy-continue");
    assert_eq!(rt.state.first_run.step, PROJECT_STEP);

    let s = &mut rt.state;
    open_notice(s);
    s.privacy_notice_close("Got it");
    assert_eq!(
        saves(s).last(),
        Some(&json!({ "noticed": true, "usage": "denied", "errors": "denied" })),
        "Got it saves the onboarding answers"
    );
}

#[test]
fn a_view_only_device_goes_on_without_a_save() {
    let mut rt = on_privacy_step(WHOLE_STEP);
    answer(&mut rt.state, Ok(view(false)));
    redraw(&mut rt);
    tap(&mut rt, "onboarding-privacy-continue");
    answer(&mut rt.state, Err(failure("FORBIDDEN")));
    redraw(&mut rt);
    assert!(present(&rt, "privacy-view-only"));
    tap(&mut rt, "onboarding-privacy-continue");
    assert_eq!(rt.state.first_run.step, PROJECT_STEP);
    assert_eq!(saves(&rt.state).len(), 1);
}

fn noticed_workspace(size: (f32, f32)) -> Runtime<State> {
    noticed_workspace_on(&Arc::default(), size)
}

/// The app started on a device that keeps `store`.
fn noticed_workspace_on(store: &Arc<MemoryStore>, size: (f32, f32)) -> Runtime<State> {
    let mut s = loaded();
    s.push.store = store.clone();
    s.first_run.latched = Some(Decision::Skip);
    s.notify.visible = true;
    open_notice(&mut s);
    runtime_with(s, size)
}

#[test]
fn the_notice_records_itself_once_seen_and_stays_until_closed() {
    let mut rt = noticed_workspace((1280.0, 900.0));
    assert!(present(&rt, crate::privacy_notice::KEY));
    rt.state.privacy_tick(10.0);
    rt.state.privacy_tick(10.0 + SEEN_SECS - 0.1);
    assert!(saves(&rt.state).is_empty(), "not seen long enough yet");
    rt.state.privacy_tick(10.0 + SEEN_SECS);
    assert_eq!(saves(&rt.state), [json!({ "noticed": true })]);
    answer(&mut rt.state, Ok(view(true)));
    redraw(&mut rt);
    assert!(present(&rt, "privacy-notice"), "it stays until the user closes it");
    tap(&mut rt, "privacy-notice-got-it");
    assert!(!rt.state.session.privacy.notice.open);
    assert_eq!(saves(&rt.state).len(), 1, "already recorded");
}

#[test]
fn a_notice_in_a_hidden_window_is_not_seen() {
    let mut rt = noticed_workspace((1280.0, 900.0));
    rt.state.privacy_tick(10.0);
    rt.state.notify.visible = false;
    rt.state.privacy_tick(10.0 + SEEN_SECS);
    rt.state.notify.visible = true;
    rt.state.privacy_tick(20.0);
    rt.state.privacy_tick(20.0 + SEEN_SECS - 0.1);
    assert!(saves(&rt.state).is_empty(), "the time starts again when the window shows");
}

#[test]
fn the_notice_sits_above_a_phones_composer() {
    let mut s = showing_alpha();
    for call in [8, 9] {
        s.apply(Output::Reply { call, result: Ok(None) });
    }
    s.install_new_chat("chat-1", "agent-1");
    s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-1".into(), None));
    with_history(&mut s, "chat-1");
    s.first_run.latched = Some(Decision::Skip);
    open_notice(&mut s);
    let mut rt = runtime_with(s, (390.0, 844.0));
    redraw(&mut rt);
    redraw(&mut rt);
    let rect = |key: &str| rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}")).rect;
    let (notice, composer) = (rect("privacy-notice"), rect("composer-chat-chat-1-tray"));
    assert!(notice[1] + notice[3] <= composer[1], "{notice:?} covers {composer:?}");
}

#[test]
fn the_notices_switch_and_link_save_and_open_settings() {
    let mut rt = noticed_workspace((390.0, 844.0));
    tap(&mut rt, "privacy-notice-usage");
    assert_eq!(saves(&rt.state), [json!({ "noticed": true, "usage": "denied" })]);
    answer(&mut rt.state, Err(HttpError::Network("down".into())));
    redraw(&mut rt);
    assert!(present(&rt, "privacy-notice-error"));
    assert!(rt.state.session.privacy.notice_answers().usage, "a failed save puts the switch back");
    tap(&mut rt, "privacy-notice-settings");
    assert_eq!(rt.state.settings_page().id, "privacy");
    assert!(!rt.state.session.privacy.notice.open);
    assert_eq!(saves(&rt.state).len(), 2);
    assert_eq!(saves(&rt.state).last(), Some(&json!({ "noticed": true, "usage": "denied" })), "the link saves the failed press again");
}

/// Long past the notice's 4 s, with every tick drawn.
fn wait_out_the_notice(rt: &mut Runtime<State>) {
    let from = rt.state.now;
    for step in 1..=20_i32 {
        rt.state.privacy_tick(from + f64::from(step));
        redraw(rt);
    }
}

#[test]
fn the_notice_never_records_itself_after_a_switch_off_that_failed() {
    let mut rt = noticed_workspace((1280.0, 900.0));
    tap(&mut rt, "privacy-notice-usage");
    answer(&mut rt.state, Err(HttpError::Network("down".into())));
    wait_out_the_notice(&mut rt);
    assert_eq!(saves(&rt.state), [json!({ "noticed": true, "usage": "denied" })]);
    assert!(present(&rt, "privacy-notice-error"));
}

#[test]
fn the_notice_never_records_itself_after_a_switch_off_that_stalled() {
    let mut rt = noticed_workspace((1280.0, 900.0));
    tap(&mut rt, "privacy-notice-usage");
    rt.state.privacy_tick(rt.state.now + STALLED_SECS);
    wait_out_the_notice(&mut rt);
    assert_eq!(saves(&rt.state), [json!({ "noticed": true, "usage": "denied" })]);
    assert!(present(&rt, "privacy-notice-error"));
}

#[test]
fn got_it_saves_a_switch_off_that_failed() {
    let mut rt = noticed_workspace((1280.0, 900.0));
    tap(&mut rt, "privacy-notice-usage");
    answer(&mut rt.state, Err(HttpError::Network("down".into())));
    redraw(&mut rt);
    tap(&mut rt, "privacy-notice-got-it");
    assert_eq!(saves(&rt.state).len(), 2);
    assert_eq!(saves(&rt.state).last(), Some(&json!({ "noticed": true, "usage": "denied" })));
}

#[test]
fn closing_the_notice_does_not_send_a_switch_on_that_failed_again() {
    for reason in ["Got it", "Privacy settings"] {
        let mut rt = noticed_workspace((1280.0, 900.0));
        rt.state.session.privacy.unsaved = Some(Answers::ALL_OFF);
        rt.state.privacy_notice_toggle();
        answer(&mut rt.state, Err(HttpError::Network("down".into())));
        assert!(!rt.state.session.privacy.notice_answers().usage, "the switch is back off");
        rt.state.privacy_notice_close(reason);
        assert_eq!(
            saves(&rt.state),
            [json!({ "noticed": true, "usage": "granted" }), json!({ "noticed": true, "usage": "denied", "errors": "denied" })]
        );
    }
}

#[test]
fn a_restarted_app_does_not_record_the_notice_after_a_switch_off_that_failed() {
    for hangs in [false, true] {
        let store = Arc::default();
        let mut rt = noticed_workspace_on(&store, (1280.0, 900.0));
        tap(&mut rt, "privacy-notice-usage");
        if !hangs {
            answer(&mut rt.state, Err(HttpError::Network("down".into())));
        }

        let mut rt = noticed_workspace_on(&store, (1280.0, 900.0));
        wait_out_the_notice(&mut rt);
        assert!(saves(&rt.state).is_empty(), "hangs={hangs}");
        assert!(present(&rt, "privacy-notice-error"));
        tap(&mut rt, "privacy-notice-got-it");
        assert_eq!(saves(&rt.state), [json!({ "noticed": true, "usage": "denied" })]);

        answer(&mut rt.state, Ok(answered_view("denied")));
        let rt = noticed_workspace_on(&store, (1280.0, 900.0));
        assert!(!present(&rt, "privacy-notice-error"), "the host took the refusal");
    }
}

#[test]
fn a_change_that_records_the_notice_takes_an_unsaved_no_along() {
    let mut rt = noticed_workspace((1280.0, 900.0));
    let errors = Change { noticed: Some(true), errors: Some(Choice::Denied), ..Default::default() };
    rt.state.privacy_notice_toggle();
    answer(&mut rt.state, Err(HttpError::Network("down".into())));
    rt.state.privacy_change(errors);
    assert_eq!(saves(&rt.state).last(), Some(&json!({ "noticed": true, "usage": "denied", "errors": "denied" })));
    answer(&mut rt.state, Ok(answered_view("denied")));
    rt.state.privacy_change(errors);
    assert_eq!(saves(&rt.state).last(), Some(&json!({ "noticed": true, "errors": "denied" })));
}

#[test]
fn a_notice_record_that_lands_after_a_switch_off_that_failed_is_refused() {
    let mut rt = noticed_workspace((1280.0, 900.0));
    rt.state.privacy_tick(10.0);
    rt.state.privacy_tick(10.0 + SEEN_SECS);
    let record = rt.state.session.privacy.issued;
    rt.state.privacy_tick(rt.state.now + STALLED_SECS);
    rt.state.privacy_notice_toggle();
    answer(&mut rt.state, Err(HttpError::Network("down".into())));

    rt.state.privacy_fetched(PrivacyFetch::Consent(record), Ok(view(true)));
    assert_eq!(
        saves(&rt.state),
        [json!({ "noticed": true }), json!({ "noticed": true, "usage": "denied" }), json!({ "usage": "denied" })]
    );
}

#[test]
fn the_notice_takes_a_switch_off_that_failed_in_settings_along_when_storage_is_blocked() {
    let store: Arc<MemoryStore> = Arc::default();
    store.set_fail_writes(true);
    let mut rt = noticed_workspace_on(&store, (1280.0, 900.0));
    let off = Change { noticed: Some(true), usage: Some(Choice::Denied), ..Default::default() };
    rt.state.privacy_change(off);
    answer(&mut rt.state, Err(HttpError::Network("down".into())));
    rt.state.privacy_tick(10.0);
    rt.state.privacy_tick(10.0 + SEEN_SECS);
    let denied = json!({ "noticed": true, "usage": "denied" });
    assert_eq!(saves(&rt.state), [denied.clone(), denied]);
}

#[test]
fn a_switch_press_on_the_notice_saves_no_error_reports_answer_from_onboarding() {
    for (usage, saved) in [(true, "denied"), (false, "granted")] {
        let mut rt = noticed_workspace((1280.0, 900.0));
        rt.state.session.privacy.unsaved = Some(Answers { usage, errors: true });
        rt.state.privacy_notice_toggle();
        assert_eq!(saves(&rt.state), [json!({ "noticed": true, "usage": saved })]);
    }
}

#[test]
fn a_host_that_was_told_shows_no_notice() {
    let mut s = connected();
    s.first_run.latched = Some(Decision::Skip);
    s.privacy_check_notice();
    answer(&mut s, Ok(view(true)));
    assert!(!s.session.privacy.notice.open);
    s.privacy_check_notice();
    let mut off = view(false);
    off["disabled_by"] = json!("env");
    answer(&mut s, Ok(off));
    assert!(!s.session.privacy.notice.open, "an off switch makes it moot");
}

#[test]
fn a_device_that_may_only_view_gets_no_notice() {
    let mut s = connected();
    s.first_run.latched = Some(Decision::Skip);
    s.privacy_check_notice();
    answer(&mut s, Ok(view(false)));
    assert_eq!(s.session.privacy.sent.last().and_then(|r| r.body.clone()), Some(json!({})), "an empty save asks first");
    answer(&mut s, Err(failure("FORBIDDEN")));
    assert!(!s.session.privacy.notice.open);
    assert!(saves(&s).is_empty());
}

fn answered_view(usage: &str) -> Value {
    let mut view = view(true);
    view["usage"] = json!(usage);
    view["errors"] = json!("denied");
    view
}

/// Continue stalls with usage on, then the user turns usage off. Returns the stalled save's number.
fn stalled_with_usage_then_off(rt: &mut Runtime<State>) -> u64 {
    answer(&mut rt.state, Ok(view(false)));
    redraw(rt);
    tap(rt, "onboarding-privacy-continue");
    let stalled = rt.state.session.privacy.issued;
    rt.state.privacy_tick(rt.state.now + STALLED_SECS);
    redraw(rt);
    tap(rt, "onboarding-privacy-usage-switch");
    stalled
}

#[test]
fn turning_usage_off_wins_over_a_stalled_save_that_lands_after_the_step() {
    let mut rt = on_privacy_step(WHOLE_STEP);
    let stalled = stalled_with_usage_then_off(&mut rt);
    tap(&mut rt, "onboarding-privacy-continue");
    assert_eq!(rt.state.first_run.step, PROJECT_STEP);
    assert_eq!(saves(&rt.state).len(), 1, "it went on without a save");

    rt.state.privacy_fetched(PrivacyFetch::Consent(stalled), Ok(answered_view("granted")));
    assert_eq!(saves(&rt.state).last(), Some(&json!({ "usage": "denied" })));
    answer(&mut rt.state, Ok(answered_view("denied")));
    assert_eq!(saves(&rt.state).len(), 2, "once is enough");
}

#[test]
fn turning_usage_off_wins_over_a_stalled_save_that_lands_on_the_step() {
    let mut rt = on_privacy_step(WHOLE_STEP);
    let stalled = stalled_with_usage_then_off(&mut rt);
    rt.state.privacy_fetched(PrivacyFetch::Consent(stalled), Ok(answered_view("granted")));
    assert_eq!(saves(&rt.state).len(), 1, "the switch is not an answer until the user goes on");
    answer(&mut rt.state, Ok(answered_view("granted")));
    redraw(&mut rt);
    tap(&mut rt, "onboarding-privacy-continue");
    assert_eq!(saves(&rt.state).last(), Some(&json!({ "usage": "denied" })));
}

#[test]
fn a_newer_save_wins_over_a_stalled_one_that_lands_after_it() {
    let mut s = connected();
    let usage = |usage| Change { usage: Some(usage), ..Default::default() };
    s.privacy_change(usage(Choice::Granted));
    let stalled = s.session.privacy.issued;
    s.privacy_tick(s.now + STALLED_SECS);
    s.privacy_change(usage(Choice::Denied));
    answer(&mut s, Ok(answered_view("denied")));
    s.privacy_fetched(PrivacyFetch::Consent(stalled), Ok(answered_view("granted")));
    answer(&mut s, Ok(answered_view("granted")));
    assert_eq!(saves(&s).len(), 3);
    assert_eq!(saves(&s).last(), Some(&json!({ "usage": "denied" })));
}

#[test]
fn a_late_id_reset_does_not_turn_usage_back_on_after_another_device_turned_it_off() {
    let mut s = connected();
    let grant = Change { usage: Some(Choice::Granted), noticed: Some(true), ..Default::default() };
    s.privacy_change(grant);
    answer(&mut s, Ok(answered_view("granted")));
    s.privacy_page_opened();
    answer(&mut s, Ok(answered_view("denied")));

    s.privacy_change(Change { reset_install_id: Some(true), ..Default::default() });
    let reset = s.session.privacy.issued;
    s.privacy_tick(s.now + STALLED_SECS);
    s.privacy_fetched(PrivacyFetch::Consent(reset), Ok(answered_view("denied")));
    assert_eq!(saves(&s), [json!({ "noticed": true, "usage": "granted" }), json!({ "reset_install_id": true })]);
}

#[test]
fn a_late_save_does_not_repeat_a_grant_that_failed() {
    let mut s = connected();
    s.privacy_page_opened();
    answer(&mut s, Ok(answered_view("denied")));
    s.privacy_change(Change { usage: Some(Choice::Granted), ..Default::default() });
    answer(&mut s, Err(HttpError::Network("down".into())));

    s.privacy_change(Change { anonymous: Some(false), ..Default::default() });
    let stalled = s.session.privacy.issued;
    s.privacy_tick(s.now + STALLED_SECS);
    s.privacy_fetched(PrivacyFetch::Consent(stalled), Ok(answered_view("denied")));
    assert_eq!(saves(&s), [json!({ "usage": "granted" }), json!({ "anonymous": false })]);
}

#[test]
fn a_late_grant_is_refused_again_after_another_device_refused_it() {
    let mut s = connected();
    s.privacy_page_opened();
    answer(&mut s, Ok(answered_view("granted")));
    s.privacy_change(Change { usage: Some(Choice::Granted), errors: Some(Choice::Granted), ..Default::default() });
    let stalled = s.session.privacy.issued;
    s.privacy_tick(s.now + STALLED_SECS);
    s.privacy_page_opened();
    answer(&mut s, Ok(answered_view("denied")));

    s.privacy_fetched(PrivacyFetch::Consent(stalled), Ok(answered_view("granted")));
    answer(&mut s, Ok(answered_view("granted")));
    assert_eq!(saves(&s), [json!({ "usage": "granted", "errors": "granted" }), json!({ "usage": "denied" })]);
}

#[test]
fn a_late_grant_is_refused_again_without_its_acquisition_answer_or_its_id_reset() {
    let mut s = connected();
    s.privacy_change(Change {
        usage: Some(Choice::Granted),
        heard_from: Some(AcquisitionSource::Friend),
        reset_install_id: Some(true),
        ..Default::default()
    });
    let stalled = s.session.privacy.issued;
    s.privacy_tick(s.now + STALLED_SECS);
    s.privacy_change(Change { usage: Some(Choice::Denied), ..Default::default() });
    answer(&mut s, Ok(answered_view("denied")));
    s.privacy_fetched(PrivacyFetch::Consent(stalled), Ok(answered_view("granted")));
    answer(&mut s, Ok(answered_view("granted")));
    assert_eq!(saves(&s).len(), 3);
    assert_eq!(saves(&s).last(), Some(&json!({ "usage": "denied" })));
}

#[test]
fn a_late_grant_is_refused_again_when_the_newer_refusal_failed_and_only_that() {
    let mut s = connected();
    s.privacy_change(Change { usage: Some(Choice::Granted), errors: Some(Choice::Granted), ..Default::default() });
    let stalled = s.session.privacy.issued;
    s.privacy_change(Change { usage: Some(Choice::Denied), ..Default::default() });
    s.privacy_tick(s.now + STALLED_SECS);
    answer(&mut s, Err(HttpError::Network("down".into())));
    s.privacy_fetched(PrivacyFetch::Consent(stalled), Ok(answered_view("granted")));
    assert_eq!(saves(&s).len(), 3);
    assert_eq!(saves(&s).last(), Some(&json!({ "usage": "denied" })));
}

#[test]
fn a_late_grant_whose_reply_was_lost_is_refused_again() {
    let mut s = connected();
    let usage = |usage| Change { usage: Some(usage), ..Default::default() };
    s.privacy_change(usage(Choice::Granted));
    let stalled = s.session.privacy.issued;
    s.privacy_tick(s.now + STALLED_SECS);
    s.privacy_change(usage(Choice::Denied));
    answer(&mut s, Ok(answered_view("denied")));
    s.privacy_fetched(PrivacyFetch::Consent(stalled), Err(HttpError::Network("lost".into())));
    assert_eq!(saves(&s), [json!({ "usage": "granted" }), json!({ "usage": "denied" }), json!({ "usage": "denied" })]);
}

#[test]
fn a_late_refusal_stands_because_a_grant_is_never_sent_again() {
    let mut s = connected();
    let usage = |usage| Change { usage: Some(usage), ..Default::default() };
    s.privacy_change(usage(Choice::Denied));
    let stalled = s.session.privacy.issued;
    s.privacy_tick(s.now + STALLED_SECS);
    s.privacy_change(usage(Choice::Granted));
    answer(&mut s, Ok(answered_view("granted")));
    s.privacy_fetched(PrivacyFetch::Consent(stalled), Ok(answered_view("denied")));
    answer(&mut s, Ok(answered_view("denied")));
    assert_eq!(saves(&s), [json!({ "usage": "denied" }), json!({ "usage": "granted" })]);
    assert!(s.session.privacy.view.as_ref().is_some_and(|v| v.usage == Choice::Denied));
}

fn counted(usage: &str, count: u64) -> Value {
    let mut view = answered_view(usage);
    view["consent_count"] = json!(count);
    view
}

/// Settings read a host that counts consent changes, with usage on at count 4.
fn on_a_counting_host() -> State {
    let mut s = connected();
    s.privacy_page_opened();
    answer(&mut s, Ok(counted("granted", 4)));
    s
}

fn usage(choice: Choice) -> Change {
    Change { usage: Some(choice), ..Default::default() }
}

#[test]
fn the_consent_count_goes_with_a_grant_and_never_with_a_refusal() {
    let mut s = on_a_counting_host();
    s.privacy_change(usage(Choice::Denied));
    answer(&mut s, Ok(counted("denied", 5)));
    s.privacy_change(usage(Choice::Granted));
    assert_eq!(saves(&s), [json!({ "usage": "denied" }), json!({ "usage": "granted", "consent_count": 5 })]);
}

#[test]
fn an_ignored_grant_keeps_the_step_open_and_try_again_sends_the_source_again() {
    let mut rt = on_privacy_step(WHOLE_STEP);
    answer(&mut rt.state, Ok(counted("undecided", 0)));
    redraw(&mut rt);
    pick_source(&mut rt, "option2");
    tap(&mut rt, "onboarding-privacy-usage-switch");
    redraw(&mut rt);
    tap(&mut rt, "onboarding-privacy-continue");
    answer(&mut rt.state, Err(HttpError::Network("the reply was lost".into())));
    redraw(&mut rt);

    tap(&mut rt, "onboarding-privacy-usage-switch");
    let sent = |count: u64| json!({ "noticed": true, "usage": "granted", "errors": "denied", "consent_count": count, "heard_from": "youtube" });
    rt.state.privacy_step_save();
    assert_eq!(saves(&rt.state).last(), Some(&sent(0)));
    answer(&mut rt.state, Ok(counted("denied", 2)));
    redraw(&mut rt);
    assert_eq!(rt.state.first_run.step, PRIVACY_STEP, "the host ignored the grant");
    assert!(present(&rt, "privacy-save-error"));

    rt.state.privacy_step_save();
    assert_eq!(saves(&rt.state).last(), Some(&sent(2)));
    answer(&mut rt.state, Ok(counted("granted", 3)));
    assert_eq!(rt.state.first_run.step, PROJECT_STEP);
    assert_eq!(steps(&rt.state), [json!({ "step": "privacy", "outcome": "completed" })]);
}

#[test]
fn a_refusal_read_while_a_grant_waits_does_not_move_its_count() {
    let mut s = on_a_counting_host();
    s.privacy_page_opened();
    s.privacy_change(usage(Choice::Granted));
    answer(&mut s, Ok(counted("denied", 5)));
    assert_eq!(saves(&s), [json!({ "usage": "granted", "consent_count": 4 })]);
}

#[test]
fn this_clients_own_refusal_moves_the_count_of_the_grant_behind_it() {
    for (after_the_refusal, sent) in [(5, 5), (6, 4)] {
        let mut s = on_a_counting_host();
        s.privacy_change(usage(Choice::Denied));
        s.privacy_change(usage(Choice::Granted));
        answer(&mut s, Ok(counted("denied", after_the_refusal)));
        assert_eq!(
            saves(&s).last(),
            Some(&json!({ "usage": "granted", "consent_count": sent })),
            "a count of 6 means another device answered in between"
        );
    }
}

#[test]
fn the_host_is_read_again_after_a_late_save_but_not_after_a_late_failure_or_read() {
    let stalled = |change: Option<Change>| {
        let mut s = connected();
        match change {
            Some(change) => s.privacy_change(change),
            None => s.privacy_page_opened(),
        }
        s.privacy_tick(s.now + STALLED_SECS);
        s
    };
    let grant = Some(usage(Choice::Granted));

    let mut s = stalled(grant);
    s.privacy_fetched(PrivacyFetch::Consent(1), Ok(answered_view("granted")));
    assert_eq!(s.session.privacy.sent.len(), 2);
    assert_eq!(s.session.privacy.sent[1].method, Method::Get);

    let mut s = stalled(grant);
    s.privacy_fetched(PrivacyFetch::Consent(1), Err(HttpError::Network("lost".into())));
    assert_eq!(s.session.privacy.sent.len(), 1);

    let mut s = stalled(None);
    s.privacy_fetched(PrivacyFetch::Consent(1), Ok(answered_view("granted")));
    assert_eq!(s.session.privacy.sent.len(), 1);
}

#[test]
fn a_notice_seen_without_a_press_saves_no_grant_from_onboarding() {
    let mut rt = noticed_workspace((1280.0, 900.0));
    rt.state.session.privacy.unsaved = Some(Answers { usage: false, errors: true });
    rt.state.privacy_tick(10.0);
    rt.state.privacy_tick(10.0 + SEEN_SECS);
    assert_eq!(saves(&rt.state), [json!({ "noticed": true, "usage": "denied" })]);
}

fn bottom(rt: &Runtime<State>, key: &str) -> f32 {
    let rect = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}")).rect;
    rect[1] + rect[3]
}

#[test]
fn continue_can_be_reached_in_a_laptop_window() {
    let (width, window) = (1440.0, 900.0);
    let mut rt = on_privacy_step((width, window));
    answer(&mut rt.state, Ok(view(false)));
    redraw(&mut rt);
    if bottom(&rt, "onboarding-privacy-continue") > window {
        // A negative delta scrolls the content up.
        rt.wheel(width / 2.0, window / 2.0, -2000.0);
        rt.settle_all();
        redraw(&mut rt);
    }
    let at = bottom(&rt, "onboarding-privacy-continue");
    assert!(at <= window, "Continue ends at {at}, below the window");
    tap(&mut rt, "onboarding-privacy-continue");
    assert_eq!(saves(&rt.state).len(), 1);
}

fn height(rt: &Runtime<State>, key: &str) -> f32 {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}")).rect[3]
}

#[test]
fn a_phone_gets_44_px_targets_on_the_step() {
    let mut rt = on_privacy_step((390.0, 844.0));
    rt.state.privacy_tick(rt.state.now + STALLED_SECS);
    redraw(&mut rt);
    for key in ["privacy-read-error-retry", "privacy-docs", "onboarding-privacy-continue"] {
        assert!(height(&rt, key) >= 44.0, "{key}: {}", height(&rt, key));
    }
    rt.state.privacy_reload();
    answer(&mut rt.state, Ok(view(false)));
    redraw(&mut rt);
    assert!(height(&rt, "heard-from-trigger") >= 44.0);
    rt.state.privacy_step_save();
    answer(&mut rt.state, Err(HttpError::Network("down".into())));
    redraw(&mut rt);
    assert!(height(&rt, "privacy-save-error-retry") >= 44.0);
}

#[test]
fn requests_go_one_at_a_time_and_a_late_answer_is_read_again() {
    let mut s = connected();
    s.privacy_page_opened();
    s.privacy_change(Change { anonymous: Some(false), ..Default::default() });
    assert_eq!(s.session.privacy.sent.len(), 1, "the change waits for the read");
    s.privacy_tick(s.now + STALLED_SECS);
    assert_eq!(s.session.privacy.sent.len(), 2, "a hung read lets the change go");
    s.privacy_fetched(PrivacyFetch::Consent(2), Ok(view(true)));
    s.privacy_fetched(PrivacyFetch::Consent(1), Ok(view(false)));
    assert!(s.session.privacy.view.as_ref().is_some_and(|v| v.noticed_at_ms.is_some()), "the late answer does not replace the newer one");
    assert_eq!(s.session.privacy.sent.len(), 3, "the host is asked once more");
    assert_eq!(s.session.privacy.error, None, "the change went through");
}
