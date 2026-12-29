use model::editor::{Event, Read, sha256_hex};
use model::persistence::{Cursor, Hydrated, OpenFile, TerminalInfo, ViewMode, hydrate};
use rune::{Key, KeyEvent, Mods};
use serde_json::{Value, json};

use crate::State;
use crate::host::Fetch;

const PATH: &str = "/w/alpha/src/main.rs";

fn typed(s: &mut State, path: &str, text: &str) {
    s.session.editors.key(path, &KeyEvent { key: Key::End, mods: Mods { ctrl: true, cmd: true, ..Mods::default() } });
    s.session.editors.key(path, &KeyEvent { key: Key::Text(text.into()), mods: Mods::default() });
}

/// A state with `main.rs` open and loaded as "a", and its record in the workspace files.
fn opened() -> State {
    let mut s = State::default();
    s.session.workspace.files.open.push(OpenFile {
        file_path: PATH.into(),
        cursor_position: Cursor { line: 1, col: 1 },
        scroll_top: 0.0,
        view_mode: ViewMode::Code,
        is_dirty: false,
        draft_content: None,
        last_modified: 0.0,
    });
    s.session.editors.open(PATH, None);
    let read = Read { content: "a".into(), modified_at: 1.0, content_hash: Some(sha256_hex("a")) };
    s.session.editors.step(Event::Loaded { path: PATH.into(), result: Ok(read) });
    s.session.editors.effects.clear();
    s
}

fn landed(s: &mut State, content: &str) {
    s.editor_fetched(Fetch::FileWrite { path: PATH.into(), content: content.into() }, Ok(Value::Null));
}

#[test]
fn the_dialogs_save_waits_for_the_write_in_flight_then_writes_the_later_edits_before_closing() {
    let mut s = opened();
    typed(&mut s, PATH, "b");
    s.session.editors.save(PATH);
    s.run_editor_effects();
    typed(&mut s, PATH, "c");
    s.save_and_close(PATH.into());
    landed(&mut s, "ab");
    assert!(s.session.editor_host.closing.contains(PATH), "the tab waits: abc is not on disk yet");
    assert_eq!(s.session.editors.docs.docs[PATH].saving.as_deref(), Some("abc"), "the later edits are being written");
    landed(&mut s, "abc");
    assert!(!s.session.editor_host.closing.contains(PATH));
    assert!(!s.session.editors.docs.docs[PATH].is_dirty());
}

#[test]
fn edits_made_just_before_the_project_changes_reach_the_record() {
    let mut s = opened();
    typed(&mut s, PATH, "b");
    s.sync_drafts(10.0);
    assert_eq!(s.session.workspace.files.get(PATH).and_then(|f| f.draft_content.clone()), None, "still inside the debounce");
    s.flush_drafts();
    assert_eq!(s.session.workspace.files.get(PATH).and_then(|f| f.draft_content.clone()).as_deref(), Some("ab"));
}

#[test]
fn the_dialogs_save_with_no_open_file_and_no_draft_writes_nothing() {
    let mut s = State::default();
    s.save_and_close(PATH.into());
    assert!(s.session.editors.effects.is_empty() && s.session.editors.docs.docs.is_empty());
    assert!(!s.session.editor_host.closing.contains(PATH));
}


fn file(path: &str, dirty: bool) -> Value {
    json!({
        "filePath": path,
        "cursorPosition": { "line": 1, "col": 1 },
        "scrollTop": 0.0,
        "viewMode": "code",
        "isDirty": dirty,
        "draftContent": dirty.then_some("unsaved draft"),
        "lastModified": 1000.0
    })
}

fn hydrated_project(s: &mut State, root: &str, tabs: Vec<Value>, files: Vec<Value>, active: &str) -> Hydrated {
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
    hydrate(Some(record), Some(root), &live, None, s.session.workspace.ids(), &mut Vec::new())
}

fn activate_project(s: &mut State, project: &str, root: &str, tabs: Vec<Value>, files: Vec<Value>, active: &str) {
    let hydrated = hydrated_project(s, root, tabs, files, active);
    s.activate_workspace(project, Some(hydrated));
}

fn dirty_editor(s: &mut State, path: &str) {
    s.session.editors.open(path, None);
    let read = Read { content: "a".into(), modified_at: 1.0, content_hash: Some(sha256_hex("a")) };
    s.session.editors.step(Event::Loaded { path: path.into(), result: Ok(read) });
    typed(s, path, "b");
    s.session.editors.effects.clear();
}

fn workspace_tab_ids(s: &State) -> Vec<String> {
    model::workspace::leaves(s.session.workspace.root())
        .iter()
        .flat_map(|leaf| leaf.tabs.iter().map(|tab| tab.id().to_owned()))
        .collect()
}

#[test]
fn a_save_from_the_previous_project_cannot_resolve_the_next_projects_bulk_close() {
    let mut s = State::default();
    activate_project(
        &mut s,
        "project-a",
        "/p",
        vec![json!({ "type": "editor", "filePath": "/p/a.md" })],
        vec![file("/p/a.md", true)],
        "edit-/p/a.md",
    );
    dirty_editor(&mut s, "/p/a.md");

    s.session.workspace.close_many(vec!["edit-/p/a.md".to_owned()]);
    s.session.workspace.bulk_close_confirm();
    let token_a = s.session.workspace.bulk_close.as_ref().map(|bulk| bulk.token).expect("project A save is in flight");
    assert!(s.run_workspace_requests());
    assert!(s.session.editor_host.bulk.as_ref().is_some_and(|bulk| bulk.token == token_a && bulk.paths.contains("/p/a.md")));
    assert_eq!(s.session.editors.docs.docs["/p/a.md"].saving.as_deref(), Some("ab"));

    activate_project(
        &mut s,
        "project-b",
        "/q",
        vec![
            json!({ "type": "editor", "filePath": "/p/a.md" }),
            json!({ "type": "editor", "filePath": "/q/b.md" }),
            json!({ "type": "terminal", "terminalId": "t1" }),
        ],
        vec![file("/p/a.md", false), file("/q/b.md", true)],
        "edit-/p/a.md",
    );
    assert!(s.session.editor_host.bulk.is_none(), "switching projects abandons project A's bulk operation");

    s.session.workspace.close_many(vec![
        "edit-/p/a.md".to_owned(),
        "edit-/q/b.md".to_owned(),
        "term-t1".to_owned(),
    ]);
    let token_b = s.session.workspace.bulk_close.as_ref().map(|bulk| bulk.token).expect("project B dialog is open");
    assert_ne!(token_a, token_b);
    let before = workspace_tab_ids(&s);

    s.editor_fetched(Fetch::FileWrite { path: "/p/a.md".into(), content: "ab".into() }, Ok(Value::Null));

    assert!(s.session.workspace.bulk_close.as_ref().is_some_and(|bulk| bulk.token == token_b && !bulk.saving), "project B's dialog is still waiting for its own choice");
    assert_eq!(workspace_tab_ids(&s), before, "no project B tab closed");
    let file = s.session.workspace.files.get("/q/b.md").expect("project B dirty file");
    assert!(file.needs_attention(), "project B's dirty file was not discarded");
    assert_eq!(file.draft_content.as_deref(), Some("unsaved draft"));
}

const SRC_A: &str = "/p/src/a.md";
const SRC_B: &str = "/p/src/b.md";

/// `a.md` and `b.md` open in tabs with unsaved edits ("ab" over "a"), each asked to save while
/// the rename of their folder to `/p/lib` is on the wire, so both saves are held.
fn saves_held_by_a_folder_rename() -> (State, model::explorer::Op) {
    let mut s = State::default();
    activate_project(
        &mut s,
        "project-a",
        "/p",
        vec![json!({ "type": "editor", "filePath": SRC_A }), json!({ "type": "editor", "filePath": SRC_B })],
        vec![file(SRC_A, true), file(SRC_B, true)],
        "edit-/p/src/a.md",
    );
    dirty_editor(&mut s, SRC_A);
    dirty_editor(&mut s, SRC_B);
    s.session.host = Some(crate::host::Host::quiet());
    let rename = model::explorer::Op::Rename { from: "/p/src".into(), to: "/p/lib".into() };
    s.session.explorer.effects.push(model::explorer::Effect::Run(rename.clone()));
    s.run_explorer_effects();
    assert!(s.session.editor_host.renames.iter().any(|h| h.sent), "the rename is on the wire");
    s.session.editors.save(SRC_A);
    s.session.editors.save(SRC_B);
    s.run_editor_effects();
    assert!(s.session.editor_host.writes.is_empty(), "both saves wait for the rename");
    (s, rename)
}

#[test]
fn a_rename_waits_for_the_write_of_a_file_that_closed_meanwhile() {
    let mut s = State::default();
    activate_project(&mut s, "project-a", "/p", vec![json!({ "type": "editor", "filePath": SRC_A })], vec![file(SRC_A, true)], "edit-/p/src/a.md");
    dirty_editor(&mut s, SRC_A);
    s.session.host = Some(crate::host::Host::quiet());
    s.session.editors.save(SRC_A);
    s.run_editor_effects();
    assert_eq!(s.session.editor_host.writes.len(), 1, "the write is on the wire");
    s.session.explorer.effects.push(model::explorer::Effect::Run(model::explorer::Op::Rename { from: "/p/src".into(), to: "/p/lib".into() }));
    s.run_explorer_effects();
    let sent = |s: &State| s.session.editor_host.renames.iter().any(|hold| hold.sent);
    assert!(!sent(&s));
    // Another project closes this one's files.
    activate_project(&mut s, "project-b", "/q", vec![json!({ "type": "editor", "filePath": "/q/b.md" })], vec![file("/q/b.md", false)], "edit-/q/b.md");
    s.sync_editors();
    assert!(!s.session.editors.docs.docs.contains_key(SRC_A));
    s.run_editor_effects();
    assert!(!sent(&s), "a write that lands after the move would bring the old file back");
    s.editor_fetched(Fetch::FileWrite { path: SRC_A.into(), content: "ab".into() }, Ok(Value::Null));
    assert!(sent(&s));
}

/// The renames on hold that went out.
fn sent_renames(s: &State) -> Vec<(&str, &str)> {
    s.session.editor_host.renames.iter().filter(|hold| hold.sent).map(|hold| (hold.from.as_str(), hold.to.as_str())).collect()
}

/// `SRC_A` with a save on the wire and a rename of its folder that waits for it.
fn saving_with_a_rename_on_hold() -> State {
    let mut s = State::default();
    activate_project(&mut s, "project-a", "/p", vec![json!({ "type": "editor", "filePath": SRC_A })], vec![file(SRC_A, true)], "edit-/p/src/a.md");
    dirty_editor(&mut s, SRC_A);
    s.session.host = Some(crate::host::Host::quiet());
    s.session.editors.save(SRC_A);
    s.run_editor_effects();
    s.session.explorer.effects.push(model::explorer::Effect::Run(model::explorer::Op::Rename { from: "/p/src".into(), to: "/p/lib".into() }));
    s.run_explorer_effects();
    s
}

#[test]
fn a_save_whose_link_was_replaced_is_read_back_and_can_be_saved_again() {
    let mut s = saving_with_a_rename_on_hold();
    let text = s.session.editors.docs.docs[SRC_A].editor.text();
    s.connect(crate::host::Host::quiet());
    let read_back = format!("/fs/read?path={}", ui::composer::encode_query(SRC_A));
    assert_eq!(s.session.host.as_ref().expect("the new link").asked(&read_back).len(), 1);
    // The host never got it.
    s.editor_fetched(Fetch::FileReadBack { path: SRC_A.into(), content: text.clone() }, Ok(json!({ "content": "a" })));
    let doc = &s.session.editors.docs.docs[SRC_A];
    assert_eq!((doc.saving.is_some(), doc.is_dirty(), doc.editor.text()), (false, true, text));
    s.run_editor_effects();
    assert_eq!(sent_renames(&s), [("/p/src", "/p/lib")], "the rename goes on");
}

#[test]
fn a_replaced_link_frees_a_rename_that_waits_for_a_closed_file() {
    let mut s = saving_with_a_rename_on_hold();
    activate_project(&mut s, "project-b", "/q", vec![json!({ "type": "editor", "filePath": "/q/b.md" })], vec![file("/q/b.md", false)], "edit-/q/b.md");
    s.sync_editors();
    s.connect(crate::host::Host::quiet());
    assert_eq!(sent_renames(&s), [("/p/src", "/p/lib")]);
}

#[test]
fn an_overwrite_held_by_a_rename_that_may_have_landed_checks_the_disk_first() {
    let mut s = saving_with_a_rename_on_hold();
    let content = s.session.editors.docs.docs[SRC_A].saving.clone().expect("saving");
    s.editor_fetched(Fetch::FileWrite { path: SRC_A.into(), content }, Ok(Value::Null));
    assert_eq!(sent_renames(&s).len(), 1);
    dirty_editor(&mut s, SRC_A);
    s.session.editors.step(model::editor::Event::Overwrite { path: SRC_A.into() });
    s.run_editor_effects();
    let before = s.session.editor_host.writes.len();
    s.connect(crate::host::Host::quiet());
    let writes = &s.session.editor_host.writes[before..];
    assert_eq!(writes.len(), 1);
    assert!(writes[0].2.is_some(), "it is refused if the file has moved");
}

/// The project on screen asks again; one that was left can't.
#[test]
fn an_overwrite_held_in_a_project_that_was_left_is_not_sent_blindly() {
    let mut s = saving_with_a_rename_on_hold();
    let content = s.session.editors.docs.docs[SRC_A].saving.clone().expect("saving");
    s.editor_fetched(Fetch::FileWrite { path: SRC_A.into(), content }, Ok(Value::Null));
    dirty_editor(&mut s, SRC_A);
    s.session.editors.step(model::editor::Event::Overwrite { path: SRC_A.into() });
    s.run_editor_effects();
    let before = s.session.editor_host.writes.len();
    s.session.workspace.store.active_project_id = "another".into();
    s.connect(crate::host::Host::quiet());
    assert_eq!(s.session.editor_host.writes.len(), before, "the file may be at its new path");
    assert!(s.toasts.visible().iter().any(|t| t.title == "Failed to save a.md"), "and the user knows");
}

#[test]
fn a_replaced_link_ends_a_rename_and_reads_a_loading_file_again() {
    let mut s = saving_with_a_rename_on_hold();
    s.editor_fetched(Fetch::FileWrite { path: SRC_A.into(), content: s.session.editors.docs.docs[SRC_A].saving.clone().expect("saving") }, Ok(Value::Null));
    assert!(s.session.editor_host.renames.iter().any(|hold| hold.sent));
    s.session.editors.step(model::editor::Event::Reload { path: SRC_A.into() });
    s.run_editor_effects();
    let reads = s.session.editor_host.reads.len();
    s.connect(crate::host::Host::quiet());
    assert!(s.session.editor_host.renames.is_empty(), "saves are not held for ever");
    assert_eq!(s.session.editor_host.reads[reads..], [SRC_A.to_owned()]);
}

#[test]
fn discarding_a_file_while_a_rename_holds_its_save_never_writes_the_discarded_text() {
    let (mut s, rename) = saves_held_by_a_folder_rename();
    s.session.workspace.close("edit-/p/src/a.md");
    assert_eq!(s.session.workspace.confirm_close.as_deref(), Some(SRC_A), "the unsaved-changes dialog asks");
    s.session.workspace.discard_and_close();
    s.sync_editors();
    assert!(!s.session.editors.docs.docs.contains_key(SRC_A), "the discarded file's tab is gone");
    s.explorer_fetched(Fetch::ExplorerOp(rename), Ok(Value::Null));
    assert_eq!(s.session.editor_host.writes, [("/p/lib/b.md".to_owned(), "ab".to_owned(), Some(sha256_hex("a")))]);
}

#[test]
fn dont_save_in_the_bulk_close_dialog_drops_the_save_a_rename_holds_even_before_the_frame_ends() {
    let (mut s, rename) = saves_held_by_a_folder_rename();
    s.session.workspace.close_many(vec!["edit-/p/src/a.md".to_owned()]);
    assert!(s.session.workspace.bulk_close.is_some(), "the bulk-close dialog asks");
    s.session.workspace.bulk_close_discard();
    s.explorer_fetched(Fetch::ExplorerOp(rename), Ok(Value::Null));
    assert_eq!(s.session.editor_host.writes, [("/p/lib/b.md".to_owned(), "ab".to_owned(), Some(sha256_hex("a")))]);
}

#[test]
fn closing_the_same_file_in_another_project_keeps_the_save_a_rename_holds_for_the_project_left() {
    let (mut s, rename) = saves_held_by_a_folder_rename();
    activate_project(
        &mut s,
        "project-b",
        "/p/src",
        vec![json!({ "type": "editor", "filePath": "/p/src/c.md" })],
        vec![file("/p/src/c.md", false)],
        "edit-/p/src/c.md",
    );
    s.sync_editors();
    assert!(!s.session.editors.docs.docs.contains_key(SRC_A), "project A's tabs closed with the switch");
    s.open_file(SRC_A);
    s.session.workspace.close("edit-/p/src/a.md");
    assert_eq!(s.session.workspace.confirm_close, None, "project B's copy is clean and closes at once");
    s.sync_editors();
    s.explorer_fetched(Fetch::ExplorerOp(rename), Ok(Value::Null));
    let expected = Some(sha256_hex("a"));
    assert_eq!(
        s.session.editor_host.writes,
        [("/p/lib/a.md".to_owned(), "ab".to_owned(), expected.clone()), ("/p/lib/b.md".to_owned(), "ab".to_owned(), expected)]
    );
}

fn titles(s: &State) -> Vec<String> {
    s.toasts.visible().iter().map(|t| t.title.clone()).collect()
}

fn refused() -> Result<Value, client::http::HttpError> {
    Err(client::http::HttpError::Refused { status: 409, code: "WRITE_FAILED".into(), message: "refused".into() })
}

#[test]
fn the_dialogs_save_closes_without_a_toast_and_a_failure_says_the_changes_were_kept() {
    let mut s = opened();
    typed(&mut s, PATH, "b");
    s.save_and_close(PATH.into());
    landed(&mut s, "ab");
    assert_eq!(titles(&s), Vec::<String>::new(), "the tab closes with no toast");
    typed(&mut s, PATH, "c");
    s.save_and_close(PATH.into());
    s.editor_fetched(Fetch::FileWrite { path: PATH.into(), content: "abc".into() }, refused());
    assert_eq!(titles(&s), ["Failed to save file. Changes were not discarded."]);
}

#[test]
fn bulk_save_and_close_saves_without_a_toast_and_a_failure_says_no_tab_closed() {
    let mut s = opened();
    let tab = model::workspace::Tab::Editor { id: model::workspace::editor_tab_id(PATH), file_path: PATH.into() };
    typed(&mut s, PATH, "b");
    s.save_and_close_bulk(1, vec![tab.clone()]);
    landed(&mut s, "ab");
    assert_eq!(titles(&s), Vec::<String>::new(), "the tabs close with no toast");
    typed(&mut s, PATH, "c");
    s.save_and_close_bulk(2, vec![tab]);
    s.editor_fetched(Fetch::FileWrite { path: PATH.into(), content: "abc".into() }, refused());
    assert_eq!(titles(&s), ["Failed to save file. No tabs were closed."]);
}

fn deleted(s: &mut State, path: &str) {
    let entry = model::explorer::Entry { name: path.rsplit('/').next().unwrap_or(path).into(), path: path.into(), dir: false, ignored: false };
    s.explorer_fetched(Fetch::ExplorerOp(model::explorer::Op::Delete { entry }), Ok(Value::Null));
}

#[test]
fn deleting_a_file_while_a_rename_holds_its_save_never_writes_it_back() {
    let (mut s, rename) = saves_held_by_a_folder_rename();
    deleted(&mut s, SRC_A);
    s.sync_editors();
    assert!(!workspace_tab_ids(&s).contains(&model::workspace::editor_tab_id(SRC_A)), "the deleted file's tab closed");
    s.explorer_fetched(Fetch::ExplorerOp(rename), Ok(Value::Null));
    assert_eq!(s.session.editor_host.writes, [("/p/lib/b.md".to_owned(), "ab".to_owned(), Some(sha256_hex("a")))]);
}

#[test]
fn a_file_closed_reopened_and_saved_during_the_rename_writes_its_new_text() {
    let (mut s, rename) = saves_held_by_a_folder_rename();
    s.session.workspace.close("edit-/p/src/a.md");
    s.session.workspace.discard_and_close();
    s.sync_editors();
    s.open_file(SRC_A);
    let read = Read { content: "a".into(), modified_at: 1.0, content_hash: Some(sha256_hex("a")) };
    s.session.editors.step(Event::Loaded { path: SRC_A.into(), result: Ok(read) });
    typed(&mut s, SRC_A, "c");
    s.session.editors.save(SRC_A);
    s.run_editor_effects();
    assert!(s.session.editor_host.writes.is_empty(), "the new save waits for the rename too");
    s.explorer_fetched(Fetch::ExplorerOp(rename), Ok(Value::Null));
    let expected = Some(sha256_hex("a"));
    assert_eq!(
        s.session.editor_host.writes,
        [("/p/lib/a.md".to_owned(), "ac".to_owned(), expected.clone()), ("/p/lib/b.md".to_owned(), "ab".to_owned(), expected)]
    );
}

/// Project B, rooted at `/p/src`, on screen with its own copy of `a.md` open and loaded as "a".
fn same_file_open_in_project_b(s: &mut State) {
    activate_project(
        s,
        "project-b",
        "/p/src",
        vec![json!({ "type": "editor", "filePath": "/p/src/c.md" })],
        vec![file("/p/src/c.md", false)],
        "edit-/p/src/c.md",
    );
    s.sync_editors();
    assert!(!s.session.editors.docs.docs.contains_key(SRC_A), "project A's tabs closed with the switch");
    s.open_file(SRC_A);
    let read = Read { content: "a".into(), modified_at: 1.0, content_hash: Some(sha256_hex("a")) };
    s.session.editors.step(Event::Loaded { path: SRC_A.into(), result: Ok(read) });
    s.session.editors.effects.clear();
}

#[test]
fn a_save_held_for_the_project_left_writes_its_own_text_while_the_visible_project_has_the_file_open() {
    let (mut s, rename) = saves_held_by_a_folder_rename();
    same_file_open_in_project_b(&mut s);
    s.explorer_fetched(Fetch::ExplorerOp(rename), Ok(Value::Null));
    let expected = Some(sha256_hex("a"));
    assert_eq!(
        s.session.editor_host.writes,
        [("/p/lib/a.md".to_owned(), "ab".to_owned(), expected.clone()), ("/p/lib/b.md".to_owned(), "ab".to_owned(), expected)]
    );
    assert_eq!(s.session.editors.docs.docs.get("/p/lib/a.md").map(|d| d.editor.text()).as_deref(), Some("a"), "project B's buffer is its own, at the path it moved to");
    assert!(!s.session.editors.docs.docs.contains_key(SRC_A), "the old path's buffer moved");
}

#[test]
fn discarding_the_same_file_in_another_project_keeps_the_save_a_rename_holds_for_the_project_left() {
    let (mut s, rename) = saves_held_by_a_folder_rename();
    same_file_open_in_project_b(&mut s);
    typed(&mut s, SRC_A, "c");
    s.session.editors.save(SRC_A);
    s.run_editor_effects();
    s.flush_drafts();
    s.session.workspace.close("edit-/p/src/a.md");
    assert_eq!(s.session.workspace.confirm_close.as_deref(), Some(SRC_A), "project B's copy has unsaved edits");
    s.session.workspace.discard_and_close();
    s.sync_editors();
    s.explorer_fetched(Fetch::ExplorerOp(rename), Ok(Value::Null));
    let expected = Some(sha256_hex("a"));
    assert_eq!(
        s.session.editor_host.writes,
        [("/p/lib/a.md".to_owned(), "ab".to_owned(), expected.clone()), ("/p/lib/b.md".to_owned(), "ab".to_owned(), expected)]
    );
}

#[test]
fn a_rename_answering_after_its_project_was_left_moves_both_projects_files() {
    let mut s = State::default();
    activate_project(
        &mut s,
        "project-a",
        "/p",
        vec![json!({ "type": "editor", "filePath": SRC_A })],
        vec![file(SRC_A, true)],
        "edit-/p/src/a.md",
    );
    s.session.host = Some(crate::host::Host::quiet());
    let rename = model::explorer::Op::Rename { from: "/p/src".into(), to: "/p/lib".into() };
    s.session.explorer.effects.push(model::explorer::Effect::Run(rename.clone()));
    s.run_explorer_effects();
    activate_project(
        &mut s,
        "project-b",
        "/p/src",
        vec![json!({ "type": "editor", "filePath": SRC_A })],
        vec![file(SRC_A, false)],
        "edit-/p/src/a.md",
    );
    s.explorer_fetched(Fetch::ExplorerOp(rename), Ok(Value::Null));
    let (old_tab, new_tab) = (model::workspace::editor_tab_id(SRC_A), model::workspace::editor_tab_id("/p/lib/a.md"));
    assert!(workspace_tab_ids(&s).contains(&new_tab) && !workspace_tab_ids(&s).contains(&old_tab), "project B's tab follows too: the roots overlap");
    assert!(s.session.workspace.files.get("/p/lib/a.md").is_some() && s.session.workspace.files.get(SRC_A).is_none(), "nor its record");

    s.activate_workspace("project-a", None);
    let tabs = workspace_tab_ids(&s);
    assert!(tabs.contains(&new_tab) && !tabs.contains(&old_tab), "project A's tab follows the rename: {tabs:?}");
    let moved = s.session.workspace.files.get("/p/lib/a.md").expect("project A's record follows the rename");
    assert_eq!(moved.draft_content.as_deref(), Some("unsaved draft"));
    assert!(s.session.workspace.files.get(SRC_A).is_none());
}

fn stored_records(s: &State, project: &str) -> Vec<String> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            client::ws::Command::Call { payload, .. } if payload["key"].as_str().is_some_and(|k| k.ends_with(project)) => Some(payload["value"].to_string()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_rename_answering_after_its_project_was_left_stores_that_projects_record() {
    let mut s = State::default();
    activate_project(&mut s, "project-a", "/p", vec![json!({ "type": "editor", "filePath": SRC_A })], vec![file(SRC_A, true)], "edit-/p/src/a.md");
    s.session.host = Some(crate::host::Host::quiet());
    let rename = model::explorer::Op::Rename { from: "/p/src".into(), to: "/p/lib".into() };
    s.session.explorer.effects.push(model::explorer::Effect::Run(rename.clone()));
    s.run_explorer_effects();
    activate_project(&mut s, "project-b", "/q", vec![json!({ "type": "editor", "filePath": "/q/b.md" })], vec![file("/q/b.md", false)], "edit-/q/b.md");
    s.explorer_fetched(Fetch::ExplorerOp(rename), Ok(Value::Null));
    s.persist_workspace();
    let stored = stored_records(&s, "project-a");
    assert_eq!(stored.len(), 1, "{stored:?}");
    assert!(stored[0].contains("/p/lib/a.md") && !stored[0].contains("/p/src/a.md"), "{}", stored[0]);
    assert!(stored[0].contains("unsaved draft"), "the draft moved with its file");
}

#[test]
fn a_released_write_of_the_project_left_stays_its_own_when_another_rename_holds_it() {
    let (mut s, rename) = saves_held_by_a_folder_rename();
    activate_project(&mut s, "project-b", "/p/lib", vec![json!({ "type": "editor", "filePath": "/p/lib/c.md" })], vec![file("/p/lib/c.md", false)], "edit-/p/lib/c.md");
    s.sync_editors();
    let second = model::explorer::Op::Rename { from: "/p/lib/a.md".into(), to: "/p/lib/z.md".into() };
    s.session.explorer.effects.push(model::explorer::Effect::Run(second.clone()));
    s.run_explorer_effects();
    s.explorer_fetched(Fetch::ExplorerOp(rename), Ok(Value::Null));
    let expected = Some(sha256_hex("a"));
    assert_eq!(s.session.editor_host.writes, [("/p/lib/b.md".to_owned(), "ab".to_owned(), expected.clone())], "a.md waits for the second rename");
    s.open_file("/p/lib/a.md");
    s.session.workspace.close(&model::workspace::editor_tab_id("/p/lib/a.md"));
    s.sync_editors();
    s.explorer_fetched(Fetch::ExplorerOp(second), Ok(Value::Null));
    assert_eq!(
        s.session.editor_host.writes,
        [("/p/lib/b.md".to_owned(), "ab".to_owned(), expected.clone()), ("/p/lib/z.md".to_owned(), "ab".to_owned(), expected)],
        "project B closing its copy does not drop project A's write"
    );
}

#[test]
fn ctrl_s_behind_an_overwrite_in_flight_keeps_its_toast() {
    let mut s = opened();
    typed(&mut s, PATH, "b");
    s.session.editors.save(PATH);
    s.run_editor_effects();
    let conflict = client::http::HttpError::Refused { status: 409, code: "PRECONDITION_FAILED".into(), message: String::new() };
    s.editor_fetched(Fetch::FileWrite { path: PATH.into(), content: "ab".into() }, Err(conflict));
    let notice = s.toasts.visible().iter().find(|t| t.title == "File changed externally").map(|t| t.id).expect("the notice");
    s.fs_watch_cancel(notice);
    typed(&mut s, PATH, "c");
    s.session.editors.save(PATH);
    s.run_editor_effects();
    landed(&mut s, "ab");
    landed(&mut s, "abc");
    assert!(!s.session.editors.docs.docs[PATH].is_dirty());
    assert_eq!(titles(&s).iter().filter(|t| *t == "main.rs saved").count(), 1, "{:?}", titles(&s));
}


#[test]
fn another_projects_delete_of_the_renamed_file_drops_the_save_a_rename_holds_for_it() {
    let (mut s, rename) = saves_held_by_a_folder_rename();
    // The held save is an Overwrite, the one that would write whatever happens to the path.
    s.session.editors.step(Event::Overwrite { path: SRC_A.into() });
    s.run_editor_effects();
    assert!(s.session.editor_host.writes.is_empty(), "the overwrite waits for the rename too");
    // Project B, rooted at the rename's destination, has the renamed file open and deletes it.
    activate_project(
        &mut s,
        "project-b",
        "/p/lib",
        vec![json!({ "type": "editor", "filePath": "/p/lib/a.md" })],
        vec![file("/p/lib/a.md", false)],
        "edit-/p/lib/a.md",
    );
    s.sync_editors();
    deleted(&mut s, "/p/lib/a.md");
    s.explorer_fetched(Fetch::ExplorerOp(rename), Ok(Value::Null));
    let expected = Some(sha256_hex("a"));
    assert_eq!(
        s.session.editor_host.writes,
        [("/p/lib/b.md".to_owned(), "ab".to_owned(), expected)],
        "a.md's held save is dropped with the deleted file; b.md's still writes"
    );
}

#[test]
fn a_failed_bulk_close_keeps_the_saves_the_other_paths_already_sent_silent() {
    let mut s = State::default();
    activate_project(
        &mut s,
        "project-a",
        "/p",
        vec![json!({ "type": "editor", "filePath": "/p/a.md" }), json!({ "type": "editor", "filePath": "/p/b.md" })],
        vec![file("/p/a.md", true), file("/p/b.md", true)],
        "edit-/p/a.md",
    );
    dirty_editor(&mut s, "/p/a.md");
    dirty_editor(&mut s, "/p/b.md");
    let tab = |path: &str| model::workspace::Tab::Editor { id: model::workspace::editor_tab_id(path), file_path: path.into() };
    s.save_and_close_bulk(1, vec![tab("/p/a.md"), tab("/p/b.md")]);
    assert!(s.session.editor_host.bulk.as_ref().is_some_and(|bulk| bulk.paths.len() == 2), "both saves are on the wire");

    s.editor_fetched(Fetch::FileWrite { path: "/p/a.md".into(), content: "ab".into() }, refused());
    s.editor_fetched(Fetch::FileWrite { path: "/p/b.md".into(), content: "ab".into() }, Ok(Value::Null));
    assert_eq!(titles(&s), ["Failed to save file. No tabs were closed."], "the first failure is the only word");
}

#[test]
fn a_bulk_closes_conflict_still_asks_the_user_about_the_changed_file() {
    let mut s = State::default();
    activate_project(
        &mut s,
        "project-a",
        "/p",
        vec![json!({ "type": "editor", "filePath": "/p/a.md" }), json!({ "type": "editor", "filePath": "/p/b.md" })],
        vec![file("/p/a.md", true), file("/p/b.md", true)],
        "edit-/p/a.md",
    );
    dirty_editor(&mut s, "/p/a.md");
    dirty_editor(&mut s, "/p/b.md");
    let tab = |path: &str| model::workspace::Tab::Editor { id: model::workspace::editor_tab_id(path), file_path: path.into() };
    s.save_and_close_bulk(1, vec![tab("/p/a.md"), tab("/p/b.md")]);
    let conflict = client::http::HttpError::Refused { status: 409, code: "PRECONDITION_FAILED".into(), message: String::new() };
    s.editor_fetched(Fetch::FileWrite { path: "/p/a.md".into(), content: "ab".into() }, Err(conflict));
    assert_eq!(
        titles(&s),
        ["Failed to save file. No tabs were closed.", "File changed externally"],
        "the failed close says its word, then the changed file still offers Overwrite and Reload"
    );
    assert!(s.session.editors.docs.docs["/p/a.md"].external_conflict, "the buffer waits for Overwrite or Reload");
    s.editor_fetched(Fetch::FileWrite { path: "/p/b.md".into(), content: "ab".into() }, Ok(Value::Null));
    assert_eq!(titles(&s).len(), 2, "the bulk's other saves stay silent, as React stopping at the first failure would");
}

/// Two unsaved files side by side, `a.md` in both panes. The first pane's `a.md` is closed with
/// Save, and its write is on the way. Returns the panes.
fn closing_in_the_first_pane(s: &mut State) -> [String; 2] {
    use model::workspace::{Direction, Event as Pane, Tab, editor_tab_id, leaves};
    let tab = |path: &str| Tab::Editor { id: editor_tab_id(path), file_path: path.into() };
    let files = vec![file("/p/a.md", true), file("/p/b.md", true)];
    activate_project(s, "project-a", "/p", vec![json!({ "type": "editor", "filePath": "/p/a.md" })], files, "edit-/p/a.md");
    dirty_editor(s, "/p/a.md");
    dirty_editor(s, "/p/b.md");
    let first = leaves(s.session.workspace.root())[0].id.clone();
    s.session.workspace.step(Pane::AddTabToPane(first.clone(), tab("/p/c.md"), None));
    s.session.workspace.step(Pane::SplitPane(first.clone(), Direction::Horizontal, tab("/p/a.md"), None, None));
    let second = leaves(s.session.workspace.root())[1].id.clone();
    s.session.workspace.step(Pane::AddTabToPane(second.clone(), tab("/p/b.md"), None));
    s.session.workspace.close_in_pane(&first, &editor_tab_id("/p/a.md"));
    s.session.workspace.save_and_close();
    s.session.workspace.requests.clear();
    s.save_and_close("/p/a.md".into());
    [first, second]
}

fn tabs(s: &State) -> Vec<Vec<String>> {
    let leaves = model::workspace::leaves(s.session.workspace.root());
    leaves.into_iter().map(|leaf| leaf.tabs.iter().map(|tab| tab.id().to_owned()).collect()).collect()
}

#[test]
fn a_tab_that_waits_for_its_save_closes_in_its_pane_though_another_close_asks_meanwhile() {
    let mut s = State::default();
    let [_, second] = closing_in_the_first_pane(&mut s);
    s.session.workspace.close_in_pane(&second, "edit-/p/b.md");
    assert_eq!(s.session.workspace.confirm_close.as_deref(), Some("/p/b.md"), "b.md asks");
    s.editor_fetched(Fetch::FileWrite { path: "/p/a.md".into(), content: "ab".into() }, Ok(Value::Null));
    assert_eq!(tabs(&s), [vec!["edit-/p/c.md"], vec!["edit-/p/a.md", "edit-/p/b.md"]]);
    s.session.workspace.discard_and_close();
    assert_eq!(tabs(&s), [vec!["edit-/p/c.md"], vec!["edit-/p/a.md"]], "b.md closes in its own pane too");
}

#[test]
fn a_tab_whose_save_failed_does_not_close_with_a_later_save() {
    let mut s = State::default();
    closing_in_the_first_pane(&mut s);
    let before = tabs(&s);
    s.editor_fetched(Fetch::FileWrite { path: "/p/a.md".into(), content: "ab".into() }, refused());
    s.session.workspace.saved("/p/a.md");
    assert_eq!(tabs(&s), before);
}

/// React asks to resolve the conflict and shows the file (`blockSaveOnDraftConflict`).
#[test]
fn save_in_the_dialog_with_a_draft_conflict_shows_the_file_and_does_not_close_it_later() {
    use model::workspace::{Direction, Event as Pane, Tab, editor_tab_id, leaves};
    let mut s = State::default();
    let tab = |path: &str| Tab::Editor { id: editor_tab_id(path), file_path: path.into() };
    activate_project(&mut s, "project-a", "/p", vec![json!({ "type": "editor", "filePath": "/p/a.md" })], vec![file("/p/a.md", true)], "edit-/p/a.md");
    dirty_editor(&mut s, "/p/a.md");
    let first = leaves(s.session.workspace.root())[0].id.clone();
    s.session.workspace.step(Pane::AddTabToPane(first.clone(), tab("/p/c.md"), None));
    s.session.workspace.step(Pane::SplitPane(first.clone(), Direction::Horizontal, tab("/p/d.md"), None, None));
    let doc = s.session.editors.docs.docs.get_mut("/p/a.md").expect("doc");
    doc.draft_conflict = Some(model::editor::Draft { content: "draft".into(), saved_at: 1.0 });
    let before = tabs(&s);
    s.session.workspace.close_in_pane(&first, "edit-/p/a.md");
    s.session.workspace.save_and_close();
    s.session.workspace.requests.clear();
    s.save_and_close("/p/a.md".into());
    assert_eq!(titles(&s), ["Resolve the draft conflict first"]);
    let tree = s.session.workspace.tree();
    assert_eq!(tree.active_pane_id, first);
    assert_eq!(leaves(&tree.root)[0].active_tab_id.as_deref(), Some("edit-/p/a.md"), "the file with its banner is shown");
    assert!(s.session.editors.effects.is_empty() && s.session.editor_host.closing.is_empty());

    s.session.workspace.saved("/p/a.md");
    assert_eq!(tabs(&s), before, "a later save closes nothing");
}

#[test]
fn a_tab_that_waits_for_its_save_stays_open_when_its_project_is_left() {
    let mut s = State::default();
    closing_in_the_first_pane(&mut s);
    let before = tabs(&s);
    s.flush_drafts();
    activate_project(&mut s, "project-b", "/q", Vec::new(), Vec::new(), "");
    s.sync_editors();
    assert!(s.session.editor_host.closing.is_empty(), "nobody is told how the save ends");
    s.editor_fetched(Fetch::FileWrite { path: "/p/a.md".into(), content: "ab".into() }, refused());
    s.activate_workspace("project-a", None);
    s.sync_editors();
    assert_eq!(tabs(&s), before);
    let file = s.session.workspace.files.get("/p/a.md").expect("its file");
    assert_eq!((file.is_dirty, file.draft_content.as_deref()), (true, Some("ab")), "with its unsaved text");
    s.session.workspace.saved("/p/a.md");
    assert_eq!(tabs(&s), before, "a later save closes nothing");
}
