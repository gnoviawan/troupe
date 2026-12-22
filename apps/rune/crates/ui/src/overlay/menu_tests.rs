//! `Menu`'s guard on sibling submenus (the overlay `tests` drive the open/close behaviour).

use rune::el;

use super::menu::{Menu, MenuItem};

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

struct Look {
    picker: bool,
    touch: bool,
}

fn one_row(s: &Look, _: &mut rune::Cx<Look>) -> rune::El {
    let t = theme::tokens("termul", true);
    let menu = Menu::new("m").item(MenuItem::new("Row")).width(200.0).touch(s.touch).open(true).on_close(|_: &mut Look| {});
    let menu = if s.picker { menu.picker() } else { menu };
    let mut layer = Vec::new();
    let trigger = menu.build(t, &mut layer, el().w(40.0).h(20.0));
    super::root(trigger, layer)
}

#[test]
fn a_pickers_rows_have_the_model_panels_measures() {
    // The row's height, and how far it sits inside the menu.
    let measure = |picker, touch| {
        let mut rt = rune::Runtime::new(Look { picker, touch }, one_row, (400.0, 400.0), rune::Env::new(true, 1.0));
        for _ in 0..60 {
            rt.frame(1.0 / 60.0);
        }
        let rect = |key: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).expect(key).rect;
        let (menu, row) = (rect("m-menu"), rect("m-item0"));
        (row[3], row[0] - menu[0])
    };
    assert_eq!(measure(true, false), (28.0, 7.0), "28 px rows, 6 px inside the 1 px border");
    assert_eq!(measure(true, true).0, 44.0, "a finger's row");
    assert_eq!(measure(false, false), (32.0, 5.0), "an action menu keeps its own");
}
