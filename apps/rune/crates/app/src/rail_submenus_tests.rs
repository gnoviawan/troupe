//! The rail project menu's submenus (Default shell, Move to group) open on hover and one at a
//! time, as Radix's `ContextMenuSub` does in React's `ProjectContextMenuContent`.

use rune::Runtime;

use crate::State;
use crate::rail::*;
use crate::tests::runtime_at;

fn project_menu() -> Runtime<State> {
    let mut rt = runtime_at((1280.0, 800.0));
    rt.update_if(|s, _| {
        s.settings_ui.shells = Some(vec![model::settings::project::Shell { name: "bash".into(), path: "/bin/bash".into(), display_name: "Bash".into() }]);
        true
    });
    rt.frame(0.016);
    let (x, y) = rt.find("project-item-p-b").expect("the project row");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(0.016);
    rt.frame(0.032);
    assert_eq!(rt.state.overlays.top(), Some(PROJECT_MENU));
    rt
}

/// The key of the project menu's row named `label`.
fn row_key(rt: &Runtime<State>, label: &str) -> String {
    rt.elements()
        .into_iter()
        .find(|e| e.label.as_deref() == Some(label) && e.key.as_deref().is_some_and(|k| k.starts_with("project-menu-item")) && !e.exiting)
        .and_then(|e| e.key)
        .unwrap_or_else(|| panic!("no project menu row {label}"))
}

fn rest_on(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.pointer_move(x, y);
    rt.frame(0.0);
    rt.frame(0.12);
    rt.frame(0.016);
}

fn open_subs(rt: &Runtime<State>) -> Vec<&str> {
    rt.state.overlays.keys().iter().map(String::as_str).filter(|k| *k == SHELL_MENU || *k == MOVE_MENU).collect()
}

#[test]
fn hovering_the_project_menus_submenu_rows_opens_one_submenu_at_a_time() {
    let mut rt = project_menu();
    let (shell, moves, settings) = (row_key(&rt, "Default shell"), row_key(&rt, "Move to group"), row_key(&rt, "Settings"));
    rest_on(&mut rt, &shell);
    assert_eq!(open_subs(&rt), [SHELL_MENU], "resting on Default shell opens its submenu");
    rest_on(&mut rt, &moves);
    assert_eq!(open_subs(&rt), [MOVE_MENU], "Move to group replaces it: never two submenus at once");
    rest_on(&mut rt, &settings);
    assert!(open_subs(&rt).is_empty(), "resting on a plain row closes the open submenu");
    assert_eq!(rt.state.overlays.top(), Some(PROJECT_MENU), "and the project menu stays open");
}

/// QA 2026-12-20: on a right-click menu, closing one submenu (Move to group → Default shell)
/// dropped the press point, so the still-open project menu jumped under the row's "…".
#[test]
fn swapping_submenus_keeps_a_right_click_menu_where_it_opened() {
    let mut rt = project_menu();
    let menu_at = |rt: &Runtime<State>| {
        rt.elements().into_iter().find(|e| e.key.as_deref() == Some("project-menu-menu") && !e.exiting).expect("the project menu").rect
    };
    let before = menu_at(&rt);
    let (shell, moves, settings) = (row_key(&rt, "Default shell"), row_key(&rt, "Move to group"), row_key(&rt, "Settings"));
    rest_on(&mut rt, &moves);
    rest_on(&mut rt, &shell);
    assert_eq!(open_subs(&rt), [SHELL_MENU]);
    rest_on(&mut rt, &settings);
    assert!(open_subs(&rt).is_empty());
    let after = menu_at(&rt);
    assert_eq!((after[0], after[1]), (before[0], before[1]), "the menu stays at the press point");
    assert!(rt.state.rail.at.is_some(), "the press point is kept while the project menu is open");
}
