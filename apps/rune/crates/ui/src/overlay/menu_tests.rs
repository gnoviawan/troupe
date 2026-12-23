//! `Menu`'s guard on sibling submenus (the overlay `tests` drive the open/close behaviour) and its
//! panel look.

use rune::{Cx, El, Env, Runtime, col, el};

use super::menu::{Menu, MenuItem};
use super::{Placement, root};

struct S;

fn two_submenus(close: bool) {
    let t = theme::tokens("termul", true);
    let sub = |key: &'static str| {
        let menu = Menu::new(key).item(MenuItem::new("Row")).open(key == "a");
        if close { menu.on_close(|_: &mut S| {}) } else { menu }
    };
    let mut layer = Vec::new();
    let _ = Menu::new("view")
        .item(MenuItem::new("A").submenu(sub("a")))
        .item(MenuItem::new("B").submenu(sub("b")))
        .open(true)
        .build(&t, &mut layer, el());
}

#[test]
fn sibling_submenus_with_on_close_build() {
    two_submenus(true);
}

/// The Rail's View options had three submenus without `on_close`: hovering down the menu opened
/// each one over the last (QA N3). A debug build now refuses such a menu.
#[test]
#[should_panic(expected = "a submenu beside another needs Menu::on_close")]
fn sibling_submenus_without_on_close_are_refused_in_debug_builds() {
    two_submenus(false);
}

/// A panel menu near the window's bottom, its submenu open.
fn panel(_: &S, _: &mut Cx<S>) -> El {
    let t = theme::tokens("termul", true);
    let mut layer = Vec::new();
    let tools = (0..5).fold(Menu::new("tools").width(300.0).placement(Placement::RightEnd).open(true), |menu, n| {
        menu.item(MenuItem::new(format!("Tool {n}")).description("What it does"))
    });
    let menu = Menu::new("add")
        .width(256.0)
        .panel()
        .placement(Placement::TopStart)
        .item(MenuItem::new("Server").leading(el().size(20.0, 20.0)))
        .item(MenuItem::new("Needs sign-in").inset(20.0))
        .separator()
        .note("This chat still uses the servers it was started with, until you reload it.")
        .item(MenuItem::new("Tools").submenu(tools))
        .open(true)
        .build(t, &mut layer, el().key("opener").w(10.0).h(10.0));
    root(col().padding(20.0).pt(460.0).child(menu), layer)
}

fn rect(rt: &Runtime<S>, key: &str) -> [f32; 4] {
    rt.presented(key).unwrap_or_else(|| panic!("{key} is not drawn")).0
}

fn words(rt: &Runtime<S>, words: &str) -> [f32; 4] {
    rt.elements().into_iter().find(|e| e.text.as_deref().is_some_and(|t| t.starts_with(words))).unwrap_or_else(|| panic!("no {words}")).rect
}

fn drawn() -> Runtime<S> {
    let mut rt = Runtime::new(S, panel, (800.0, 600.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.0);
    rt
}

#[test]
fn a_panel_menu_insets_its_lines_with_its_text() {
    let rt = drawn();
    let (menu, line) = (rect(&rt, "add-menu"), rect(&rt, "sep2"));
    assert_eq!(line[0] - menu[0], 16.0);
    assert_eq!(line[2], menu[2] - 32.0);
    assert_eq!(words(&rt, "Needs sign-in")[0], words(&rt, "Server")[0], "an inset row lines up with the row it is about");
    assert!(words(&rt, "This chat")[3] >= 32.0, "a note wraps");
}

#[test]
fn a_right_end_submenu_stands_on_its_parents_bottom() {
    let rt = drawn();
    let (menu, tools) = (rect(&rt, "add-menu"), rect(&rt, "tools-menu"));
    let near = |a: f32, b: f32| (a - b).abs() <= 1.0;
    assert!(near(tools[1] + tools[3], menu[1] + menu[3]), "bottoms in line: {tools:?} {menu:?}");
    assert!(near(tools[0], menu[0] + menu[2] + 4.0));
    assert_eq!((rect(&rt, "tools-item0")[3], rect(&rt, "add-item0")[3]), (44.0, 32.0), "a second line makes a taller row");
}

#[test]
fn a_submenu_too_wide_for_either_side_stays_in_the_window() {
    let mut rt = Runtime::new(S, panel, (416.0, 700.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.0);
    let tools = rect(&rt, "tools-menu");
    assert!(tools[0] >= 8.0 && tools[0] + tools[2] <= 408.0, "{tools:?}");
}

#[test]
fn a_picked_rows_description_reads_on_its_fill() {
    fn view(_: &S, _: &mut Cx<S>) -> El {
        let mut layer = Vec::new();
        let menu = Menu::new("mode")
            .item(MenuItem::new("Default").description("Asks first").picked(true))
            .item(MenuItem::new("Plan").description("Changes nothing").picked(false))
            .open(true)
            .build(theme::tokens("termul", false), &mut layer, el().key("opener").w(10.0).h(10.0));
        root(col().padding(20.0).child(menu), layer)
    }
    let mut rt = Runtime::new(S, view, (400.0, 300.0), Env::new(false, 1.0));
    rt.frame(0.0);
    let ink = |words: &str| rt.elements().into_iter().find(|e| e.text.as_deref() == Some(words)).and_then(|e| e.text_color).expect("drawn");
    let c = &theme::tokens("termul", false).colors;
    let picked = c.popover.mix(c.foreground, super::menu::MENU_PICKED).luminance();
    assert!((picked + 0.05) / (ink("Asks first").luminance() + 0.05) >= 4.5);
    assert_eq!((ink("Asks first"), ink("Changes nothing")), (c.foreground, c.muted_foreground));
}
