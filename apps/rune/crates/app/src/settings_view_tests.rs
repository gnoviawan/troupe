use rune::{Key, KeyEvent, Mods, Runtime};

use crate::State;
use crate::settings_search::PAGE_SCROLL;
use crate::settings_view::APP;
use crate::tests::{present, runtime_at, tap};

fn settle(rt: &mut Runtime<State>) {
    rt.frame(0.016);
    rt.frame(0.032);
    rt.frame(1.0);
}

fn header_top(rt: &Runtime<State>) -> f32 {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("settings-page-header") && !e.exiting)
        .map(|e| e.rect[1])
        .expect("a page header")
}

/// Audit S5: every page shares one scroll viewport, so a page opened from far down another
/// used to start scrolled past its own heading.
#[test]
fn a_new_page_opens_at_its_top() {
    // Short enough that Preferences and Terminal both scroll.
    let mut rt = runtime_at((1280.0, 420.0));
    tap(&mut rt, "rail-settings");
    let top = header_top(&rt);
    rt.update(|_, tx| tx.scroll_to_instant(PAGE_SCROLL, 0.0, 400.0));
    settle(&mut rt);
    assert!(header_top(&rt) < top - 100.0, "the test scrolled Preferences down: {}", header_top(&rt));

    tap(&mut rt, "page-terminal");
    settle(&mut rt);
    assert!(present(&rt, "settings-page-terminal"));
    assert!((header_top(&rt) - top).abs() < 1.0, "Terminal opens at its top: {} vs {top}", header_top(&rt));
}

#[test]
fn pressing_the_page_shown_keeps_its_scroll() {
    let mut rt = runtime_at((1280.0, 420.0));
    tap(&mut rt, "rail-settings");
    rt.update(|_, tx| tx.scroll_to_instant(PAGE_SCROLL, 0.0, 200.0));
    settle(&mut rt);
    let scrolled = header_top(&rt);
    tap(&mut rt, "page-preferences");
    settle(&mut rt);
    assert!((header_top(&rt) - scrolled).abs() < 1.0, "the page shown stays where it was");
}

fn escape(rt: &mut Runtime<State>) {
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    settle(rt);
}

/// Audit S4: Change theme steps out of Settings so the preview covers the app, then Settings
/// comes back on the same page however the picker closes.
#[test]
fn change_theme_returns_to_settings_when_the_picker_is_dismissed() {
    let mut rt = runtime_at((1280.0, 800.0));
    tap(&mut rt, "rail-settings");
    tap(&mut rt, "change-theme");
    settle(&mut rt);
    assert!(rt.state.overlays.is_open(crate::theme_picker::KEY));
    assert!(!rt.state.overlays.is_open(APP), "the preview shows on the whole app");

    escape(&mut rt);
    assert!(!rt.state.overlays.is_open(crate::theme_picker::KEY));
    assert!(rt.state.overlays.is_open(APP), "Escape on the picker goes back to Settings");
    assert_eq!(rt.state.settings_page().id, "preferences");
    assert!(present(&rt, "change-theme"));
    // The app's poll puts the keyboard back on Change theme, not on the app behind Settings.
    rt.update_if(|s, tx| {
        s.settings_rescroll_tick(tx);
        true
    });
    settle(&mut rt);
    let mut focused = None;
    rt.update(|_, tx| focused = tx.focused().map(str::to_owned));
    assert_eq!(focused.as_deref(), Some("change-theme"));
}

#[test]
fn change_theme_returns_to_settings_after_a_theme_is_applied() {
    let mut rt = runtime_at((1280.0, 800.0));
    tap(&mut rt, "rail-settings");
    tap(&mut rt, "change-theme");
    rt.update_if(|s, _| {
        let id = theme::theme_id(s.theme, !s.dark);
        s.apply_theme(&id);
        true
    });
    settle(&mut rt);
    assert!(!rt.state.overlays.is_open(crate::theme_picker::KEY));
    assert!(rt.state.overlays.is_open(APP));
    assert!(rt.state.settings_ui.theme_return.is_none());
}

#[test]
fn a_theme_picker_opened_elsewhere_does_not_open_settings() {
    let mut rt = runtime_at((1280.0, 800.0));
    rt.update_if(|s, _| {
        s.open_theme_picker();
        true
    });
    settle(&mut rt);
    escape(&mut rt);
    assert!(!rt.state.overlays.is_open(APP));
}

