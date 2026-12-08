use model::shortcuts::{self, format_key_for_display};
use rune::{Key, KeyEvent, Mods, Runtime, TextEdit};

use crate::State;
use crate::tests::{present, runtime_at, tap};

fn page() -> Runtime<State> {
    let mut rt = runtime_at((1280.0, 800.0));
    rt.update_if(|s, _| {
        s.open_settings(Some("shortcuts"));
        true
    });
    frame(&mut rt);
    assert!(present(&rt, "settings-page-shortcuts"));
    rt
}

fn frame(rt: &mut Runtime<State>) {
    rt.frame(0.016);
    rt.frame(0.032);
}

fn texts(rt: &Runtime<State>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.text)
        .collect()
}

fn shows(rt: &Runtime<State>, words: &str) -> bool {
    texts(rt).iter().any(|t| t == words)
}

/// The keys of the elements under the first element keyed `key`.
fn under(rt: &Runtime<State>, key: &str) -> Vec<String> {
    let els = rt.elements();
    let parent = els
        .iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap_or_else(|| panic!("no element keyed {key}"));
    let prefix = format!("{}/", parent.path);
    els.iter()
        .filter(|e| !e.exiting && e.path.starts_with(&prefix))
        .filter_map(|e| e.key.clone())
        .collect()
}

fn press(rt: &mut Runtime<State>, key: Key) {
    let ev = KeyEvent {
        key,
        mods: Mods::default(),
    };
    rt.update_if(move |s, tx| crate::keys::on_key(s, &ev, tx));
    frame(rt);
}

fn active(rt: &Runtime<State>, id: &str) -> String {
    rt.state
        .shortcuts
        .shortcuts
        .get(id)
        .map(|sc| sc.active_key().to_owned())
        .unwrap_or_default()
}

#[test]
fn a_custom_row_names_its_default_and_resets_alone() {
    let mut rt = page();
    assert!(
        !present(&rt, "reset-sidebarToggle"),
        "a row on its default keys has no reset"
    );
    rt.update_if(|s, _| {
        s.rebind("sidebarToggle", "f9".to_owned());
        s.rebind("zoomIn", "f8".to_owned());
        true
    });
    frame(&mut rt);
    let default = rt
        .state
        .shortcuts
        .shortcuts
        .get("sidebarToggle")
        .expect("the shortcut")
        .default_key
        .clone();
    let platform = rt.state.shortcuts.platform;
    assert!(shows(
        &rt,
        &format!("Default {}", format_key_for_display(&default, platform))
    ));
    assert!(present(&rt, "reset-sidebarToggle"));
    tap(&mut rt, "reset-sidebarToggle");
    assert_eq!(active(&rt, "sidebarToggle"), default);
    assert!(!present(&rt, "reset-sidebarToggle"));
    assert_eq!(
        active(&rt, "zoomIn"),
        "f8",
        "the other custom row keeps its keys"
    );
    assert!(present(&rt, "reset-zoomIn"));
}

#[test]
fn a_conflicting_chord_shows_the_holder_and_use_anyway_binds_it() {
    let mut rt = page();
    tap(&mut rt, "record-sidebarToggle");
    assert_eq!(rt.state.keys.recording.as_deref(), Some("sidebarToggle"));
    assert!(shows(&rt, "Press keys…"));
    press(&mut rt, Key::Function(2));
    let holder =
        shortcuts::find_conflicting_shortcut(&rt.state.shortcuts.shortcuts, "f2", "sidebarToggle")
            .expect("F2 is held")
            .label
            .clone();
    assert!(shows(
        &rt,
        &format!(
            "Conflicts with \"{holder}\". Both commands keep these keys if you use it anyway."
        )
    ));
    assert!(under(&rt, "shortcut-sidebarToggle").contains(&"use-anyway".to_owned()));
    assert!(shows(&rt, "F2"), "the recorder shows the pending keys");
    assert_ne!(
        active(&rt, "sidebarToggle"),
        "f2",
        "nothing binds before Use anyway"
    );
    // The notice grows the row on a spring; tap once it has landed.
    for n in 0..20 {
        rt.frame(0.1 + f64::from(n) * 0.05);
    }
    tap(&mut rt, "use-anyway");
    assert_eq!(active(&rt, "sidebarToggle"), "f2");
    assert!(!present(&rt, "use-anyway"));
    assert_eq!(rt.state.keys.recording, None);
}

#[test]
fn escape_drops_a_pending_conflict() {
    let mut rt = page();
    tap(&mut rt, "record-sidebarToggle");
    press(&mut rt, Key::Function(2));
    assert!(present(&rt, "use-anyway"));
    press(&mut rt, Key::Escape);
    assert!(!present(&rt, "use-anyway"));
    assert_eq!(rt.state.keys.recording, None);
}

#[test]
fn a_filter_with_no_match_offers_clear_filter() {
    let mut rt = page();
    rt.update_if(|s, _| {
        s.settings_ui.shortcut_filter = TextEdit::new(" zzqx ");
        true
    });
    frame(&mut rt);
    assert!(shows(&rt, "No shortcuts match \"zzqx\"."));
    assert!(!present(&rt, "shortcut-sidebarToggle"));
    tap(&mut rt, "clear-shortcut-filter");
    assert_eq!(rt.state.settings_ui.shortcut_filter.text, "");
    assert!(present(&rt, "shortcut-sidebarToggle"));
}

#[test]
fn leaving_the_page_drops_a_pending_conflict() {
    let mut rt = page();
    tap(&mut rt, "record-sidebarToggle");
    press(&mut rt, Key::Function(2));
    assert!(present(&rt, "use-anyway"));
    tap(&mut rt, "page-terminal");
    tap(&mut rt, "page-shortcuts");
    assert_eq!(
        (
            rt.state.keys.recording.as_deref(),
            rt.state.keys.conflict.as_ref()
        ),
        (None, None)
    );
    assert!(
        !present(&rt, "use-anyway"),
        "no pending keys once recording stopped"
    );
}

#[test]
fn closing_preferences_drops_a_pending_conflict() {
    let mut rt = page();
    tap(&mut rt, "record-sidebarToggle");
    press(&mut rt, Key::Function(2));
    rt.update_if(|s, _| {
        s.close_settings();
        true
    });
    frame(&mut rt);
    assert_eq!(rt.state.keys.conflict, None);
    rt.update_if(|s, _| {
        s.open_settings(Some("shortcuts"));
        true
    });
    frame(&mut rt);
    assert!(!present(&rt, "use-anyway"));
}

#[test]
fn resetting_the_recording_row_ends_its_recording() {
    let mut rt = page();
    rt.update_if(|s, _| {
        s.rebind("sidebarToggle", "f9".to_owned());
        true
    });
    frame(&mut rt);
    tap(&mut rt, "record-sidebarToggle");
    press(&mut rt, Key::Function(2));
    assert!(present(&rt, "use-anyway"));
    rt.update_if(|s, _| {
        s.reset_shortcut("sidebarToggle");
        true
    });
    frame(&mut rt);
    assert_eq!(
        (
            rt.state.keys.recording.as_deref(),
            rt.state.keys.conflict.as_ref()
        ),
        (None, None)
    );
    assert!(!present(&rt, "use-anyway"));
    let default = rt
        .state
        .shortcuts
        .shortcuts
        .get("sidebarToggle")
        .expect("the shortcut")
        .default_key
        .clone();
    assert_eq!(active(&rt, "sidebarToggle"), default);
}

#[test]
fn a_phone_gets_the_touch_sized_filter() {
    let mut rt = runtime_at((390.0, 844.0));
    rt.update_if(|s, _| {
        s.open_settings(Some("shortcuts"));
        true
    });
    frame(&mut rt);
    let field = rt
        .elements()
        .into_iter()
        .find(|e| {
            !e.exiting && e.path.contains("shortcut-filter") && e.key.as_deref() == Some("input")
        })
        .expect("the filter field");
    assert_eq!(field.rect[3], 44.0, "pointer-coarse:h-11");
}
