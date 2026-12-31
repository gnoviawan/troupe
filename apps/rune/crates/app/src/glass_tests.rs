use rune::Runtime;
use serde_json::{Value, json};

use crate::State;
use crate::tests::{present, runtime_at, tap};

fn desktop() -> Runtime<State> {
    runtime_at((1280.0, 800.0))
}

fn set(rt: &mut Runtime<State>, key: &'static str, value: Value) {
    rt.update_if(|s, _| {
        s.set_setting(key, value);
        true
    });
    rt.frame(0.016);
    rt.frame(0.5);
}

#[test]
fn it_is_an_experiment_that_the_translucent_sidebar_does_not_turn_on() {
    let mut rt = desktop();
    assert!(!rt.state.glass_setting(), "off on a fresh install");
    set(&mut rt, "translucentRail", json!(true));
    assert!(!rt.state.glass_setting());
    rt.update_if(|s, _| {
        s.open_settings(None);
        true
    });
    rt.frame(0.5);
    assert!(!present(&rt, "glass-switch"), "not among the Preferences");
}

#[test]
fn a_bad_opacity_reads_as_one_in_range() {
    let mut rt = desktop();
    assert_eq!(rt.state.glass_opacity(), 85.0);
    for (saved, read) in [(json!(3), 15.0), (json!(400), 100.0), (json!("half"), 85.0), (json!(null), 85.0), (json!(40), 40.0)] {
        set(&mut rt, super::OPACITY, saved.clone());
        assert_eq!(rt.state.glass_opacity(), read, "{saved}");
    }
}

#[test]
fn the_switch_puts_the_workspace_in_a_card_and_takes_it_out() {
    let mut rt = desktop();
    assert!(!present(&rt, "glass-card"));
    rt.update_if(|s, _| {
        s.open_settings(Some("experimental"));
        true
    });
    rt.frame(0.5);
    tap(&mut rt, "glass-switch");
    assert_eq!(rt.state.settings.get("glass"), &json!(true));
    rt.frame(0.5);
    assert!(present(&rt, "glass-card"));
    tap(&mut rt, "glass-switch");
    rt.frame(0.5);
    assert!(!present(&rt, "glass-card"));
}

#[test]
fn a_light_theme_stays_solid_and_keeps_the_setting() {
    let mut rt = desktop();
    set(&mut rt, super::ON, json!(true));
    assert!(present(&rt, "glass-card"));
    set(&mut rt, "appearanceMode", json!("light"));
    assert!(!rt.state.tokens().dark, "the fixture switched theme");
    assert!(!present(&rt, "glass-card"));
    assert!(rt.state.glass_setting());
}

#[test]
fn the_phone_layout_stays_solid() {
    let mut rt = runtime_at((390.0, 844.0));
    set(&mut rt, super::ON, json!(true));
    assert!(!present(&rt, "glass-tint"));
    assert!(!ui::glass::on());
}

/// The window never shows the raw desktop: without a system backdrop its ground is opaque.
#[test]
#[cfg(not(target_os = "macos"))]
fn a_window_without_a_backdrop_keeps_an_opaque_ground() {
    let mut rt = desktop();
    set(&mut rt, super::OPACITY, json!(15));
    set(&mut rt, super::ON, json!(true));
    let look = ui::glass::look();
    assert!(look.on && !look.desktop);
    assert_eq!(ui::glass::window(rt.state.tokens()).a, 1.0);
}
