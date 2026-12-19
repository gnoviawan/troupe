//! `ContentTabs`: pointer selection, visible count badges, horizontal overflow and the
//! WAI-ARIA manual-activation keyboard contract (arrows move focus only; Enter/Space select).

use rune::{col, Cx, El, Env, Key, KeyEvent, Mods, Runtime};

use super::content_tabs::{ContentTab, ContentTabs};

#[derive(Default)]
struct S {
    selected: usize,
}

fn view(s: &S, _: &mut Cx<S>) -> El {
    let t = theme::tokens("termul", true);
    let tabs = [
        ContentTab::new("Overview"),
        ContentTab::new("Memory").count(3),
        ContentTab::new("Runs"),
    ];
    col()
        .w(360.0)
        .child(ContentTabs::new("About sections", &tabs, s.selected).build(
            t,
            "about",
            |s: &mut S, i| s.selected = i,
        ))
}

fn many_view(s: &S, _: &mut Cx<S>) -> El {
    let t = theme::tokens("termul", true);
    let tabs: Vec<ContentTab> = (0..12)
        .map(|i| ContentTab::new(format!("Long section title {i}")))
        .collect();
    col()
        .w(180.0)
        .child(ContentTabs::new("Many sections", &tabs, s.selected).build(
            t,
            "many",
            |s: &mut S, i| s.selected = i,
        ))
}

fn runtime() -> Runtime<S> {
    let mut rt = Runtime::new(S::default(), view, (420.0, 100.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn press(rt: &mut Runtime<S>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.016);
}

fn focused(rt: &Runtime<S>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused)
        .and_then(|e| e.key)
}

fn tap(rt: &mut Runtime<S>, key: &str) {
    let (x, y) = rt
        .find(key)
        .unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
}

#[test]
fn arrows_move_focus_without_selecting_and_enter_or_space_select() {
    let mut rt = runtime();
    press(&mut rt, Key::Tab);
    assert_eq!(focused(&rt).as_deref(), Some("about/0"));

    press(&mut rt, Key::Right);
    assert_eq!(focused(&rt).as_deref(), Some("about/1"));
    assert_eq!(
        rt.state.selected, 0,
        "arrowing only moves focus in a manual-activation tablist"
    );

    press(&mut rt, Key::Text(" ".into()));
    assert_eq!(rt.state.selected, 1, "Space selects the focused tab");

    press(&mut rt, Key::Right);
    assert_eq!(focused(&rt).as_deref(), Some("about/2"));
    assert_eq!(rt.state.selected, 1, "the next arrow still does not select");

    press(&mut rt, Key::Enter);
    assert_eq!(rt.state.selected, 2, "Enter selects the focused tab");

    press(&mut rt, Key::Left);
    assert_eq!(focused(&rt).as_deref(), Some("about/1"));
    assert_eq!(rt.state.selected, 2);
}

#[test]
fn pointer_press_selects_a_tab() {
    let mut rt = runtime();
    tap(&mut rt, "about/2");
    assert_eq!(rt.state.selected, 2);
}

#[test]
fn count_badges_and_the_active_underline_are_drawn() {
    let rt = runtime();
    let t = theme::tokens("termul", true);
    let elements = rt.elements();
    assert!(
        elements.iter().any(|e| e.text.as_deref() == Some("3")),
        "the optional count badge is visible"
    );
    assert!(
        elements
            .iter()
            .any(|e| e.fill == t.colors.foreground && (e.rect[3] - 1.5).abs() < 0.01),
        "the active tab draws its 1.5 px foreground underline",
    );
    let active = elements
        .iter()
        .find(|e| e.key.as_deref() == Some("about/0"))
        .expect("the selected tab");
    assert_eq!(active.role, "tab");
    assert!(
        active.item_selected,
        "the selected tab reports its selected state"
    );
}

#[test]
fn overflow_scrolls_horizontally_instead_of_shrinking_tabs() {
    let mut rt = Runtime::new(S::default(), many_view, (180.0, 100.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let strip = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("many"))
        .expect("the strip");
    assert_eq!(
        strip.scroll_axes,
        [true, false],
        "the strip is a horizontal-only scroll viewport"
    );
    assert!(strip.clips, "overflow is clipped inside the strip");
    let strip_rect = strip.rect;
    let before = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("many/0"))
        .expect("the first tab")
        .rect[0];
    rt.wheel_xy(
        strip_rect[0] + strip_rect[2] / 2.0,
        strip_rect[1] + strip_rect[3] / 2.0,
        0.0,
        -120.0,
    );
    for _ in 0..3 {
        rt.frame(1.0 / 60.0);
    }
    let after = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("many/0"))
        .expect("the first tab")
        .rect[0];
    assert!(
        after < before,
        "a wheel over the overflow scrolls tabs sideways: {before} -> {after}"
    );
}
