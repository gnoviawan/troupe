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
