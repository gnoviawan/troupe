//! The window's own buttons (minimize, maximize, close) lie over the view at its top right corner:
//! on Windows, and on a Linux desktop that leaves the frame to the app, which can also have them at
//! the top left. No screen may have words or a control under them, whatever the page, the panel, the
//! rail or the window's width.

use rune::{ElementInfo, Runtime, TitlebarAction};
use ui::composer::view::AttachAct;
use ui::composer::viewer::VIEWER;
use ui::markdown::{TABLE_ZOOM, ZoomedDiagram, ZoomedTable};

use crate::composer::Host;
use crate::composer_attach::ReadFile;
use crate::crew::about_state::AboutTab;
use crate::tests::{present, runtime_with, tap};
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
    in_window(s, size, |insets| insets.trailing = BUTTONS)
}

/// `scene` in a wide window with the buttons at its left, beside a rail `rail` wide or, without a
/// width, a folded one.
fn with_buttons_at_the_left(scene: Scene, rail: Option<f64>) -> Runtime<State> {
    let mut s = State::default();
    scene(&mut s);
    s.layout.record.rail_expanded = rail.is_some();
    if let Some(width) = rail {
        s.layout.record.rail_width = width;
    }
    in_window(s, WIDE, |insets| insets.leading = BUTTONS)
}

fn in_window(
    s: State,
    size: (f32, f32),
    place: impl FnOnce(&mut rune::ChromeInsets),
) -> Runtime<State> {
    let mut rt = runtime_with(s, size);
    let mut insets = rune::ChromeInsets::default();
    insets.height = BAND;
    place(&mut insets);
    rt.set_chrome_insets(insets);
    land(&mut rt);
    rt
}

fn land(rt: &mut Runtime<State>) {
    for _ in 0..12 {
        rt.frame(0.1);
    }
}

fn named(e: &ElementInfo) -> String {
    let words = [&e.key, &e.text, &e.label]
        .into_iter()
        .flatten()
        .find(|words| !words.is_empty());
    format!("{} ({})", words.unwrap_or(&e.path), e.role)
}

/// The words and controls `rt` draws under the buttons.
fn under_buttons(rt: &Runtime<State>, (width, _): (f32, f32)) -> Vec<ElementInfo> {
    in_band(rt, |_, right| right > width - BUTTONS)
}

/// The words and controls in the window's top band whose left and right edge `is_under` picks.
fn in_band(rt: &Runtime<State>, is_under: impl Fn(f32, f32) -> bool) -> Vec<ElementInfo> {
    const DRAWN: [&str; 12] = [
        "button", "tab", "link", "menuitem", "switch", "checkbox", "radio", "textbox", "combobox",
        "slider", "icon", "image",
    ];
    rt.elements()
        .into_iter()
        // The stand-in a snapshot scene draws for the buttons themselves.
        .filter(|e| !e.exiting && !e.path.contains("scene-caption-buttons"))
        .filter(|e| {
            let words = e
                .text
                .as_deref()
                .is_some_and(|text| !text.trim().is_empty());
            // A scroller can take the focus and is no control.
            let scroller = e.rect[2] > BUTTONS && e.rect[3] > 2.0 * BAND;
            let control = DRAWN.contains(&e.role) || (e.focusable && !scroller);
            words || (control && !is_pane(e))
        })
        .filter(|e| {
            let [x, y, w, h] = e.visible;
            e.opacity > 0.01 && w > 0.0 && h > 0.0 && is_under(x, x + w) && y < BAND
        })
        .collect()
}

/// A whole pane of Code's workspace, `pane-<uuid>`: pressing it only makes it the active one. Its
/// tab bar and what is in it are elements of their own, and are checked.
fn is_pane(e: &ElementInfo) -> bool {
    let id = e.key.as_deref().and_then(|key| key.strip_prefix("pane-"));
    id.is_some_and(|id| id.len() == 36)
}

fn assert_clear(places: impl IntoIterator<Item = (&'static str, Scene)>, size: (f32, f32)) {
    let mut found = Vec::new();
    for (name, scene) in places {
        let rt = with_buttons(scene, size);
        let under = under_buttons(&rt, size);
        found.extend(under.iter().map(|e| format!("{name}: {}", named(e))));
    }
    assert!(
        found.is_empty(),
        "{} under the window's buttons at {size:?}:\n{}",
        found.len(),
        found.join("\n")
    );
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
const PLACES: [(&str, Scene); 16] = [
    ("About, Job", |s| about(s, AboutTab::Job)),
    ("About, Brain", |s| about(s, AboutTab::Brain)),
    ("About, Abilities", |s| about(s, AboutTab::Abilities)),
    ("About, Routines", |s| about(s, AboutTab::Routines)),
    ("About, Initiative", |s| about(s, AboutTab::Initiative)),
    ("About, Memory and files", |s| about(s, AboutTab::Memory)),
    ("Edit name and face", |s| {
        crew::about_scene(s);
        s.edit_crew_member(Some("mia"));
        assert!(s.crew_ui.editor.is_some(), "the form is open");
    }),
    ("a chat that is no member's", |s| {
        crew::simple_scene(s);
        s.open_crew_chat("run-sweep");
    }),
    ("a member who left", |s| {
        crew::simple_scene(s);
        s.crew.members.clear();
    }),
    ("a paused crew", paused),
    ("a read-only crew", |s| {
        crew::simple_scene(s);
        s.crew.read_only = true;
        s.crew.read_only_reason = Some(
            "This crew record was written by a newer Troupe, so this one can only show it to you."
                .into(),
        );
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
    ("a table of a chat over the whole window", |s| {
        crew::simple_scene(s);
        let table = "| a |\n| - |\n| b |\n";
        s.session.chat.zoomed_table = Some(ZoomedTable {
            src: table.into(),
            drawn: table.into(),
        });
        s.session.chat.zoomed_session = Some("crew-mia".into());
        s.overlays.open(TABLE_ZOOM);
    }),
    ("a diagram of a chat over the whole window", |s| {
        crew::simple_scene(s);
        let open = crate::chat_diagrams::hooks(s, Some("crew-mia"), None).open;
        open(
            s,
            ZoomedDiagram::new("graph TD\n  A[Start] --> B[End]\n".into()),
        );
    }),
];

/// A window as narrow as a phone gets the phone's layout, with the buttons over it all the same.
const SLIM: (f32, f32) = (700.0, 900.0);
const SLIM_PLACES: [(&str, Scene); 7] = [
    ("Today", crew::members_scene),
    ("a member's chat", crew::simple_scene),
    ("a group", crew::group_chat_scene),
    ("the Crew page", |s| {
        crew::simple_scene(s);
        s.open_phone_people();
    }),
    ("Code's navigation", |s| {
        *s = crate::tests::loaded();
        s.overlays.open(crate::DRAWER);
    }),
    ("the Files sheet", |s| {
        *s = crate::tests::loaded();
        s.overlays.open(ui::explorer::FILES);
    }),
    ("the preview of an attached image", |s| {
        *s = crate::tests::loaded();
        s.install_new_chat("chat-1", "agent-1");
        let agent =
            serde_json::json!({ "capabilities": { "promptCapabilities": { "image": true } } });
        s.session.chat.acp.agents.insert("agent-1".into(), agent);
        let host = Host::Chat("chat-1".into());
        let image = ReadFile {
            name: "shop.png".into(),
            mime: Some("image/png".into()),
            size: 4,
            bytes: vec![1; 4],
        };
        s.attach_files(&host, vec![image]);
        s.composer_attachment(&host, AttachAct::View(0));
        assert!(s.overlays.is_open(VIEWER), "the preview is open");
    }),
];

/// The smallest desktop layout, where a dialog in the middle is wide enough to reach the buttons.
const SMALL: (f32, f32) = (800.0, 600.0);
const DIALOGS: [(&str, Scene); 3] = [
    ("the routine dialog", crew::dialog_new_scene),
    ("the new group dialog", crew::group_new_scene),
    ("Pause everyone", crew::pause_scene),
];

/// Pages of Crew and Code, which each have a rail of their own.
const RAILS: [(&str, Scene, &str); 6] = [
    ("Today", crew::members_scene, "crew-rail-toggle"),
    ("a member's chat", crew::simple_scene, "crew-rail-toggle"),
    ("a group", crew::group_chat_scene, "crew-rail-toggle"),
    ("Schedule", crew::schedule_scene, "crew-rail-toggle"),
    ("Approvals", crew::approval_settings_scene, "crew-settings-back"),
    ("Code", crate::rail_archive::archived_scene, "rail-toggle"),
];

/// Every width a rail can have, and folded.
#[test]
fn nothing_is_under_buttons_at_the_left_whatever_the_rail() {
    let mut found = Vec::new();
    for (name, scene, first) in RAILS {
        for rail in [None, Some(180.0), Some(208.0), Some(248.0), Some(360.0)] {
            let rt = with_buttons_at_the_left(scene, rail);
            let under = in_band(&rt, |left, _| left < BUTTONS);
            found.extend(under.iter().map(|e| format!("{name}, {rail:?}: {}", named(e))));
            assert!(present(&rt, first), "{name}, {rail:?}: {first}");
        }
    }
    assert!(found.is_empty(), "{} under the window's buttons:\n{}", found.len(), found.join("\n"));
}

/// The row over the frame, which a narrow rail needs, comes and goes once: when the drag ends.
#[test]
fn a_rail_that_is_dragged_does_not_move_the_frame_up_and_down() {
    let has_row = |rt: &Runtime<State>| present(rt, "titlebar-band");
    for (from, by) in [(248.0, -88.0), (180.0, 88.0)] {
        let mut rt = with_buttons_at_the_left(crate::rail_archive::archived_scene, Some(from));
        let before = has_row(&rt);
        assert_eq!(before, by > 0.0, "{from}");
        let [x, y, w, h] = shown(&rt, "rail-resize").rect;
        let (x, y) = (x + w / 2.0, y + h / 2.0);
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        for step in 1..=8 {
            rt.pointer_move(x + by * step as f32 / 8.0, y);
            rt.frame(0.016);
            assert_eq!(has_row(&rt), before, "{from} by {by}, step {step}");
        }
        assert!(rt.state.drag_width.is_some(), "the rail follows the pointer");
        rt.pointer_up(x + by, y);
        land(&mut rt);
        assert_eq!(has_row(&rt), !before, "{from} by {by}");
    }
}

#[test]
fn a_folded_rail_beside_the_buttons_opens_again() {
    for (name, scene, toggle) in RAILS {
        if !toggle.ends_with("rail-toggle") {
            continue;
        }
        let mut rt = with_buttons_at_the_left(scene, None);
        let [x, _, w, _] = shown(&rt, toggle).rect;
        assert!(x >= 0.0 && x + w <= ui::shell::COLLAPSED_RAIL, "{name}: in the rail");
        tap(&mut rt, toggle);
        land(&mut rt);
        assert!(rt.state.layout.record.rail_expanded, "{name}");
        tap(&mut rt, toggle);
        land(&mut rt);
        assert!(!rt.state.layout.record.rail_expanded, "{name}: and folds");
    }
}

/// With the buttons on the other side too: the control that opens the rail does not take the way to
/// Code with it.
#[test]
fn a_folded_crew_rail_has_its_control_and_the_mark() {
    for at_the_left in [false, true] {
        let folded: Scene = |s| {
            crew::simple_scene(s);
            s.layout.record.rail_expanded = false;
        };
        let mut rt = if at_the_left { with_buttons_at_the_left(folded, None) } else { with_buttons(folded, WIDE) };
        let (toggle, mark) = (shown(&rt, "crew-rail-toggle"), shown(&rt, "workspace-switch-mark"));
        assert!(toggle.rect[1] + toggle.rect[3] <= mark.rect[1], "one under the other");
        tap(&mut rt, "workspace-switch-mark");
        assert!(rt.state.overlays.is_open(crew::SWITCH_MENU));
    }
}

/// A rail too narrow for the workspace's name beside the buttons has the mark, which opens the same
/// menu.
#[test]
fn the_workspaces_name_gives_way_before_the_rails_control() {
    for rail in [180.0, 248.0, 360.0] {
        let rt = with_buttons_at_the_left(crew::simple_scene, Some(rail));
        let toggle = shown(&rt, "crew-rail-toggle");
        assert!(toggle.rect[0] + toggle.rect[2] <= rail as f32, "{rail}: {:?}", toggle.rect);
        let mark = shown(&rt, "workspace-switch-mark");
        assert!(mark.rect[0] + mark.rect[2] <= toggle.rect[0], "{rail}");
        if present(&rt, "workspace-switch-name") {
            let name = shown(&rt, "workspace-switch-name");
            assert!(name.rect[0] + name.rect[2] <= toggle.rect[0], "{rail}: {:?}", name.rect);
        }
    }
}

fn paused(s: &mut State) {
    crew::simple_scene(s);
    s.crew.paused_until = Some(crate::ids::now_ms() as u64 + 86_400_000);
}

const LONG: &str = "Maximiliana Konstantinopoulou-Featherstonehaugh";

fn long_name(s: &mut State) {
    crew::simple_scene(s);
    s.layout.record.rail_width = model::shell_layout::RAIL_WIDTH.max;
    let mia = s
        .crew
        .members
        .iter_mut()
        .find(|m| m.id == "mia")
        .expect("Mia");
    mia.name = LONG.into();
}

#[test]
fn no_place_without_a_scene_draws_under_the_windows_buttons() {
    assert_clear(PLACES, WIDE);
    assert_clear(PLACES, NARROW);
}

#[test]
fn a_window_as_narrow_as_a_phone_draws_nothing_under_the_windows_buttons() {
    assert_clear(SLIM_PLACES, SLIM);
}

#[test]
fn a_dialog_in_a_small_window_is_clear_of_the_windows_buttons() {
    assert_clear(DIALOGS, SMALL);
}

#[test]
fn what_is_in_a_pane_of_code_is_checked() {
    let mut s = State::default();
    crew::code_group_scene(&mut s);
    // Without the room for the buttons, the end of the tab bar is where they would be.
    let under = under_buttons(&runtime_with(s, WIDE), WIDE);
    let in_pane = |e: &&ElementInfo| e.role == "button" && e.path.contains("/pane-");
    assert!(
        under.iter().any(|e| in_pane(&e)),
        "{:?}",
        under.iter().map(named).collect::<Vec<_>>()
    );
    assert!(!under.iter().any(is_pane), "the pane itself is no control");
}

fn shown(rt: &Runtime<State>, key: &str) -> ElementInfo {
    let found = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting);
    found.unwrap_or_else(|| panic!("no element keyed {key}"))
}

fn words(rt: &Runtime<State>, words: &str) -> Option<ElementInfo> {
    rt.elements().into_iter().find(|e| {
        e.text.as_deref() == Some(words) && !e.exiting && e.rect[1] < BAND && e.rect[0] >= 180.0
    })
}

/// The bar's parts keep their order from left to right, and end before the buttons.
fn assert_in_a_row(parts: &[ElementInfo], width: f32) {
    let ends = parts
        .iter()
        .map(|e| (named(e), e.rect[0], e.rect[0] + e.rect[2]))
        .collect::<Vec<_>>();
    for pair in ends.windows(2) {
        assert!(
            pair[0].2 <= pair[1].1 + 0.5,
            "{} runs into {} at {width}: {ends:?}",
            pair[0].0,
            pair[1].0
        );
    }
    let last = ends.last().expect("parts");
    assert!(
        last.2 <= width - BUTTONS,
        "{} ends before the buttons at {width}: {ends:?}",
        last.0
    );
}

#[test]
fn a_long_name_shortens_before_a_control_gives_way() {
    for width in [800.0, 1024.0, 1440.0] {
        let rt = with_buttons(long_name, (width, 768.0));
        let name = words(&rt, LONG).expect("the name is in the bar");
        let parts = [
            name,
            shown(&rt, "crew-member-job"),
            shown(&rt, "crew-mode/0"),
            shown(&rt, "crew-mode/1"),
            shown(&rt, "crew-member-about"),
        ];
        assert!(
            parts[1..].iter().skip(1).all(|e| e.rect[2] >= 28.0),
            "every control keeps its size at {width}"
        );
        assert!(
            width > 1024.0 || parts[0].text_cut,
            "the name is cut at {width}"
        );
        assert_in_a_row(&parts, width);
    }
}

#[test]
fn about_is_an_icon_with_a_tooltip_where_its_words_have_no_room() {
    let wide = with_buttons(crew::simple_scene, WIDE);
    assert!(words(&wide, "About Mia").is_some(), "room for the words");
    let mut narrow = with_buttons(long_name, NARROW);
    let about = shown(&narrow, "crew-member-about");
    let says = format!("About {LONG}");
    assert_eq!(
        (about.label.as_deref(), about.help.as_deref()),
        (Some(says.as_str()), Some(says.as_str()))
    );
    assert!(words(&narrow, &says).is_none(), "an icon, not the words");
    tap(&mut narrow, "crew-member-about");
    assert!(present(&narrow, "crew-about-page"));
}

#[test]
fn a_group_keeps_its_controls_beside_the_buttons() {
    let rt = with_buttons(crew::group_chat_scene, WIDE);
    let title = words(&rt, "About this group").expect("the panel's title");
    assert!(!title.text_cut, "the title is whole beside the buttons");
    assert_in_a_row(&[title, shown(&rt, "crew-group-panel")], WIDE.0);
    let rt = with_buttons(crew::group_panel_closed_scene, WIDE);
    assert_in_a_row(&[shown(&rt, "crew-mode/0"), shown(&rt, "crew-mode/1"), shown(&rt, "crew-group-panel")], WIDE.0);
    let rt = with_buttons(crew::group_chat_scene, NARROW);
    assert!(!present(&rt, "crew-group-side"), "no room for the panel");
    assert_in_a_row(
        &[
            shown(&rt, "crew-group-about"),
            shown(&rt, "crew-mode/0"),
            shown(&rt, "crew-mode/1"),
        ],
        NARROW.0,
    );
}

#[test]
fn the_paused_banner_is_under_the_bar() {
    let rt = with_buttons(paused, WIDE);
    let banner = shown(&rt, "crew-record-banner");
    assert!(banner.rect[1] >= BAND, "{:?}", banner.rect);
}

/// What the second of two quick presses at `(x, y)` asks of the window.
fn double_press(rt: &mut Runtime<State>, x: f32, y: f32) -> Option<TitlebarAction> {
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.take_titlebar_action();
    rt.pointer_down(x, y);
    let action = rt.take_titlebar_action();
    rt.pointer_up(x, y);
    action
}

/// Pages whose bar has free room just left of its last control, or of the buttons.
#[test]
fn a_double_press_in_the_free_part_of_the_bar_maximizes_the_window() {
    let pages: [(&str, Scene, Option<&str>); 9] = [
        ("Today", crew::members_scene, Some("crew-pause-all-open")),
        (
            "Schedule",
            crew::schedule_scene,
            Some("crew-schedule-view/0"),
        ),
        ("Activity", crew::activity_scene, None),
        ("Approvals", crew::approval_settings_scene, None),
        ("Initiative", crew::initiative_settings_scene, None),
        ("Apps", crew::apps_scene, None),
        ("a member's chat", crew::simple_scene, Some("crew-mode/0")),
        ("About", crew::about_scene, None),
        ("the hire form", crew::hire_scene, None),
    ];
    for (page, scene, control) in pages {
        let mut rt = with_buttons(scene, WIDE);
        let end = control.map_or(WIDE.0 - BUTTONS, |key| shown(&rt, key).rect[0]);
        assert_eq!(
            double_press(&mut rt, end - 24.0, BAND / 2.0),
            Some(TitlebarAction::DoubleClick),
            "{page}"
        );
    }
}

#[test]
fn a_double_press_on_the_group_panels_title_maximizes_the_window() {
    let mut rt = with_buttons(crew::group_chat_scene, WIDE);
    let title = words(&rt, "About this group").expect("the panel's title");
    assert_eq!(
        double_press(&mut rt, title.rect[0] + 20.0, BAND / 2.0),
        Some(TitlebarAction::DoubleClick)
    );
}

#[test]
fn without_the_buttons_the_bar_reaches_the_windows_edge() {
    let mut s = State::default();
    crew::simple_scene(&mut s);
    let rt = runtime_with(s, WIDE);
    let about = shown(&rt, "crew-member-about");
    assert_eq!(about.rect[0] + about.rect[2], WIDE.0 - 16.0);
}
