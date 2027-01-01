use model::editor::{Event, Read, sha256_hex};
use rune::{Key, KeyEvent, Mods, Tx};
use serde_json::Value;

use crate::State;
use crate::tests::{loaded, read_reply, showing_alpha};

const PATH: &str = "/w/alpha/src/main.rs";

/// Ctrl (Cmd on macOS) with `key`, as the desktop build reports it.
fn mod_key(key: Key, shift: bool, alt: bool) -> KeyEvent {
    let mac = crate::keys::platform().mac;
    KeyEvent { key, mods: Mods { ctrl: !mac, cmd: true, shift, alt, ..Mods::default() } }
}

fn press(s: &mut State, ev: &KeyEvent) -> bool {
    let mut tx = Tx::default();
    crate::keys::on_key(s, ev, &mut tx)
}

fn toast_titles(s: &State) -> Vec<String> {
    s.toasts.visible().iter().map(|t| t.title.clone()).collect()
}

/// Alpha shown with its workspace record and terminals read.
fn shown() -> State {
    let mut s = showing_alpha();
    s.apply(read_reply(8, Value::Null));
    s.apply(read_reply(9, Value::Null));
    s
}

/// Alpha shown with `main.rs` open in a tab, loaded as "a" and edited to "ab".
fn editing() -> State {
    let mut s = shown();
    s.open_file(PATH);
    let read = Read { content: "a".into(), modified_at: 1.0, content_hash: Some(sha256_hex("a")) };
    s.session.editors.step(Event::Loaded { path: PATH.into(), result: Ok(read) });
    s.session.editors.key(PATH, &KeyEvent { key: Key::End, mods: Mods { ctrl: true, cmd: true, ..Mods::default() } });
    s.session.editors.key(PATH, &KeyEvent { key: Key::Text("b".into()), mods: Mods::default() });
    s.session.editors.effects.clear();
    s
}

#[test]
fn mod_digit_switches_to_that_project() {
    let mut s = loaded();
    assert_eq!(s.active_project().map(|p| p.name.as_str()), Some("alpha"));
    assert!(press(&mut s, &mod_key(Key::Text("2".into()), false, false)), "Mod+2 is the app's");
    assert_eq!(s.active_project().map(|p| p.name.as_str()), Some("beta"));
    assert!(press(&mut s, &mod_key(Key::Text("9".into()), false, false)), "claimed with no ninth project");
    assert_eq!(s.active_project().map(|p| p.name.as_str()), Some("beta"), "nothing at 9");
    press(&mut s, &mod_key(Key::Text("3".into()), true, false));
    assert_eq!(s.active_project().map(|p| p.name.as_str()), Some("beta"), "Shift is not a project key");
}

#[test]
fn ctrl_shift_1_and_2_switch_code_and_crew() {
    let mut s = loaded();
    assert!(!s.in_crew());
    assert!(press(&mut s, &mod_key(Key::Text("2".into()), true, false)), "Ctrl+Shift+2 is the app's");
    assert!(s.in_crew(), "Crew opens");
    assert_eq!(s.active_project().map(|p| p.name.as_str()), Some("alpha"), "project stays");
    assert!(press(&mut s, &mod_key(Key::Text("1".into()), true, false)), "Ctrl+Shift+1 is the app's");
    assert!(!s.in_crew(), "Code returns");
}

#[test]
fn save_file_saves_the_active_editor_with_focus_outside_its_buffer() {
    let mut s = editing();
    assert!(press(&mut s, &mod_key(Key::Command('s'), false, false)));
    assert!(toast_titles(&s).iter().all(|t| t != "Save file"), "no placeholder toast: {:?}", toast_titles(&s));
    assert_eq!(s.session.editors.docs.docs[PATH].saving.as_deref(), Some("ab"), "the buffer is being written");
}

#[test]
fn a_custom_save_binding_saves_from_the_workspace_and_from_a_focused_buffer() {
    let mut s = editing();
    s.rebind("saveFile", "alt+shift+s".into());
    s.sync_editors();
    let custom = KeyEvent { key: Key::Text("S".into()), mods: Mods { shift: true, alt: true, ..Mods::default() } };
    assert_eq!(s.session.editors.key(PATH, &custom), ui::editor::Outcome::Handled, "the buffer hands the binding to save");
    assert_eq!(s.session.editors.docs.docs[PATH].saving.as_deref(), Some("ab"));
    assert_eq!(s.session.editors.docs.docs[PATH].editor.rope().to_string(), "ab", "nothing typed");
}

#[test]
fn zoom_keys_zoom_the_active_browser_tabs_page_not_the_ui() {
    let mut s = showing_alpha();
    s.open_browser_tab(None, Some("127.0.0.1:8199/test".into()));
    let tab = s.browser.focused.clone().expect("a browser tab");
    let ui_zoom = s.zoom;
    press(&mut s, &mod_key(Key::Text("=".into()), false, false));
    assert!(s.browser.session.tabs[&tab].zoom_factor > 1.0, "the page zoomed in");
    assert_eq!(s.zoom, ui_zoom, "the UI zoom stays");
    press(&mut s, &mod_key(Key::Text("0".into()), false, false));
    assert_eq!(s.browser.session.tabs[&tab].zoom_factor, 1.0, "reset to 100 %");
}

#[test]
fn zoom_keys_zoom_the_ui_without_a_browser_tab() {
    let mut s = showing_alpha();
    let ui_zoom = s.zoom;
    press(&mut s, &mod_key(Key::Text("=".into()), false, false));
    assert!(s.zoom.factor() > ui_zoom.factor());
}

/// #2613 (2): React zooms the Browser tab's page only when focus is not in a text field
/// (`isInInput`); with the address bar focused the zoom keys zoom the whole UI.
#[test]
fn zoom_keys_in_a_focused_text_field_zoom_the_ui_not_the_page() {
    let mut s = shown();
    s.open_browser_tab(None, Some("127.0.0.1:8199/test".into()));
    let tab = s.browser.focused.clone().expect("a browser tab");
    let ui_zoom = s.zoom;
    let mut rt = rune::Runtime::new(s, crate::view, (1280.0, 800.0), rune::Env::new(false, 1.0));
    rt.on_key = Some(|s, ev, tx| crate::keys::on_key(s, ev, tx));
    rt.frame(0.0);
    rt.frame(0.016);
    rt.update(|s, tx| {
        crate::keys::on_key(s, &mod_key(Key::Command('l'), false, false), tx);
    });
    rt.frame(0.05);
    let mut focus = (None, false);
    rt.update(|_, tx| focus = (tx.focused().map(str::to_owned), tx.text_focused()));
    assert_eq!(focus.0.as_deref(), Some(format!("browser-url-input-{tab}").as_str()), "the address bar has focus");
    assert!(focus.1, "the address bar takes typing");
    rt.key(mod_key(Key::Command('='), false, false));
    rt.frame(0.1);
    assert_eq!(rt.state.browser.session.tabs[&tab].zoom_factor, 1.0, "the page keeps its zoom");
    assert!(rt.state.zoom.factor() > ui_zoom.factor(), "the UI zoomed in");
}

#[test]
fn terminal_search_with_no_terminal_focused_does_nothing() {
    let mut s = showing_alpha();
    assert!(press(&mut s, &mod_key(Key::Command('f'), false, false)));
    assert!(toast_titles(&s).is_empty(), "no placeholder toast: {:?}", toast_titles(&s));
}

/// #2696: on the web Alt+, is Settings (`WEB_DEFAULT_KEY_OVERRIDES`). With the editor focused
/// React opens Settings and leaves the buffer as it was; Alt alone off macOS never types.
#[cfg(not(target_os = "macos"))]
#[test]
fn alt_comma_in_a_focused_editor_opens_settings_and_types_nothing() {
    let mut s = editing();
    s.shortcuts.platform = model::shortcuts::Platform { desktop: false, mac: false };
    s.shortcuts.shortcuts = model::shortcuts::Shortcuts::merged(&serde_json::json!({}), s.shortcuts.platform);
    let mut rt = rune::Runtime::new(s, crate::view, (1280.0, 800.0), rune::Env::new(false, 1.0));
    rt.on_key = Some(|s, ev, tx| crate::keys::on_key(s, ev, tx));
    rt.frame(0.0);
    rt.frame(0.016);
    rt.update(|_, tx| tx.focus(ui::editor::surface_key(PATH), false));
    rt.frame(0.05);
    rt.key(KeyEvent { key: Key::Text("c".into()), mods: Mods::default() });
    rt.frame(0.1);
    assert_eq!(rt.state.session.editors.docs.docs[PATH].editor.rope().to_string(), "abc", "the editor has the keyboard");
    assert!(!rt.state.overlays.is_open(crate::settings_view::APP));
    rt.key(KeyEvent { key: Key::Text(",".into()), mods: Mods { alt: true, ..Mods::default() } });
    rt.frame(0.15);
    assert_eq!(rt.state.session.editors.docs.docs[PATH].editor.rope().to_string(), "abc", "no comma typed");
    assert!(rt.state.overlays.is_open(crate::settings_view::APP), "Settings opened");
}

/// An editor stays the last focused one after the keyboard moves to a control such as Copy.
#[test]
fn composed_text_reaches_the_editor_only_while_its_surface_has_focus() {
    let mut rt = rune::Runtime::new(editing(), crate::view, (1280.0, 800.0), rune::Env::new(false, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    let commit = rune::Ime::Commit("\u{65e5}".into());
    let text = |s: &State| s.session.editors.docs.docs[PATH].editor.rope().to_string();
    rt.update(|s, tx| {
        s.session.editors.focused = Some(PATH.into());
        tx.blur();
    });
    rt.frame(0.05);
    rt.update(|s, tx| assert!(!crate::editor_host::on_ime(s, &commit, tx)));
    assert_eq!(text(&rt.state), "ab", "nothing typed while the keyboard is elsewhere");
    rt.update(|_, tx| tx.focus(ui::editor::surface_key(PATH), false));
    rt.frame(0.1);
    rt.update(|s, tx| assert!(crate::editor_host::on_ime(s, &commit, tx)));
    assert_eq!(text(&rt.state), "ab\u{65e5}");
}

/// A chat in its own window hides the workspace: its projects and its browser tab take no key.
#[test]
fn a_thread_windows_keys_leave_the_hidden_workspace_alone() {
    let mut s = shown();
    s.open_browser_tab(None, Some("127.0.0.1:8199/test".into()));
    let tab = s.browser.focused.clone().expect("a browser tab");
    let (project, before) = (s.session.projects.store.active_project_id.clone(), s.zoom);
    s.route = crate::Route::ThreadWindow("s1".into());
    assert!(s.session.projects.store.projects.len() >= 2, "there is a project to switch to");
    for digit in ["1", "2"] {
        press(&mut s, &mod_key(Key::Text(digit.into()), false, false));
    }
    press(&mut s, &mod_key(Key::Text("2".into()), true, false));
    assert_eq!(s.route, crate::Route::ThreadWindow("s1".into()), "the chat stays on screen");
    assert_eq!(s.crew.mode, model::crew::WorkspaceMode::Code, "Crew opens in the main window only");
    assert_eq!(s.session.projects.store.active_project_id, project);
    assert!(press(&mut s, &mod_key(Key::Text("=".into()), false, false)));
    assert_eq!(s.browser.session.tabs[&tab].zoom_factor, 1.0, "the hidden page keeps its zoom");
    assert_eq!(s.zoom, before.zoom_in(), "the chat zooms");
}

/// A link in a chat or a search result opens a file at its line, far below what fits.
#[test]
fn a_file_opened_at_a_line_shows_that_line() {
    let path = "/w/alpha/long.rs";
    let mut rt = crate::tests::runtime_with(shown(), (1280.0, 800.0));
    rt.state.session.host = Some(crate::host::Host::quiet());
    let settle = |rt: &mut rune::Runtime<State>| {
        for _ in 0..20 {
            crate::tests::polled(rt);
        }
    };
    let stands_at = |rt: &rune::Runtime<State>, line: usize| {
        let found = rt.elements();
        let rect = |key: String| found.iter().find(|e| !e.exiting && e.key.as_deref() == Some(&key)).unwrap_or_else(|| panic!("{key}")).rect;
        let view = rect(format!("editor-viewport-{path}"));
        (rect(format!("editor-line-{path}-{line}"))[1] - view[1] - view[3] / 2.0).abs()
    };
    rt.update_if(|s, _| {
        s.open_file_at(path, 701);
        true
    });
    settle(&mut rt);
    let read = model::editor::Read { content: "let x = 1;\n".repeat(900), modified_at: 1.0, content_hash: None };
    rt.state.session.editors.step(model::editor::Event::Loaded { path: path.into(), result: Ok(read) });
    settle(&mut rt);
    assert!(stands_at(&rt, 700) < 40.0);
    rt.update_if(|s, _| {
        s.open_file_at(path, 301);
        true
    });
    settle(&mut rt);
    assert!(stands_at(&rt, 300) < 40.0, "also when it is open already");
}

/// The match can be far below what is drawn: typing the query, the buttons and Replace go there.
#[test]
fn find_scrolls_to_a_match_that_is_far_away() {
    let path = "/w/alpha/long.rs";
    let mut rt = crate::tests::runtime_with(shown(), (1280.0, 800.0));
    rt.state.session.host = Some(crate::host::Host::quiet());
    let line = "let x = 1;\n".repeat(300);
    let text = format!("{line}needle\n{line}needle\n{line}needle\n{line}");
    rt.update_if(|s, _| {
        s.open_file(path);
        true
    });
    crate::tests::polled(&mut rt);
    rt.state.session.editors.step(Event::Loaded { path: path.into(), result: Ok(Read { content: text, modified_at: 1.0, content_hash: None }) });
    let shows = |rt: &mut rune::Runtime<State>, line: usize| {
        for _ in 0..20 {
            crate::tests::polled(rt);
        }
        let found = rt.elements();
        let rect = |key: String| found.iter().find(|e| !e.exiting && e.key.as_deref() == Some(&key)).map(|e| e.rect);
        let view = rect(format!("editor-viewport-{path}")).expect("the editor");
        let row = rect(format!("editor-line-{path}-{line}")).unwrap_or_else(|| panic!("line {line} is not drawn"));
        assert!(row[1] >= view[1] && row[1] + row[3] <= view[1] + view[3], "line {line}: {row:?} in {view:?}");
    };
    rt.update(|s, _| {
        s.session.editors.key(path, &KeyEvent { key: Key::Command('f'), mods: Mods { cmd: true, ctrl: !cfg!(target_os = "macos"), ..Mods::default() } });
        *s.session.editors.field(path, ui::editor::Field::Query) = rune::TextEdit::new("needle".to_owned());
    });
    shows(&mut rt, 300);
    crate::tests::tap(&mut rt, &format!("editor-find-next-{path}"));
    shows(&mut rt, 601);
    rt.update(|s, _| s.session.editors.replace_next(path));
    shows(&mut rt, 902);
    crate::tests::tap(&mut rt, &format!("editor-find-prev-{path}"));
    shows(&mut rt, 300);
    // Without a match nothing happens, also to the view.
    rt.update(|s, tx| {
        *s.session.editors.field(path, ui::editor::Field::Query) = rune::TextEdit::new("no such word".to_owned());
        tx.scroll_center_in(format!("editor-viewport-{path}"), format!("0:28/editor-line-{path}-900"));
    });
    shows(&mut rt, 900);
    rt.update(|s, _| s.session.editors.replace_next(path));
    shows(&mut rt, 900);
}

/// The close-tab key closes what is in front and nothing else. Over the new chat screen there is nothing to close, and the
/// tab behind it must not go unseen.
#[test]
fn the_close_tab_key_closes_only_the_active_tab_and_none_behind_the_launcher() {
    let tabs = |rt: &rune::Runtime<State>| -> Vec<String> {
        let leaves = model::workspace::leaves(rt.state.session.workspace.root());
        leaves.into_iter().flat_map(|leaf| leaf.tabs.iter()).map(|tab| tab.id().to_owned()).collect()
    };
    let mut rt = crate::tests::runtime_with(shown(), (1280.0, 800.0));
    rt.on_key = Some(|s, ev, tx| crate::keys::on_key(s, ev, tx));
    rt.update_if(|s, _| {
        for file in ["/w/alpha/a.rs", "/w/alpha/b.rs", "/w/alpha/c.rs"] {
            s.session.workspace.step(model::workspace::Event::AddEditorTab(file.into(), None));
        }
        true
    });
    rt.frame(0.1);
    crate::tests::tap(&mut rt, "tab-edit-/w/alpha/b.rs");
    let close = |rt: &mut rune::Runtime<State>| {
        rt.key(mod_key(Key::Command('w'), false, false));
        rt.frame(0.2);
        rt.frame(0.3);
    };
    close(&mut rt);
    assert_eq!(tabs(&rt), ["edit-/w/alpha/a.rs", "edit-/w/alpha/c.rs"], "the active one in the middle goes");
    rt.update_if(|s, _| {
        s.open_new_chat(None, None, "test");
        true
    });
    rt.frame(0.4);
    assert!(rt.state.session.workspace.tree().agent_launcher_pane_id.is_some(), "the new chat screen is in front");
    close(&mut rt);
    assert_eq!(tabs(&rt), ["edit-/w/alpha/a.rs", "edit-/w/alpha/c.rs"], "the tabs behind it stay");
}
