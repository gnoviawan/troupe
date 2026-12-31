use client::terminal::{Command, Output};
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::json;
use troupe_protocol::terminal::WebTerminalRequestType;

use super::{RENAME_FIELD, Section, rows};
use crate::term_close::KEY as CLOSE_KEY;
use crate::State;
use crate::tests::{present, tap};

/// Spawn reply `call` makes `id` a live terminal tab in the active pane.
fn spawned(s: &mut State, call: u64, id: &str) {
    let pane = s.session.workspace.tree().active_pane_id.clone();
    s.session.terms.sessions.spawn(call, "p-a", Some(pane));
    s.terminal_output(Output::Reply {
        call,
        result: Ok(json!({ "id": id, "shell": "bash", "cwd": "/a", "pid": 10, "cols": 40, "rows": 20, "claim": "c" })),
    });
}

/// A phone showing project `p-a` with the drawer open on its Terminals section.
fn drawer(terminals: &[&str]) -> Runtime<State> {
    let mut s = crate::tests::showing_alpha();
    s.apply(client::ws::Output::Reply { call: 8, result: Ok(None) });
    s.apply(client::ws::Output::Reply { call: 9, result: Ok(None) });
    for (i, id) in terminals.iter().enumerate() {
        spawned(&mut s, 41 + i as u64, id);
    }
    s.overlays.open(crate::DRAWER);
    let mut rt = Runtime::new(s, crate::view, (390.0, 844.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    tap(&mut rt, "drawer-tab-terminals");
    rt
}

fn spawns(rt: &Runtime<State>) -> usize {
    rt.state.session.terms.sent.iter().filter(|c| matches!(c, Command::Call { kind: WebTerminalRequestType::Spawn, .. })).count()
}

#[test]
fn the_terminals_tab_lists_the_open_terminals_and_offers_a_new_one() {
    let mut rt = drawer(&["pty-1", "pty-2"]);
    assert_eq!(rt.state.phone.section, Section::Terminals);
    let tabs: Vec<String> = rows(&rt.state).into_iter().map(|r| r.terminal).collect();
    assert_eq!(tabs, ["pty-1", "pty-2"]);
    for r in rows(&rt.state) {
        assert!(present(&rt, &format!("drawer-terminal-{}", r.tab)), "a row for {}", r.terminal);
    }
    assert!(!present(&rt, "drawer-search"), "the chat search is the Chats section's");
    assert!(!present(&rt, "drawer-new-chat"));
    let before = spawns(&rt);
    tap(&mut rt, "drawer-new-terminal");
    assert_eq!(spawns(&rt), before + 1, "New terminal opens a shell");
    assert!(!rt.state.overlays.is_open(crate::DRAWER), "and the drawer closes");
}

#[test]
fn a_project_without_terminals_says_so() {
    let mut rt = drawer(&[]);
    assert!(present(&rt, "drawer-terminals"));
    assert!(rows(&rt.state).is_empty());
    tap(&mut rt, "drawer-tab-chats");
    assert!(present(&rt, "drawer-search"), "Chats brings the search back");
    assert!(present(&rt, "drawer-new-chat"));
}

#[test]
fn a_row_shows_its_terminal_renames_it_and_closes_it() {
    let mut rt = drawer(&["pty-1", "pty-2"]);
    let first = rows(&rt.state).remove(0);
    tap(&mut rt, &format!("drawer-terminal-{}", first.tab));
    let active = rt.state.session.workspace.tree().active_pane_id.clone();
    let shown = model::workspace::leaves(rt.state.session.workspace.root())
        .into_iter()
        .find(|l| l.id == active)
        .and_then(|l| l.active_tab_id.clone());
    assert_eq!(shown.as_deref(), Some(first.tab.as_str()), "the row's tab shows");
    assert!(!rt.state.overlays.is_open(crate::DRAWER));

    rt.update_if(|s, _| {
        s.overlays.open(crate::DRAWER);
        true
    });
    rt.frame(0.1);
    tap(&mut rt, "drawer-terminal-rename-pty-1");
    assert!(present(&rt, RENAME_FIELD), "the inline field opens");
    let select_all = KeyEvent { key: Key::Command('a'), mods: Mods::default() };
    rt.key(select_all);
    for ch in "build".chars() {
        rt.key(KeyEvent { key: Key::Text(ch.to_string()), mods: Mods::default() });
    }
    rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    rt.frame(0.2);
    assert_eq!(rt.state.session.terms.names.get("pty-1").map(String::as_str), Some("build"));
    assert!(!present(&rt, RENAME_FIELD));

    tap(&mut rt, "drawer-terminal-rename-pty-1");
    rt.key(KeyEvent { key: Key::Text("x".into()), mods: Mods::default() });
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    rt.frame(0.3);
    assert_eq!(rt.state.session.terms.names.get("pty-1").map(String::as_str), Some("build"), "Escape keeps the name");
    assert!(rt.state.phone.rename.is_none());

    rt.state.reap_closed_tabs();
    rt.state.session.terms.sent.clear();
    tap(&mut rt, &format!("drawer-terminal-close-{}", first.tab));
    assert_eq!(rows(&rt.state).len(), 2, "confirmTerminalClose is on by default: nothing closed yet");
    assert!(present(&rt, "close-terminal-dialog"), "Close Terminal asks");
    assert!(!rt.state.overlays.is_open(crate::DRAWER), "and the drawer gets out of its way");
    rt.update_if(|s, _| {
        s.confirm_terminal_close();
        true
    });
    rt.frame(0.4);
    let left: Vec<String> = rows(&rt.state).into_iter().map(|r| r.terminal).collect();
    assert_eq!(left, ["pty-2"], "the row's tab closed");
    rt.state.reap_closed_tabs();
    assert!(
        rt.state.session.terms.sent.iter().any(|c| matches!(c, Command::Call { kind: WebTerminalRequestType::Kill, payload, .. } if payload["terminalId"] == "pty-1")),
        "and its shell went with it"
    );
}

#[test]
fn a_blank_rename_keeps_the_old_name() {
    let mut s = crate::tests::showing_alpha();
    s.session.terms.names.insert("pty-1".into(), "Terminal 1".into());
    s.phone.rename = Some(("pty-1".into(), rune::TextEdit::new("   ")));
    s.drawer_end_rename(true);
    assert_eq!(s.session.terms.names.get("pty-1").map(String::as_str), Some("Terminal 1"));
}

#[test]
fn the_drawer_opens_on_the_section_of_the_active_tab() {
    let mut rt = drawer(&["pty-1"]);
    rt.update_if(|s, _| {
        s.close(crate::DRAWER);
        s.phone.section = Section::Chats;
        true
    });
    rt.frame(0.2);
    tap(&mut rt, "phone-menu");
    assert_eq!(rt.state.phone.section, Section::Terminals, "a terminal shows, so Terminals is preselected");
}

#[test]
fn a_row_leaves_the_quick_chat_view_to_show_its_terminal() {
    let mut rt = drawer(&["pty-1"]);
    rt.update_if(|s, _| {
        s.new_chat.quick = Some(crate::new_chat::QuickView::Launcher);
        true
    });
    let first = rows(&rt.state).remove(0);
    tap(&mut rt, &format!("drawer-terminal-{}", first.tab));
    assert!(rt.state.new_chat.quick.is_none(), "the terminal is no longer hidden");
}

fn active(s: &State) -> (String, Option<String>) {
    let pane = s.session.workspace.tree().active_pane_id.clone();
    let tab = model::workspace::leaves(s.session.workspace.root()).into_iter().find(|l| l.id == pane).and_then(|l| l.active_tab_id.clone());
    (pane, tab)
}

#[test]
fn an_open_rename_is_kept_when_another_drawer_action_happens() {
    let typed = |rt: &mut Runtime<State>, name: &str| {
        tap(rt, "drawer-terminal-rename-pty-1");
        rt.key(KeyEvent { key: Key::Command('a'), mods: Mods::default() });
        for ch in name.chars() {
            rt.key(KeyEvent { key: Key::Text(ch.to_string()), mods: Mods::default() });
        }
    };
    // Switching section.
    let mut rt = drawer(&["pty-1", "pty-2"]);
    typed(&mut rt, "one");
    tap(&mut rt, "drawer-tab-chats");
    assert_eq!(rt.state.session.terms.names.get("pty-1").map(String::as_str), Some("one"));
    // Another row's tap.
    tap(&mut rt, "drawer-tab-terminals");
    typed(&mut rt, "two");
    let second = rows(&rt.state).remove(1);
    tap(&mut rt, &format!("drawer-terminal-{}", second.tab));
    assert_eq!(rt.state.session.terms.names.get("pty-1").map(String::as_str), Some("two"));
    // Closing the drawer.
    rt.update_if(|s, _| {
        s.open_drawer();
        true
    });
    rt.frame(0.5);
    typed(&mut rt, "three");
    tap(&mut rt, "drawer-close");
    assert_eq!(rt.state.session.terms.names.get("pty-1").map(String::as_str), Some("three"));
    assert!(rt.state.phone.rename.is_none());
}

#[test]
fn closing_a_terminal_that_is_not_shown_keeps_the_active_tab_and_off_skips_the_confirm() {
    let mut rt = drawer(&["pty-1", "pty-2"]);
    rt.update_if(|s, _| {
        s.set_setting("confirmTerminalClose", json!(false));
        true
    });
    rt.frame(0.2);
    let before = active(&rt.state);
    let first = rows(&rt.state).remove(0);
    assert_ne!(before.1.as_deref(), Some(first.tab.as_str()), "pty-2, opened last, shows");
    tap(&mut rt, &format!("drawer-terminal-close-{}", first.tab));
    assert!(!present(&rt, "close-terminal-dialog"), "the setting is off: no confirm");
    assert_eq!(rows(&rt.state).len(), 1);
    assert_eq!(active(&rt.state), before, "the active pane and tab did not move");
    assert!(rt.state.overlays.is_open(crate::DRAWER), "with nothing to hand off to, the drawer stays");
}

#[test]
fn dont_ask_again_turns_the_setting_off_and_cancel_keeps_the_terminal() {
    let mut rt = drawer(&["pty-1"]);
    let tab = rows(&rt.state).remove(0).tab;
    rt.update_if(|s, _| {
        s.close(crate::DRAWER);
        true
    });
    rt.frame(0.2);
    // The desktop tab bar's ✕ and the `closeTab` key take the same path.
    rt.update_if(|s, _| {
        s.close_active_tab();
        true
    });
    rt.frame(0.3);
    assert!(present(&rt, &format!("{CLOSE_KEY}-dialog")));
    rt.update_if(|s, _| {
        s.cancel_terminal_close();
        true
    });
    rt.frame(0.4);
    assert_eq!(rows(&rt.state).len(), 1, "Cancel keeps it");
    rt.update_if(|s, _| {
        s.close_active_tab();
        true
    });
    rt.frame(0.5);
    tap(&mut rt, "close-terminal-remember");
    assert!(rt.state.session.terms.close_remember);
    rt.update_if(|s, _| {
        s.confirm_terminal_close();
        true
    });
    rt.frame(0.6);
    assert!(rows(&rt.state).iter().all(|r| r.tab != tab), "Close closes it");
    assert_eq!(rt.state.settings.get("confirmTerminalClose"), &json!(false), "and asks no more");
}

#[test]
fn closing_the_last_terminal_of_a_pane_beside_the_active_one_keeps_the_active_pane() {
    use model::workspace::{Event, Position};
    let mut rt = drawer(&["pty-1", "pty-2", "pty-3"]);
    let (main, _) = active(&rt.state);
    let tabs: Vec<super::TerminalRow> = rows(&rt.state);
    rt.update_if(|s, _| {
        s.set_setting("confirmTerminalClose", json!(false));
        // [main | [A / C]]: pty-1 alone in A, pty-3 alone in C, below it.
        s.session.workspace.step(Event::MoveTabToNewSplit(tabs[0].tab.clone(), main.clone(), main.clone(), Position::Right));
        let a = rows(s).into_iter().find(|r| r.terminal == "pty-1").expect("pty-1").pane;
        s.session.workspace.step(Event::MoveTabToNewSplit(tabs[2].tab.clone(), main.clone(), a, Position::Bottom));
        s.session.workspace.focus_pane(&main);
        true
    });
    rt.frame(0.2);
    let before = active(&rt.state);
    assert_eq!(before.0, main);
    let a_tab = rows(&rt.state).into_iter().find(|r| r.terminal == "pty-1").expect("pty-1").tab;
    tap(&mut rt, &format!("drawer-terminal-close-{a_tab}"));
    assert!(rows(&rt.state).iter().all(|r| r.terminal != "pty-1"));
    assert_eq!(active(&rt.state), before, "the active pane did not move to the collapsed pane's sibling");
}

#[test]
fn a_row_leaves_snapshots_to_show_its_terminal() {
    let mut rt = drawer(&["pty-1"]);
    rt.update_if(|s, _| {
        s.route = crate::Route::Snapshots;
        true
    });
    let first = rows(&rt.state).remove(0);
    rt.state.drawer_select_terminal(&first.pane, &first.tab);
    assert_eq!(rt.state.route, crate::Route::Workspace);
}

#[test]
fn back_cancels_close_terminal_and_a_row_leaves_another_panes_fullscreen() {
    let mut rt = drawer(&["pty-1", "pty-2"]);
    let first = rows(&rt.state).remove(0);
    tap(&mut rt, &format!("drawer-terminal-close-{}", first.tab));
    rt.frame(0.3);
    assert!(rt.state.overlays.is_open(CLOSE_KEY), "the confirm is on the back stack");
    rt.update_if(|s, _| s.close_top());
    rt.frame(0.4);
    assert!(rt.state.session.workspace.confirm_terminal.is_none(), "Back cancelled it");
    assert_eq!(rows(&rt.state).len(), 2);

    use model::workspace::{Event, Position};
    let (main, _) = active(&rt.state);
    let tabs = rows(&rt.state);
    rt.update_if(|s, _| {
        s.session.workspace.step(Event::MoveTabToNewSplit(tabs[0].tab.clone(), main.clone(), main.clone(), Position::Right));
        s.session.workspace.step(Event::TogglePaneFullscreen(main.clone()));
        true
    });
    let other = rows(&rt.state).into_iter().find(|r| r.terminal == "pty-1").expect("pty-1");
    rt.state.drawer_select_terminal(&other.pane, &other.tab);
    assert_eq!(active(&rt.state), (other.pane.clone(), Some(other.tab.clone())), "the picked terminal shows");
}

#[test]
fn a_rename_is_kept_when_a_direct_drawer_close_happens() {
    let mut s = crate::tests::showing_alpha();
    s.overlays.open(crate::DRAWER);
    s.session.terms.names.insert("pty-1".into(), "Terminal 1".into());
    s.phone.rename = Some(("pty-1".into(), rune::TextEdit::new("logs")));
    s.open_new_chat(None, None, "menu");
    assert_eq!(s.session.terms.names.get("pty-1").map(String::as_str), Some("logs"));
    assert!(s.phone.rename.is_none(), "no abandoned edit is left to save later");
}

/// A phone with alpha's workspace on screen and the drawer open.
fn history_phone() -> Runtime<State> {
    let mut s = crate::tests::showing_alpha();
    s.apply(crate::tests::read_reply(8, serde_json::Value::Null));
    s.apply(crate::tests::read_reply(9, serde_json::Value::Null));
    assert!(s.session.workspace.ready, "the history tab can show only once the workspace is on screen");
    let mut rt = crate::tests::runtime_with(s, (390.0, 844.0));
    tap(&mut rt, "phone-menu");
    rt.frame(0.3);
    rt
}

fn history_ids(s: &State) -> Vec<String> {
    model::workspace::leaves(s.session.workspace.root())
        .into_iter()
        .flat_map(|leaf| leaf.tabs.clone())
        .filter_map(|tab| match tab {
            model::workspace::Tab::GitHistory { id, .. } => Some(id),
            _ => None,
        })
        .collect()
}

fn shown_text(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect()
}

fn opacity_of(rt: &Runtime<State>, key: &str) -> f32 {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).map(|e| e.opacity).expect(key)
}

fn active_tab_id(s: &State) -> Option<String> {
    let pane = s.session.workspace.tree().active_pane_id.clone();
    model::workspace::leaves(s.session.workspace.root()).into_iter().find(|leaf| leaf.id == pane).and_then(|leaf| leaf.active_tab_id.clone())
}

#[test]
fn the_drawer_git_history_button_opens_the_history_view_and_a_repeat_reuses_it() {
    let mut rt = history_phone();
    assert!(present(&rt, "drawer-git-history"));
    assert!((opacity_of(&rt, "drawer-git-history") - 1.0).abs() < 0.01, "a project with a folder keeps the button usable");
    rt.update_if(|s, _| {
        s.new_chat.quick = Some(crate::new_chat::QuickView::Chat("q-1".into()));
        s.route = crate::Route::Snapshots;
        s.session.workspace.store.tree.fullscreen_pane_id = Some("elsewhere".into());
        true
    });
    rt.frame(0.016);
    let toasts_before = rt.state.toasts.visible().len();
    tap(&mut rt, "drawer-git-history");
    assert!(!rt.state.overlays.is_open(crate::DRAWER), "the drawer closes");
    assert!(rt.state.new_chat.quick.is_none(), "a quick chat would hide the tab");
    assert_eq!(rt.state.route, crate::Route::Workspace, "Snapshots would hide the tab");
    assert!(rt.state.session.workspace.tree().fullscreen_pane_id.is_none(), "a fullscreen pane would keep hiding the history tab");
    let ids = history_ids(&rt.state);
    assert_eq!(ids, ["git-history-/w/alpha".to_owned()]);
    assert_eq!(active_tab_id(&rt.state).as_deref(), Some("git-history-/w/alpha"));
    let lines = shown_text(&rt);
    assert!(lines.iter().any(|line| line.contains("Loading history")), "the history view shows");
    assert_eq!(rt.state.toasts.visible().len(), toasts_before, "the button opens the history, not a toast");

    tap(&mut rt, "phone-menu");
    rt.frame(0.3);
    tap(&mut rt, "drawer-git-history");
    assert_eq!(history_ids(&rt.state), ["git-history-/w/alpha".to_owned()], "a second press activates the same tab");
    assert_eq!(active_tab_id(&rt.state).as_deref(), Some("git-history-/w/alpha"));
}

#[test]
fn the_git_history_button_stays_disabled_when_the_project_has_no_folder() {
    let mut rt = history_phone();
    rt.update_if(|s, _| {
        let project = s.session.projects.store.projects.iter_mut().find(|p| p.id == "p-a").expect("alpha");
        project.path = None;
        true
    });
    // Opacity eases to the disabled 0.5. A single frame is still on the way.
    for _ in 0..8 {
        rt.frame(0.05);
    }
    assert!(present(&rt, "drawer-git-history"));
    let opacity = opacity_of(&rt, "drawer-git-history");
    assert!((opacity - 0.5).abs() < 0.01, "no folder dims the button, opacity {opacity}");
    tap(&mut rt, "drawer-git-history");
    assert!(history_ids(&rt.state).is_empty(), "no folder, so no history tab");
    assert!(rt.state.overlays.is_open(crate::DRAWER), "the disabled button does not close the drawer");
}

#[test]
fn a_tab_menus_kill_asks_first_unless_the_terminal_confirm_is_off() {
    use crate::term_close::KILL;
    let kills = |rt: &Runtime<State>| rt.state.session.terms.sent.iter().filter(|c| matches!(c, Command::Call { kind: WebTerminalRequestType::Kill, .. })).count();
    let ask = |rt: &mut Runtime<State>| {
        rt.update(|s, _| s.ask_kill_terminal("pty-1".into()));
        rt.frame(0.1);
        rt.frame(0.2);
    };
    let mut rt = drawer(&["pty-1"]);
    rt.state.overlays.close(crate::DRAWER);
    ask(&mut rt);
    assert!(present(&rt, "kill-terminal-dialog"));
    assert_eq!(kills(&rt), 0, "the menu row only asks");
    tap(&mut rt, "cancel");
    assert!(!rt.state.overlays.is_open(KILL));
    assert_eq!(kills(&rt), 0);
    ask(&mut rt);
    tap(&mut rt, "confirm");
    assert_eq!(kills(&rt), 1);
    rt.state.session.workspace.confirm_terminal_close = false;
    ask(&mut rt);
    assert_eq!(kills(&rt), 2, "Don't ask again covers this too");
}

/// A terminal can be renamed to anything. Its Rename and Close must stay in reach.
#[test]
fn a_long_terminal_name_is_cut_and_its_buttons_stay_on_screen() {
    let mut rt = drawer(&["pty-1"]);
    let name = "the terminal that runs the development server and the watcher for the documentation site";
    rt.update_if(|s, _| {
        s.rename_terminal("pty-1", name);
        true
    });
    for _ in 0..10 {
        rt.frame(0.1);
    }
    let tab = rows(&rt.state).remove(0).tab;
    let elements = rt.elements();
    let find = |key: String| elements.iter().find(|e| e.key.as_deref() == Some(&key) && !e.exiting).unwrap_or_else(|| panic!("no {key}"));
    let row = find(format!("drawer-terminal-{tab}"));
    let words = elements.iter().find(|e| e.text.as_deref() == Some(name) && e.path.starts_with(&row.path)).expect("the name");
    let (rename, close) = (find("drawer-terminal-rename-pty-1".into()).rect, find(format!("drawer-terminal-close-{tab}")).rect);
    let drawer = find(crate::DRAWER.to_owned()).rect;
    assert!(words.text_cut, "the name is cut");
    assert!(words.rect[0] + words.rect[2] <= rename[0], "before Rename: {:?} {rename:?}", words.rect);
    assert!(rename[2] >= 44.0 && close[2] >= 44.0 && close[0] + close[2] <= drawer[0] + drawer[2], "both whole, in the drawer: {rename:?} {close:?}");
}
