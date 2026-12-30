use model::remote_cache::LOCAL_HOST_ID;

use rune::{Key, KeyEvent, Mods};

use crate::State;
use crate::settings_view::APP;
use crate::tests::{loaded, present, runtime_with, tap};

const SIZE: (f32, f32) = (1280.0, 800.0);

fn computer(id: &str) -> State {
    let mut s = loaded();
    s.host_switcher.active_host_id = id.to_owned();
    s.waker = Some(std::sync::Arc::new(|| {}));
    s
}

/// `shown` in front, the other computers parked.
fn window(shown: &str, parked: &[&str]) -> State {
    let mut s = computer(shown);
    for id in parked {
        s.fleet.parked.insert((*id).to_owned(), Box::new(computer(id)));
    }
    s
}

/// Frames, with the parked computers' part of `poll` (the test runtime runs no `poll`).
fn settle(rt: &mut rune::Runtime<State>) {
    rt.update_if(|s, _| s.tick_parked(1.0).0);
    rt.frame(0.1);
    rt.frame(0.2);
}

#[test]
fn settings_edits_the_computer_picked_on_the_same_page() {
    let mut rt = runtime_with(window(LOCAL_HOST_ID, &["host-b"]), SIZE);
    rt.update_if(|s, _| {
        s.open_settings(Some(crate::settings_remote_access::PAGE));
        true
    });
    settle(&mut rt);
    assert!(present(&rt, &format!("settings-computer-{LOCAL_HOST_ID}")));
    assert!(present(&rt, "settings-computer-host-b"));

    tap(&mut rt, "settings-computer-host-b");

    assert_eq!(rt.state.host_switcher.active_host_id, "host-b");
    assert!(rt.state.overlays.is_open(APP), "Settings stays open");
    assert_eq!(rt.state.settings_ui.page, Some(crate::settings_remote_access::PAGE));
    assert!(rt.state.fleet.parked.contains_key(LOCAL_HOST_ID));
    assert!(!rt.state.fleet.parked[LOCAL_HOST_ID].overlays.is_open(APP), "not left open behind");
    settle(&mut rt);
    tap(&mut rt, "settings-computer-host-b");
    assert_eq!(rt.state.host_switcher.active_host_id, "host-b", "the computer edited has no press");
}

#[test]
fn closing_settings_shows_the_computer_shown_before() {
    let mut rt = runtime_with(window(LOCAL_HOST_ID, &["host-b", "host-c"]), SIZE);
    rt.update_if(|s, _| {
        s.open_settings(None);
        true
    });
    settle(&mut rt);
    tap(&mut rt, "settings-computer-host-b");
    tap(&mut rt, "settings-computer-host-c");
    assert_eq!(rt.state.host_switcher.active_host_id, "host-c");

    tap(&mut rt, "settings-back");
    settle(&mut rt);

    assert_eq!(rt.state.host_switcher.active_host_id, LOCAL_HOST_ID, "back to the first, not the one between");
    assert!(!rt.state.overlays.is_open(APP));
    assert!(rt.state.fleet.settings_return.is_none());
}

#[test]
fn settings_opened_with_no_page_edits_this_computer() {
    let mut rt = runtime_with(window("host-b", &[LOCAL_HOST_ID]), SIZE);

    rt.update_if(|s, _| {
        s.open_settings(None);
        true
    });
    settle(&mut rt);

    assert_eq!(rt.state.host_switcher.active_host_id, LOCAL_HOST_ID);
    assert!(rt.state.overlays.is_open(APP));
    tap(&mut rt, "settings-back");
    settle(&mut rt);
    assert_eq!(rt.state.host_switcher.active_host_id, "host-b");
}

#[test]
fn escape_shows_the_computer_shown_before() {
    let mut rt = runtime_with(window(LOCAL_HOST_ID, &["host-b"]), SIZE);
    rt.update_if(|s, _| {
        s.open_settings(None);
        true
    });
    settle(&mut rt);
    tap(&mut rt, "settings-computer-host-b");

    let escape = KeyEvent { key: Key::Escape, mods: Mods::default() };
    rt.update_if(move |s, tx| crate::keys::on_key(s, &escape, tx));
    settle(&mut rt);

    assert!(!rt.state.overlays.is_open(APP), "Escape closes Settings");
    assert_eq!(rt.state.host_switcher.active_host_id, LOCAL_HOST_ID);
}

/// Change theme closes Settings and opens the theme picker on the computer edited, so
/// that computer stays in front. Likewise a skill Settings opens. Only Back and Escape
/// show the computer shown before.
#[test]
fn a_launch_from_settings_stays_on_the_computer_edited() {
    let mut rt = runtime_with(window(LOCAL_HOST_ID, &["host-b"]), SIZE);
    rt.update_if(|s, _| {
        s.open_settings(None);
        true
    });
    settle(&mut rt);
    tap(&mut rt, "settings-computer-host-b");

    tap(&mut rt, "change-theme");
    settle(&mut rt);

    assert_eq!(rt.state.host_switcher.active_host_id, "host-b");
    assert!(rt.state.overlays.is_open(crate::theme_picker::KEY));
    assert!(!rt.state.overlays.is_open(APP));
    assert!(rt.state.fleet.settings_return.is_none());
}

#[test]
fn a_page_asked_for_opens_on_the_computer_in_front() {
    let mut rt = runtime_with(window("host-b", &[LOCAL_HOST_ID]), SIZE);

    rt.update_if(|s, _| {
        s.open_settings(Some(crate::settings_accounts::PAGE));
        true
    });
    settle(&mut rt);

    assert_eq!(rt.state.host_switcher.active_host_id, "host-b");
    assert!(rt.state.overlays.is_open(APP));
}

#[test]
fn a_computer_something_else_showed_is_not_undone() {
    let mut rt = runtime_with(window(LOCAL_HOST_ID, &["host-b", "host-c"]), SIZE);
    rt.update_if(|s, _| {
        s.open_settings(None);
        true
    });
    settle(&mut rt);
    tap(&mut rt, "settings-computer-host-b");

    // A launch from Settings closes it and shows another computer.
    rt.update_if(|s, _| {
        s.close_settings();
        s.switch_host("host-c");
        true
    });
    settle(&mut rt);

    assert_eq!(rt.state.host_switcher.active_host_id, "host-c");
    assert!(rt.state.fleet.settings_return.is_none());
}

#[test]
fn one_computer_has_no_picker() {
    let mut rt = runtime_with(computer(LOCAL_HOST_ID), SIZE);
    rt.update_if(|s, _| {
        s.open_settings(None);
        true
    });
    settle(&mut rt);

    assert!(present(&rt, "settings-back"));
    assert!(!present(&rt, "settings-computers"));
}

/// The narrow layout has no rail: its picker is a strip under the title, so a computer
/// Settings switched away from can be picked again.
#[test]
fn a_narrow_window_offers_the_computers_too() {
    let mut rt = runtime_with(window("host-b", &[LOCAL_HOST_ID]), (390.0, 844.0));
    rt.update_if(|s, _| {
        s.open_settings(None);
        true
    });
    settle(&mut rt);
    assert_eq!(rt.state.host_switcher.active_host_id, LOCAL_HOST_ID, "This computer by default");
    assert!(present(&rt, "settings-phone-bar"), "the narrow layout");
    assert!(!present(&rt, "settings-rail"));

    tap(&mut rt, "settings-computer-host-b");

    assert_eq!(rt.state.host_switcher.active_host_id, "host-b");
    assert!(rt.state.overlays.is_open(APP));
}
