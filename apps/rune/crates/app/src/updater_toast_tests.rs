//! The update toasts: the available toast with Download and Remind me tomorrow, once per
//! version and held back by a reminder; the progress toast updated in place; the ready toast
//! and its confirm; and the failures the toast's own actions report.

use model::updater::{Phase, Step};
use model::updater_toast::REMINDER_MS;
use ui::overlay::ToastKind;

use crate::State;
use crate::tests::{runtime_with, tap};
use crate::updater_toast::INSTALL_CONFIRM;

fn available(s: &mut State, version: &str) {
    s.updater.phase = Phase::Available { version: version.into() };
}

/// The state with the reminder already read (nothing was ever set).
fn state() -> State {
    let mut s = State::default();
    // A missing channel reads as Nightly; these tests are about Stable unless they say so.
    s.settings_step(model::settings::Event::UpdateSetting(model::updater::CHANNEL_KEY.into(), serde_json::json!("stable")));
    s.updater.toasts.reminder_loaded = true;
    s
}

fn last(s: &State) -> ui::overlay::toast::Toast {
    s.toasts.visible().last().cloned().expect("a toast")
}

#[test]
fn an_available_update_raises_a_toast_with_download_and_remind_me_tomorrow() {
    let mut s = state();
    available(&mut s, "0.7.1");
    assert!(s.updater_toast_step(1.0e12));
    let toast = last(&s);
    assert_eq!(toast.kind, ToastKind::Success);
    assert_eq!(toast.title, "Update available");
    assert_eq!(toast.description.as_deref(), Some("Version 0.7.1 is ready to download."));
    assert_eq!(toast.action.as_deref(), Some("Download"));
    assert_eq!(toast.cancel.as_deref(), Some("Remind me tomorrow"));
    assert_eq!(toast.duration, 30.0, "it stays 30 seconds");
}

#[test]
fn nightly_names_itself() {
    let mut s = state();
    s.settings_step(model::settings::Event::UpdateSetting(model::updater::CHANNEL_KEY.into(), serde_json::json!("nightly")));
    available(&mut s, "0.7.1-nightly.4");
    s.updater_toast_step(1.0e12);
    assert_eq!(last(&s).title, "Nightly update available");
}

#[test]
fn the_toast_shows_once_per_version_and_again_for_a_newer_one() {
    let mut s = state();
    available(&mut s, "0.7.1");
    s.updater_toast_step(1.0e12);
    let shown = s.toasts.visible().len();
    assert!(!s.updater_toast_step(1.0e12 + 1000.0), "nothing changes on the next poll");
    assert_eq!(s.toasts.visible().len(), shown);
    // A re-check that finds the same version does not raise it again, even once it is gone.
    let id = last(&s).id;
    s.toasts.dismiss(id);
    s.updater.toasts.available = None;
    s.updater.phase = Phase::Checking;
    s.updater_toast_step(1.0e12 + 2000.0);
    available(&mut s, "0.7.1");
    s.updater_toast_step(1.0e12 + 3000.0);
    assert_eq!(s.toasts.visible().len(), shown - 1, "the same version stays quiet");
    available(&mut s, "0.7.2");
    s.updater_toast_step(1.0e12 + 4000.0);
    assert_eq!(last(&s).description.as_deref(), Some("Version 0.7.2 is ready to download."));
}

#[test]
fn remind_me_tomorrow_holds_the_toast_back_for_a_day() {
    let mut s = state();
    available(&mut s, "0.7.1");
    s.updater_toast_step(1.0e12);
    let id = last(&s).id;
    s.updater_toast_cancel(id);
    assert!(!s.toasts.contains(id), "pressing it closes the toast");
    let at = s.updater.toasts.reminded_at.expect("the time was kept");
    // A newer update within the day stays quiet; a day later it shows.
    available(&mut s, "0.7.2");
    s.updater_toast_step(at + REMINDER_MS - 1.0);
    assert!(!s.toasts.visible().iter().any(|t| t.description.as_deref() == Some("Version 0.7.2 is ready to download.")));
    s.updater_toast_step(at + REMINDER_MS);
    assert_eq!(last(&s).title, "Update available");
}

#[test]
fn a_menu_check_is_answered_even_while_a_reminder_holds_the_toast_back() {
    let mut s = state();
    s.updater.toasts.reminded_at = Some(1.0e12);
    available(&mut s, "0.7.1");
    assert!(!s.updater_toast_step(1.0e12 + 1000.0), "a quiet check stays quiet");
    s.updater.toasts.asked = true;
    assert!(s.updater_toast_step(1.0e12 + 2000.0));
    assert_eq!(last(&s).title, "Update available");
    assert!(!s.updater.toasts.asked);
}

#[test]
fn download_closes_the_toast_and_remembers_it_started_the_download() {
    let mut s = state();
    available(&mut s, "0.7.1");
    s.updater_toast_step(1.0e12);
    let id = last(&s).id;
    s.updater_toast_action(id);
    assert!(!s.toasts.contains(id));
    assert!(s.updater.toasts.download_from_toast);
}

#[test]
fn a_finished_toast_download_does_not_claim_a_later_card_download_failure() {
    let mut s = state();
    s.updater.toasts.download_from_toast = true;
    s.updater.phase = Phase::Downloading { version: "0.7.1".into(), percent: 3 };
    s.updater_report(Phase::Ready { version: "0.7.1".into() });
    assert!(!s.updater.toasts.download_from_toast, "the toast's download ended");
    // A later download the Settings card starts fails: the card says so, no toast.
    let before = s.toasts.visible().len();
    s.updater.phase = Phase::Downloading { version: "0.7.2".into(), percent: 3 };
    s.updater_report(Phase::Failed { step: Step::Download, message: "offline".into() });
    assert_eq!(s.toasts.visible().len(), before);
}

#[test]
fn a_download_the_toast_started_reports_its_failure_in_a_toast() {
    let mut s = state();
    s.updater.toasts.download_from_toast = true;
    s.updater.phase = Phase::Downloading { version: "0.7.1".into(), percent: 3 };
    s.updater_report(Phase::Failed { step: Step::Download, message: "offline".into() });
    let toast = last(&s);
    assert_eq!((toast.kind, toast.title.as_str(), toast.description.as_deref()), (ToastKind::Error, "Update download failed", Some("offline")));
    // The card's own download reports in the card only.
    let before = s.toasts.visible().len();
    s.updater.phase = Phase::Downloading { version: "0.7.1".into(), percent: 3 };
    s.updater_report(Phase::Failed { step: Step::Download, message: "offline".into() });
    assert_eq!(s.toasts.visible().len(), before);
}

#[test]
fn the_available_toast_comes_down_when_its_state_is_gone() {
    let mut s = state();
    available(&mut s, "0.7.1");
    s.updater_toast_step(1.0e12);
    let id = last(&s).id;
    s.updater.phase = Phase::Checking;
    s.updater_toast_step(1.0e12 + 1.0);
    assert!(s.toasts.contains(id), "a check in flight keeps it");
    s.updater.phase = Phase::Downloading { version: "0.7.1".into(), percent: 0 };
    s.updater_toast_step(1.0e12 + 2.0);
    assert!(!s.toasts.contains(id), "the download took over");
}

#[test]
fn the_progress_toast_updates_in_place_and_goes_when_the_download_ends() {
    let mut s = state();
    s.updater.phase = Phase::Downloading { version: "0.7.1".into(), percent: 0 };
    s.updater_toast_step(1.0e12);
    let toast = last(&s);
    assert_eq!((toast.kind, toast.title.as_str(), toast.description.as_deref()), (ToastKind::Loading, "Downloading update 0.7.1...", Some("0% complete")));
    assert!(toast.sticky, "it has no timer");
    let id = toast.id;
    let count = s.toasts.visible().len();
    s.updater_progress(42);
    s.updater_toast_step(1.0e12 + 1.0);
    assert_eq!(s.toasts.visible().len(), count, "one toast, updated");
    assert_eq!((last(&s).id, last(&s).description.as_deref()), (id, Some("42% complete")));
    s.updater.phase = Phase::Ready { version: "0.7.1".into() };
    s.updater_toast_step(1.0e12 + 2.0);
    assert!(!s.toasts.contains(id), "the progress toast ends with the download");
}

#[test]
fn a_ready_update_raises_install_and_restart_behind_a_confirm() {
    let mut s = state();
    s.updater.phase = Phase::Ready { version: "0.7.1".into() };
    s.updater_toast_step(1.0e12);
    let toast = last(&s);
    assert_eq!(toast.title, "Update ready to install");
    assert_eq!(toast.description.as_deref(), Some("Version 0.7.1 is downloaded. Troupe restarts to install it, and running terminal sessions close."));
    assert_eq!(toast.action.as_deref(), Some("Install and restart"));
    assert_eq!(toast.cancel, None);
    s.updater_toast_action(toast.id);
    assert!(!s.toasts.contains(toast.id));
    assert!(s.overlays.is_open(INSTALL_CONFIRM), "React asks before it quits");
    s.updater_install_declined();
    assert!(!s.overlays.is_open(INSTALL_CONFIRM));
    assert!(!s.updater.toasts.install_confirmed, "Not now installs nothing");
    s.updater_install_ask();
    s.updater_install_confirmed();
    assert!(s.updater.toasts.install_confirmed);
}

#[test]
fn the_confirm_draws_react_words_and_installs_on_the_next_poll() {
    let mut s = state();
    s.updater.phase = Phase::Ready { version: "0.7.1".into() };
    let mut rt = runtime_with(s, (1280.0, 800.0));
    rt.update_if(|s, _| {
        s.updater_install_ask();
        true
    });
    rt.frame(0.016);
    let words = |rt: &rune::Runtime<State>, w: &str| rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).any(|t| t.contains(w));
    assert!(words(&rt, "Install update"));
    assert!(words(&rt, "Troupe will install version 0.7.1 and restart now. Continue?"));
    assert!(words(&rt, "Not now"));
    tap(&mut rt, "confirm");
    rt.frame(0.016);
    assert!(!rt.state.overlays.is_open(INSTALL_CONFIRM));
    // The update vanished before the poll ran: React says it is no longer ready.
    rt.update_if(|s, tx| {
        s.updater.phase = Phase::Idle;
        s.updater_install_tick(tx);
        true
    });
    assert_eq!(last(&rt.state).title, "Update install failed");
    assert_eq!(last(&rt.state).description.as_deref(), Some("The update is no longer ready to install."));
}

#[test]
fn the_confirm_asked_from_settings_about_draws_above_settings() {
    let mut s = state();
    s.updater.phase = Phase::Ready { version: "0.7.1".into() };
    s.open_settings(Some("about"));
    let mut rt = runtime_with(s, (1280.0, 800.0));
    rt.update_if(|s, _| {
        s.updater_install_ask();
        true
    });
    rt.frame(0.016);
    assert!(rt.find("settings-window").is_some(), "Settings is open under the confirm");
    // Painted above Settings too: the confirm comes later in the overlay layer, which paints in order.
    let keys: Vec<String> = rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.key.map(|k| k.to_string())).collect();
    let at = |k: &str| keys.iter().position(|x| x == k);
    let scrim = format!("{INSTALL_CONFIRM}-scrim");
    assert!(at("settings-window") < at(&scrim), "{:?} {:?}", at("settings-window"), at(&scrim));
    // About's Install asks first; the confirm's button takes the press, not the page under it.
    tap(&mut rt, "confirm");
    assert!(!rt.state.overlays.is_open(INSTALL_CONFIRM));
    assert!(rt.state.updater.toasts.install_confirmed);
}

#[test]
fn a_failed_install_says_so_in_a_toast() {
    let mut s = state();
    s.updater.phase = Phase::Ready { version: "0.7.1".into() };
    s.updater_report(Phase::Failed { step: Step::Install, message: "locked".into() });
    let toast = last(&s);
    assert_eq!((toast.title.as_str(), toast.description.as_deref()), ("Update install failed", Some("locked")));
}

#[test]
fn the_toast_buttons_draw_and_press() {
    let mut s = state();
    available(&mut s, "0.7.1");
    let mut rt = runtime_with(s, (1280.0, 800.0));
    rt.update_if(|s, _| s.updater_toast_step(1.0e12));
    // The card slides in; let it land before the press.
    rt.frame(0.5);
    rt.frame(0.5);
    let words = |rt: &rune::Runtime<State>, w: &str| rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).any(|t| t == w);
    assert!(words(&rt, "Download") && words(&rt, "Remind me tomorrow"));
    tap(&mut rt, "cancel");
    rt.frame(0.016);
    assert!(rt.state.updater.toasts.reminded_at.is_some(), "Remind me tomorrow was pressed");
    assert!(!words(&rt, "Remind me tomorrow"));
}

#[test]
fn the_progress_toast_draws_its_title_and_percent() {
    let mut s = state();
    s.updater.phase = Phase::Downloading { version: "0.7.1".into(), percent: 3 };
    let mut rt = runtime_with(s, (1280.0, 800.0));
    rt.update_if(|s, _| s.updater_toast_step(1.0e12));
    rt.frame(0.5);
    rt.frame(0.5);
    let shows = |w: &str| rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).any(|t| t == w);
    assert!(shows("Downloading update 0.7.1..."));
    assert!(shows("3% complete"));
    rt.update_if(|s, _| {
        s.updater_progress(64);
        s.updater_toast_step(1.0e12 + 1.0)
    });
    rt.frame(0.016);
    let shows = |w: &str| rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).any(|t| t == w);
    assert!(shows("64% complete") && !shows("3% complete"), "the same toast reads the new percent");
}

/// Installing closes the terminals that run.
#[test]
fn try_again_after_a_failed_install_asks_first() {
    let mut s = state();
    s.updater.phase = Phase::Failed { step: Step::Install, message: "locked".into() };
    s.updater.found = Some("0.7.1".into());
    s.updater_retry(Step::Install);
    assert!(s.overlays.is_open(INSTALL_CONFIRM));
    assert!(matches!(s.updater.phase, Phase::Ready { .. }) && !s.updater.toasts.install_confirmed);
    s.updater_install_declined();
    assert!(!s.overlays.is_open(INSTALL_CONFIRM) && !s.updater.toasts.install_confirmed, "Not now installs nothing");
}

/// A release without an update feed: the toast and the card open its page, and nothing counts as
/// downloaded.
#[test]
fn a_manual_update_opens_its_release_page() {
    let page = "https://github.com/gnoviawan/troupe/releases/tag/v0.9.0";
    let manual = Phase::Manual { version: "0.9.0".into(), page: page.into() };
    let mut s = state();
    s.updater.phase = Phase::Checking;
    s.updater.from_menu = true;
    s.updater.toasts.reminded_at = Some(1.0e12);
    s.updater_report(manual.clone());
    assert!(s.updater.last_checked.is_some());
    assert!(s.updater_toast_step(1.0e12 + 1000.0), "the menu's check is answered in spite of a reminder");
    let toast = last(&s);
    assert_eq!(toast.description.as_deref(), Some("Version 0.9.0. Open the download page to install it manually."));
    assert_eq!(toast.action.as_deref(), Some("Open download page"));
    assert!(!s.updater_toast_step(1.0e12 + 2000.0), "it stays on screen");
    let mut rt = runtime_with(s, (900.0, 600.0));
    let open = |rt: &mut rune::Runtime<State>| {
        rt.update_if(|s, tx| {
            s.updater_install_tick(tx);
            true
        });
        rt.take_url_requests()
    };
    rt.update_if(|s, _| {
        s.updater_toast_action(toast.id);
        true
    });
    assert_eq!(open(&mut rt), [page]);
    assert!(open(&mut rt).is_empty(), "once");
    rt.update_if(|s, _| {
        s.updater_open_page();
        true
    });
    assert_eq!(open(&mut rt), [page], "the card's button");
    assert_eq!(rt.state.updater.phase, manual);
    let button = crate::updater_view::card_model(&rt.state).button.expect("a button");
    assert_eq!(button.label, "Open download page");
    crate::updater_view::action_button(theme::tokens("termul", true), &button);
}

/// The update file appeared after the first check: the toast says and does what the last one
/// found. While a check runs, its button still opens the page it names.
#[test]
fn the_toast_follows_the_way_an_update_installs() {
    let page = "https://github.com/gnoviawan/troupe/releases/tag/v0.9.0";
    let manual = Phase::Manual { version: "0.9.0".into(), page: page.into() };
    let mut s = state();
    let shown = |s: &State| (s.toasts.visible().len(), last(s).id, last(s).action.unwrap(), last(s).description.unwrap());
    s.updater.phase = manual.clone();
    s.updater_toast_step(1.0e12);
    let (count, id, ..) = shown(&s);
    available(&mut s, "0.9.0");
    assert!(s.updater_toast_step(1.0e12 + 1.0));
    assert_eq!(shown(&s), (count, id, "Download".into(), "Version 0.9.0 is ready to download.".into()));
    s.updater.phase = manual;
    s.updater_toast_step(1.0e12 + 2.0);
    assert_eq!(shown(&s), (count, id, "Open download page".into(), "Version 0.9.0. Open the download page to install it manually.".into()));
    s.updater.phase = Phase::Checking;
    s.updater_toast_step(1.0e12 + 3.0);
    s.updater_toast_action(id);
    assert_eq!(s.updater.open_page.as_deref(), Some(page));
}
