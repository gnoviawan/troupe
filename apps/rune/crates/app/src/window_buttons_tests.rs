//! The window's own buttons (minimize, maximize, close) lie over the view at its top right corner:
//! on Windows, and on a Linux desktop that leaves the frame to the app. No screen may have words or
//! a control under them, whatever the page, the panel or the window's width.

use rune::{ElementInfo, Runtime};

use crate::crew::about_state::AboutTab;
use crate::tests::runtime_with;
use crate::{State, crew};

type Scene = fn(&mut State);

/// Three 46 point buttons over the 44 point titlebar the desktop app declares.
const BUTTONS: f32 = 138.0;
const BAND: f32 = 44.0;
const WIDE: (f32, f32) = (1440.0, 900.0);
const NARROW: (f32, f32) = (1024.0, 768.0);

/// `scene` in a window with the buttons over it, once what slides in has landed.
fn with_buttons(scene: Scene, size: (f32, f32)) -> Runtime<State> {
    let mut s = State::default();
    scene(&mut s);
    let mut rt = runtime_with(s, size);
    let mut insets = rune::ChromeInsets::default();
    insets.trailing = BUTTONS;
    insets.height = BAND;
    rt.set_chrome_insets(insets);
    for _ in 0..12 {
        rt.frame(0.1);
    }
    rt
}

fn named(e: &ElementInfo) -> String {
    let words = [&e.key, &e.text, &e.label].into_iter().flatten().find(|words| !words.is_empty());
    format!("{} ({})", words.unwrap_or(&e.path), e.role)
}

/// The words and controls `rt` draws under the buttons.
fn under_buttons(rt: &Runtime<State>, (width, _): (f32, f32)) -> Vec<String> {
    const DRAWN: [&str; 12] =
        ["button", "tab", "link", "menuitem", "switch", "checkbox", "radio", "textbox", "combobox", "slider", "icon", "image"];
    rt.elements()
        .iter()
        // The stand-in a snapshot scene draws for the buttons themselves.
        .filter(|e| !e.exiting && !e.path.contains("scene-caption-buttons"))
        .filter(|e| {
            let words = e.text.as_deref().is_some_and(|text| !text.trim().is_empty());
            // A pane or a scroller can take the focus and is no control.
            let pane = e.rect[2] > BUTTONS && e.rect[3] > 2.0 * BAND;
            words || DRAWN.contains(&e.role) || (e.focusable && !pane)
        })
        .filter(|e| {
            let [x, y, w, h] = e.visible;
            e.opacity > 0.01 && w > 0.0 && h > 0.0 && x + w > width - BUTTONS && y < BAND
        })
        .map(named)
        .collect()
}

fn assert_clear(places: impl IntoIterator<Item = (&'static str, Scene)>, size: (f32, f32)) {
    let mut found = Vec::new();
    for (name, scene) in places {
        let rt = with_buttons(scene, size);
        found.extend(under_buttons(&rt, size).into_iter().map(|what| format!("{name}: {what}")));
    }
    assert!(found.is_empty(), "{} under the window's buttons at {size:?}:\n{}", found.len(), found.join("\n"));
}

/// Every scene the app knows, Crew's and Code's: a new screen is in here with its first scene.
fn scenes() -> Vec<(&'static str, Scene)> {
    crate::window_spec().scenes.to_vec()
}

#[test]
fn no_scene_draws_under_the_windows_buttons_in_a_wide_window() {
    assert!(scenes().len() > 100, "the list is the app's");
    assert_clear(scenes(), WIDE);
}

#[test]
fn no_scene_draws_under_the_windows_buttons_in_a_narrow_window() {
    assert_clear(scenes(), NARROW);
}

fn about(s: &mut State, tab: AboutTab) {
    crew::about_scene(s);
    s.select_about_tab(tab);
}

/// Places that have no scene of their own.
const PLACES: [(&str, Scene); 14] = [
    ("About, Job", |s| about(s, AboutTab::Job)),
    ("About, Brain", |s| about(s, AboutTab::Brain)),
    ("About, Abilities", |s| about(s, AboutTab::Abilities)),
    ("About, Routines", |s| about(s, AboutTab::Routines)),
    ("About, Initiative", |s| about(s, AboutTab::Initiative)),
    ("About, Memory and files", |s| about(s, AboutTab::Memory)),
    ("Edit job", |s| {
        crew::about_scene(s);
        s.edit_crew_member(Some("mia"));
        assert!(s.crew_ui.editor.is_some(), "the form is open");
    }),
    ("a chat that is no member's", |s| {
        crew::simple_scene(s);
        s.open_crew_chat("crew-mia");
    }),
    ("a member who left", |s| {
        crew::simple_scene(s);
        s.crew.members.clear();
    }),
    ("a paused crew", paused),
    ("a read-only crew", |s| {
        crew::simple_scene(s);
        s.crew.read_only = true;
        s.crew.read_only_reason = Some("This crew record was written by a newer Troupe, so this one can only show it to you.".into());
    }),
    ("a long name", long_name),
    ("a long name in Detailed", |s| {
        long_name(s);
        s.crew.detailed = true;
    }),
    ("a collapsed rail", |s| {
        crew::simple_scene(s);
        s.layout.record.rail_expanded = false;
    }),
];

fn paused(s: &mut State) {
    crew::simple_scene(s);
    s.crew.paused_until = Some(crate::ids::now_ms() as u64 + 86_400_000);
}

const LONG: &str = "Maximiliana Konstantinopoulou-Featherstonehaugh";

fn long_name(s: &mut State) {
    crew::simple_scene(s);
    s.layout.record.rail_width = model::shell_layout::RAIL_WIDTH.max;
    let mia = s.crew.members.iter_mut().find(|m| m.id == "mia").expect("Mia");
    mia.name = LONG.into();
}

#[test]
fn no_place_without_a_scene_draws_under_the_windows_buttons() {
    assert_clear(PLACES, WIDE);
    assert_clear(PLACES, NARROW);
}
