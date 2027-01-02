use model::Ids;
use model::persistence::{Hydrated, TerminalInfo, hydrate};
use rune::{Cx, El, Env, Key, KeyEvent, Mods, PointerButton, Runtime, text};
use serde_json::{Value, json};

use super::*;
use crate::overlay;

struct Counter(u32);

impl Ids for Counter {
    fn next_id(&mut self) -> String {
        self.0 += 1;
        format!("id-{}", self.0)
    }
}

struct S {
    ws: Workspace,
}

fn lens(s: &mut S) -> &mut Workspace {
    &mut s.ws
}

fn view(s: &S, cx: &mut Cx<S>) -> El {
    let t = theme::tokens("termul", true);
    let mut layer = Vec::new();
    let empty = || text("empty");
    let body = super::view(
        &s.ws,
        lens,
        t,
        cx,
        Slots {
            leading: Vec::new(),
            empty: &empty,
            launcher: &|| text("launcher"),
            new_tab: NewTab::default(),
            tab: &|_| None,
            title: &|_| None,
            badge: &|_| 0,
            glyph: &|_| None,
            chat_tab: &|_| super::ChatTab::default(),
            browser_tab: &|_| super::BrowserTab::default(),
            editor_busy: &|_| false,
            editor_slot: &|_| crate::editor::EditorSlot::Idle,
            terminal_closing: &|_| false,
            reload_blocked: &|_| None,
            can_fork: &|id| id == "forkable",
            pop_out: true,
            dark: true,
            caption: 0.0,
        },
        &mut layer,
    );
    overlay::root(body, layer)
}

fn file(path: &str, dirty: bool) -> Value {
    json!({
        "filePath": path, "cursorPosition": { "line": 1, "col": 1 }, "scrollTop": 0.0,
        "viewMode": "code", "isDirty": dirty, "lastModified": 1000.0
    })
}

fn hydrated_project(ws: &mut Workspace, root: &str, tabs: Vec<Value>, files: Vec<Value>, active: &str) -> Hydrated {
    let record = json!({
        "_version": 1,
        "data": {
            "openFiles": files,
            "activeFilePath": Value::Null,
            "expandedDirs": [],
            "activeTabId": active,
            "paneLayout": { "type": "leaf", "id": "left", "tabs": tabs, "activeTabId": active },
            "activePaneId": "left"
        }
    });
    let live: Vec<TerminalInfo> = tabs
        .iter()
        .filter(|tab| tab.get("type").and_then(Value::as_str) == Some("terminal"))
        .filter_map(|tab| tab.get("terminalId").and_then(Value::as_str))
        .map(|id| TerminalInfo { id: id.to_owned(), name: String::new(), shell: String::new(), cwd: None })
        .collect();
    hydrate(Some(record), Some(root), &live, None, ws.ids(), &mut Vec::new())
}

fn rename_focus_poll(s: &mut S, _: f64, tx: &mut rune::Tx) -> bool {
    let focused = tx.focused().map(str::to_owned);
    s.ws.sync_rename_focus(focused.as_deref())
}

fn fixture(tabs: Vec<Value>, files: Vec<Value>, active: &str) -> Runtime<S> {
    let mut ws = Workspace::new(Box::new(Counter(0)));
    let hydrated = hydrated_project(&mut ws, "/p", tabs, files, active);
    ws.activate("p", Some(hydrated));
    let mut rt = Runtime::new(S { ws }, view, (1000.0, 700.0), Env::new(true, 1.0));
    rt.poll = Some(rename_focus_poll);
    settle(&mut rt);
    rt
}

fn mixed(dirty: bool) -> Runtime<S> {
    fixture(
        vec![
            json!({ "type": "editor", "filePath": "/p/a.md" }),
            json!({ "type": "terminal", "terminalId": "t1" }),
            json!({ "type": "terminal", "terminalId": "t2" }),
        ],
        vec![file("/p/a.md", dirty)],
        "edit-/p/a.md",
    )
}

fn settle(rt: &mut Runtime<S>) {
    for _ in 0..3 {
        rt.frame(0.016);
    }
}

fn element(rt: &Runtime<S>, key: &str) -> Option<rune::ElementInfo> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn rect(rt: &Runtime<S>, key: &str) -> [f32; 4] {
    element(rt, key).unwrap_or_else(|| panic!("no element keyed {key}")).rect
}

fn press(rt: &mut Runtime<S>, key: &str) {
    let [x, y, w, h] = rect(rt, key);
    let (x, y) = (x + w / 2.0, y + h / 2.0);
    rt.button_down(x, y, PointerButton::Primary);
    rt.button_up(x, y, PointerButton::Primary);
    settle(rt);
}

fn click_at(rt: &mut Runtime<S>, x: f32, y: f32) {
    rt.button_down(x, y, PointerButton::Primary);
    rt.button_up(x, y, PointerButton::Primary);
    settle(rt);
}

fn type_text(rt: &mut Runtime<S>, typed: &str) {
    for ch in typed.chars() {
        rt.key(KeyEvent { key: Key::Text(ch.to_string()), mods: Mods::default() });
        rt.frame(0.016);
    }
    settle(rt);
}

fn secondary(rt: &mut Runtime<S>, key: &str) {
    let [x, y, w, h] = rect(rt, key);
    let (x, y) = (x + w / 2.0, y + h / 2.0);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(rt);
}

fn tab(id: &str) -> String {
    format!("tab-{id}")
}

fn ids(rt: &Runtime<S>) -> Vec<String> {
    model::workspace::leaves(rt.state.ws.root()).iter().flat_map(|leaf| leaf.tabs.iter().map(|tab| tab.id().to_owned())).collect()
}

#[test]
fn a_secondary_press_opens_the_terminal_tab_menu_at_the_press() {
    let mut rt = mixed(false);
    secondary(&mut rt, &tab("term-t1"));
    assert!(element(&rt, "tab-menu-term-t1-menu").is_some());
    assert!(element(&rt, "tab-menu-term-t1-item0").is_some(), "Rename");
    assert!(element(&rt, "tab-menu-term-t1-item1").is_some(), "Close");
    assert!(element(&rt, "tab-menu-term-t1-item8").is_some(), "Kill Process");
}

#[test]
fn rename_shows_the_inline_terminal_name_input() {
    let mut rt = mixed(false);
    secondary(&mut rt, &tab("term-t1"));
    press(&mut rt, "tab-menu-term-t1-item0");
    assert!(element(&rt, "tab-rename-term-t1").is_some());
    assert!(rt.state.ws.rename.is_some());
}

#[test]
fn rename_commits_when_a_click_elsewhere_takes_focus() {
    let mut rt = mixed(false);
    secondary(&mut rt, &tab("term-t1"));
    press(&mut rt, "tab-menu-term-t1-item0");
    assert!(rt.state.ws.rename.as_ref().is_some_and(|rename| rename.edit.focused));

    type_text(&mut rt, "renamed");
    click_at(&mut rt, 500.0, 500.0);

    assert!(rt.state.ws.rename.is_none());
    assert!(element(&rt, "tab-rename-term-t1").is_none());
    assert!(matches!(
        rt.state.ws.requests.as_slice(),
        [Request::RenameTerminal { terminal_id, name }] if terminal_id == "t1" && name == "renamed"
    ));
    assert!(element(&rt, "tab-close-term-t1").is_some_and(|close| close.focusable), "close is enabled again");
}

#[test]
fn a_blank_rename_reverts_when_a_click_elsewhere_takes_focus() {
    let mut rt = mixed(false);
    secondary(&mut rt, &tab("term-t1"));
    press(&mut rt, "tab-menu-term-t1-item0");
    rt.key(KeyEvent { key: Key::Backspace, mods: Mods::default() });
    rt.frame(0.016);

    click_at(&mut rt, 500.0, 500.0);

    assert!(rt.state.ws.rename.is_none());
    assert!(rt.state.ws.requests.is_empty());
}

#[test]
fn close_all_terminals_asks_once_then_closes_only_terminals() {
    let mut rt = mixed(false);
    secondary(&mut rt, &tab("term-t1"));
    press(&mut rt, "tab-menu-term-t1-item3");
    assert!(element(&rt, "bulk-close-tabs-dialog").is_some());
    press(&mut rt, "confirm");
    assert_eq!(ids(&rt), vec!["edit-/p/a.md".to_owned()]);
}

#[test]
fn a_dirty_editor_in_a_bulk_close_waits_for_save_and_close() {
    let mut rt = mixed(true);
    secondary(&mut rt, &tab("edit-/p/a.md"));
    press(&mut rt, "tab-menu-edit-/p/a.md-item5");
    assert!(element(&rt, "bulk-close-tabs-dialog").is_some());
    press(&mut rt, "confirm");
    assert!(matches!(
        rt.state.ws.requests.as_slice(),
        [Request::SaveAndCloseBulk { .. }]
    ));
    assert_eq!(ids(&rt).len(), 3, "nothing closes before the saves land");
}

fn overlapping_project_b(rt: &mut Runtime<S>, dirty: bool) {
    let hydrated = {
        let ws = &mut rt.state.ws;
        hydrated_project(
            ws,
            "/q",
            vec![
                json!({ "type": "editor", "filePath": "/p/a.md" }),
                json!({ "type": "terminal", "terminalId": "t1" }),
                json!({ "type": "terminal", "terminalId": "t2" }),
            ],
            vec![file("/p/a.md", dirty)],
            "edit-/p/a.md",
        )
    };
    rt.update(|s, _| s.ws.activate("q", Some(hydrated)));
    settle(rt);
}

#[test]
fn a_project_switch_cancels_a_pending_bulk_close_confirmation() {
    let mut rt = mixed(false);
    let project_a = ids(&rt);
    secondary(&mut rt, &tab("term-t1"));
    press(&mut rt, "tab-menu-term-t1-item3");
    assert!(element(&rt, "bulk-close-tabs-dialog").is_some());

    overlapping_project_b(&mut rt, false);
    let project_b = ids(&rt);
    assert_eq!(project_b, project_a, "the repro needs overlapping tab ids");
    assert!(rt.state.ws.bulk_close.is_none());
    assert!(element(&rt, "bulk-close-tabs-dialog").is_none());

    rt.state.ws.bulk_close_confirm();
    assert_eq!(ids(&rt), project_b, "confirming the stale request closes nothing in project B");
    rt.update(|s, _| s.ws.activate("p", None));
    assert_eq!(ids(&rt), project_a, "project A's tabs stay open too");
}

#[test]
fn a_project_switch_cancels_completion_of_in_flight_bulk_saves() {
    let mut rt = mixed(true);
    let project_a = ids(&rt);
    secondary(&mut rt, &tab("edit-/p/a.md"));
    press(&mut rt, "tab-menu-edit-/p/a.md-item5");
    press(&mut rt, "confirm");
    assert!(rt.state.ws.bulk_close.as_ref().is_some_and(|bulk| bulk.saving));

    overlapping_project_b(&mut rt, true);
    let project_b = ids(&rt);
    assert_eq!(project_b, project_a, "the repro needs overlapping tab ids");
    assert!(rt.state.ws.bulk_close.is_none());

    rt.state.ws.bulk_close_saved(1);
    assert_eq!(ids(&rt), project_b, "the late save completion closes nothing in project B");
    assert!(rt.state.ws.files.get("/p/a.md").is_some_and(|f| f.needs_attention()), "project B's draft is not discarded");
    rt.update(|s, _| s.ws.activate("p", None));
    assert_eq!(ids(&rt), project_a, "project A's tabs stay open too");
}

#[test]
fn a_late_bulk_save_token_does_not_resolve_the_next_projects_dialog() {
    let mut rt = mixed(true);
    rt.state.ws.close_many(vec!["edit-/p/a.md".to_owned()]);
    rt.state.ws.bulk_close_confirm();
    let token_a = rt.state.ws.bulk_close.as_ref().map(|bulk| bulk.token).expect("project A save is in flight");

    overlapping_project_b(&mut rt, true);
    let project_b = ids(&rt);
    rt.state.ws.close_many(vec!["edit-/p/a.md".to_owned(), "term-t1".to_owned()]);
    let bulk_b = rt.state.ws.bulk_close.as_ref().expect("project B dialog is open");
    let token_b = bulk_b.token;
    assert_ne!(token_a, token_b);
    assert!(!bulk_b.saving, "project B has not chosen Save & Close");

    rt.state.ws.bulk_close_saved(token_a);

    assert!(rt.state.ws.bulk_close.as_ref().is_some_and(|bulk| bulk.token == token_b && !bulk.saving));
    assert_eq!(ids(&rt), project_b, "the stale completion closes no project B tab");
    assert!(rt.state.ws.files.get("/p/a.md").is_some_and(|f| f.needs_attention()), "project B's draft is not discarded");
}

#[test]
fn a_terminal_only_close_skips_an_editor_dirtied_while_the_dialog_was_open() {
    let mut rt = mixed(false);
    rt.state.ws.close_many(vec![
        "edit-/p/a.md".to_owned(),
        "term-t1".to_owned(),
        "term-t2".to_owned(),
    ]);
    assert!(rt.state.ws.bulk_close.as_ref().is_some_and(|bulk| bulk.dirty_paths.is_empty()));

    rt.update(|s, _| {
        let file = s.ws.files.open.iter_mut().find(|file| file.file_path == "/p/a.md").expect("editor file");
        file.is_dirty = true;
        file.draft_content = Some("dirty after the dialog opened".to_owned());
    });
    rt.state.ws.bulk_close_confirm();

    assert_eq!(ids(&rt), vec!["edit-/p/a.md".to_owned()], "both terminal tabs close; the newly dirty editor stays open");
    let file = rt.state.ws.files.get("/p/a.md").expect("the skipped editor's file state remains");
    assert!(file.needs_attention());
    assert_eq!(file.draft_content.as_deref(), Some("dirty after the dialog opened"));
}

#[test]
fn close_other_tabs_closes_clean_tabs_immediately() {
    let mut rt = fixture(
        vec![
            json!({ "type": "editor", "filePath": "/p/a.md" }),
            json!({ "type": "editor", "filePath": "/p/b.md" }),
            json!({ "type": "editor", "filePath": "/p/c.md" }),
        ],
        vec![file("/p/a.md", false), file("/p/b.md", false), file("/p/c.md", false)],
        "edit-/p/a.md",
    );
    secondary(&mut rt, &tab("edit-/p/a.md"));
    press(&mut rt, "tab-menu-edit-/p/a.md-item4");
    assert_eq!(ids(&rt), vec!["edit-/p/a.md".to_owned()]);
}

#[test]
fn reload_this_chat_requests_a_session_reload() {
    let mut rt = fixture(
        vec![json!({ "type": "agent-chat", "id": "chat-s1", "sessionId": "s1" })],
        Vec::new(),
        "chat-s1",
    );
    secondary(&mut rt, &tab("chat-s1"));
    press(&mut rt, "tab-menu-chat-s1-item0");
    assert!(matches!(
        rt.state.ws.requests.as_slice(),
        [Request::ReloadChat { session_id }] if session_id == "s1"
    ));
}

#[test]
fn open_in_new_window_requests_the_chats_own_window() {
    let mut rt = fixture(
        vec![json!({ "type": "agent-chat", "id": "chat-s1", "sessionId": "s1" })],
        Vec::new(),
        "chat-s1",
    );
    secondary(&mut rt, &tab("chat-s1"));
    press(&mut rt, "tab-menu-chat-s1-item1");
    assert!(matches!(
        rt.state.ws.requests.as_slice(),
        [Request::PopOutChat { session_id }] if session_id == "s1"
    ));
}

#[test]
fn fork_this_chat_requests_a_fork_where_it_is_offered() {
    let mut rt = fixture(
        vec![json!({ "type": "agent-chat", "id": "chat-forkable", "sessionId": "forkable" })],
        Vec::new(),
        "chat-forkable",
    );
    secondary(&mut rt, &tab("chat-forkable"));
    press(&mut rt, "tab-menu-chat-forkable-item1");
    assert!(matches!(
        rt.state.ws.requests.as_slice(),
        [Request::ForkChat { session_id }] if session_id == "forkable"
    ));
}
