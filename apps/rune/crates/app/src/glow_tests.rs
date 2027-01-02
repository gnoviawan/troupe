//! When the start screen's glow moves: not under Settings, which hides it, and not where the
//! processor draws the window. While it moves the window wakes for each picture, and rests otherwise.

use rune::{Env, RenderTier, Runtime};
use ui::glow::Show;

use crate::State;
use crate::tests::{present, showing_alpha, tap};

fn launcher() -> Runtime<State> {
    let mut s = showing_alpha();
    s.agents_loaded(Some(serde_json::json!([{ "id": "cfg-a", "name": "A", "command": "a" }])));
    let mut rt = Runtime::new(s, crate::view, (1280.0, 800.0), Env::new(true, 1.0));
    rt.set_render_tier(Some(RenderTier::HardwareGpu));
    settle(&mut rt);
    if !present(&rt, "launcher-glow-p-a") {
        tap(&mut rt, "rail-new-chat");
        settle(&mut rt);
    }
    assert!(present(&rt, "launcher-glow-p-a"), "the launcher draws its glow");
    rt
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..30 {
        rt.frame(0.05);
    }
}

/// What the glow shows, as the window's compositor reads it.
fn shows(rt: &Runtime<State>) -> Show {
    ui::glow::placed(|key| rt.presented(key).map(|(rect, _)| rect)).first().expect("the glow has a place").show
}

/// Whether the window wakes itself for the glow's next picture.
fn wakes(rt: &Runtime<State>) -> bool {
    rt.next_wake().is_some_and(|wait| wait.as_secs_f32() <= ui::glow::FRAME_SEC + 0.001)
}

#[test]
fn a_glow_in_sight_wakes_the_window_for_each_picture_only() {
    let mut rt = launcher();
    assert_eq!(shows(&rt), Show::Moving);
    assert!(wakes(&rt));
    rt.frame(0.001);
    assert!(rt.next_wake().is_some_and(|wait| wait.as_secs_f32() > 0.02), "not on every frame of the screen: {:?}", rt.next_wake());
    let (_, opacity) = rt.presented("launcher-glow-p-a").expect("the glow");
    assert_eq!(opacity, 1.0, "the timer changes nothing to see");
}

#[test]
fn settings_over_the_glow_stop_it_until_they_close() {
    for project in [false, true] {
        let mut rt = launcher();
        rt.update_if(|s, _| {
            if project { s.open_project_settings(Some("p-a"), None) } else { s.open_settings(None) }
            true
        });
        settle(&mut rt);
        assert!(present(&rt, "settings-window"));
        assert_eq!(shows(&rt), Show::Hidden, "project: {project}");
        assert!(!wakes(&rt), "the window rests: {:?}", rt.next_wake());
        let window = rt.state.settings_window().expect("open");
        rt.update_if(|s, _| {
            s.close(if window == crate::settings_view::Window::Project { crate::project_settings::PROJECT } else { crate::settings_view::APP });
            true
        });
        settle(&mut rt);
        assert_eq!(shows(&rt), Show::Moving, "it goes on once they close");
        assert!(wakes(&rt));
    }
}

#[test]
fn what_leaves_the_glow_in_sight_leaves_it_moving() {
    let mut rt = launcher();
    rt.update_if(|s, _| {
        s.open_palette(false);
        true
    });
    settle(&mut rt);
    assert_eq!(shows(&rt), Show::Moving, "a dialog covers only a part of it");
    let mut rt = launcher();
    rt.update_if(|s, _| {
        s.open_settings(None);
        true
    });
    ui::glass::sync(ui::glass::Glass { on: true, desktop: false, opacity: 0.85 });
    assert_eq!(crate::chat_start::glow_shows(&rt.state), Show::Moving, "glass Settings let it through");
    ui::glass::sync(ui::glass::Glass { on: false, desktop: false, opacity: 1.0 });
    assert_eq!(crate::chat_start::glow_shows(&rt.state), Show::Hidden);
}

#[test]
fn a_window_the_processor_draws_gets_one_still_picture() {
    let mut rt = launcher();
    for tier in [RenderTier::SoftwareGpu, RenderTier::SoftwareCpu] {
        rt.set_render_tier(Some(tier));
        settle(&mut rt);
        assert_eq!(shows(&rt), Show::Still, "{tier:?}");
        assert!(!wakes(&rt), "nothing to draw: {:?}", rt.next_wake());
    }
    rt.set_render_tier(Some(RenderTier::HardwareGpu));
    settle(&mut rt);
    assert_eq!(shows(&rt), Show::Moving);
    rt.set_system_reduced_motion(true);
    settle(&mut rt);
    assert_eq!(shows(&rt), Show::Still, "as with reduced motion");
}
