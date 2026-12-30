//! The updater's steps on `State`: Off skips the check, the answers move the card, and the
//! menu check hears its answer in a toast.

use model::updater::{Channel, Phase, Step};
use serde_json::json;

use crate::State;

#[test]
fn automatic_checks_default_on_and_the_switch_can_turn_them_off() {
    let mut s = State::default();
    assert!(s.automatic_checks_on(), "a missing value is on");
    s.set_automatic_checks(false);
    assert!(!s.automatic_checks_on());
    assert_eq!(s.settings.get("autoUpdateEnabled"), &json!(false));
    s.updater_auto_check();
    assert_eq!(s.updater.phase, Phase::Idle, "an automatic check does not start while the switch is off");
    s.set_automatic_checks(true);
    assert!(s.automatic_checks_on());
}

#[test]
fn checks_are_skipped_when_the_channel_is_off() {
    let mut s = State::default();
    s.settings_step(model::settings::Event::UpdateSetting(model::updater::CHANNEL_KEY.into(), json!("none")));
    assert_eq!(s.update_channel(), Channel::Off);
    s.updater_check(false);
    assert_eq!(s.updater.phase, Phase::Idle);
}

#[test]
fn a_channel_change_forgets_a_downloaded_build() {
    let mut s = State::default();
    s.updater.phase = Phase::Ready { version: "9.9.9".into() };
    s.updater.found = Some("9.9.9".into());
    s.set_update_channel(Channel::Off);
    assert_eq!(s.update_channel(), Channel::Off);
    assert_eq!(s.updater.phase, Phase::Idle, "Install and restart is gone");
    assert!(s.updater.found.is_none());
}

#[test]
fn an_automatic_check_stays_off_when_the_switch_is_off_during_a_channel_change() {
    let mut s = State::default();
    s.set_automatic_checks(false);
    s.updater.phase = Phase::Available { version: "9.9.9".into() };
    s.set_update_channel(Channel::Off);
    assert_eq!(s.updater.phase, Phase::Idle);
    assert!(!s.automatic_checks_on());
}

#[test]
fn stable_can_be_picked() {
    let mut s = State::default();
    s.set_update_channel(Channel::Stable);
    assert_eq!(s.update_channel(), Channel::Stable);
    assert_eq!(s.settings.get(model::updater::CHANNEL_KEY), &json!("stable"));
    s.set_update_channel(Channel::Off);
    assert_eq!(s.update_channel(), Channel::Off);
}

#[test]
fn check_for_updates_on_the_web_says_the_server_brings_updates() {
    // The web client sets no updater hooks.
    let mut s = State::default();
    let before = s.toasts.visible().len();
    s.updater_check(true);
    assert_eq!(s.updater.phase, Phase::Idle);
    let toasts = s.toasts.visible();
    assert_eq!(toasts.len(), before + 1);
    assert_eq!(toasts.last().unwrap().title, "Updates come with your Troupe server");
}

#[test]
fn a_check_answer_stamps_the_time_and_a_menu_check_toasts() {
    let mut s = State::default();
    s.updater.phase = Phase::Checking;
    s.updater.from_menu = true;
    let before = s.toasts.visible().len();
    s.updater_report(Phase::UpToDate);
    assert!(s.updater.last_checked.is_some());
    assert!(!s.updater.from_menu);
    assert_eq!(s.toasts.visible().len(), before + 1);
    // A quiet start check that finds nothing says nothing.
    s.updater.phase = Phase::Checking;
    s.updater_report(Phase::UpToDate);
    assert_eq!(s.toasts.visible().len(), before + 1);
    // A found update is remembered for Try again, and the update toast (with Download) announces
    // it, not a line that points to Settings (`updater_toast`).
    s.updater.phase = Phase::Checking;
    s.updater_report(Phase::Available { version: "9.9.9".into() });
    assert_eq!(s.toasts.visible().len(), before + 1, "the report itself raises no toast");
    assert_eq!(s.updater.found.as_deref(), Some("9.9.9"));
    s.updater.toasts.reminder_loaded = true;
    s.updater_toast_step(crate::ids::now_ms());
    let toast = s.toasts.visible().last().unwrap();
    // No channel is saved here, which reads as Nightly.
    assert_eq!((toast.title.as_str(), toast.action.as_deref()), ("Nightly update available", Some("Download")));
}

#[test]
fn progress_moves_only_while_downloading() {
    let mut s = State::default();
    s.updater_progress(50);
    assert_eq!(s.updater.phase, Phase::Idle);
    s.updater.phase = Phase::Downloading { version: "9.9.9".into(), percent: 0 };
    s.updater_progress(50);
    assert_eq!(s.updater.phase, Phase::Downloading { version: "9.9.9".into(), percent: 50 });
    s.updater_report(Phase::Failed { step: Step::Download, message: "the download failed".into() });
    s.updater_progress(70);
    assert!(matches!(s.updater.phase, Phase::Failed { .. }));
}

#[test]
fn the_card_reads_the_state_word_for_word() {
    let mut s = State::default();
    s.updater.phase = Phase::Ready { version: "0.6.130".into() };
    let card = crate::updater_view::card_model(&s);
    assert_eq!(card.line, "Version 0.6.130 is downloaded.");
    assert_eq!(card.button.unwrap().label, "Install and restart");
}
