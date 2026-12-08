use model::editor::{Event, Read, sha256_hex};
use model::persistence::{Cursor, Hydrated, OpenFile, TerminalInfo, ViewMode, hydrate};
use rune::{Key, KeyEvent, Mods};
use serde_json::{Value, json};

use crate::State;
use crate::host::Fetch;

const PATH: &str = "/w/alpha/src/main.rs";

fn typed(s: &mut State, path: &str, text: &str) {
    s.editors.key(
        path,
        &KeyEvent {
            key: Key::End,
            mods: Mods {
                ctrl: true,
                cmd: true,
                ..Mods::default()
            },
        },
    );
    s.editors.key(
        path,
        &KeyEvent {
            key: Key::Text(text.into()),
            mods: Mods::default(),
        },
    );
}

/// A state with `main.rs` open and loaded as "a", and its record in the workspace files.
fn opened() -> State {
    let mut s = State::default();
    s.workspace.files.open.push(OpenFile {
        file_path: PATH.into(),
        cursor_position: Cursor { line: 1, col: 1 },
        scroll_top: 0.0,
        view_mode: ViewMode::Code,
        is_dirty: false,
        draft_content: None,
        last_modified: 0.0,
    });
    s.editors.open(PATH, None);
    let read = Read {
        content: "a".into(),
        modified_at: 1.0,
        content_hash: Some(sha256_hex("a")),
    };
    s.editors.step(Event::Loaded {
        path: PATH.into(),
        result: Ok(read),
    });
    s.editors.effects.clear();
    s
}

fn landed(s: &mut State, content: &str) {
    s.editor_fetched(
        Fetch::FileWrite {
            path: PATH.into(),
            content: content.into(),
        },
        Ok(Value::Null),
    );
}

#[test]
fn the_dialogs_save_waits_for_the_write_in_flight_then_writes_the_later_edits_before_closing() {
    let mut s = opened();
    typed(&mut s, PATH, "b");
    s.editors.save(PATH);
    s.run_editor_effects();
    typed(&mut s, PATH, "c");
    s.save_and_close(PATH.into());
    landed(&mut s, "ab");
    assert!(
        s.editor_host.closing.contains(PATH),
        "the tab waits: abc is not on disk yet"
    );
    assert_eq!(
        s.editors.docs.docs[PATH].saving.as_deref(),
        Some("abc"),
        "the later edits are being written"
    );
    landed(&mut s, "abc");
    assert!(!s.editor_host.closing.contains(PATH));
    assert!(!s.editors.docs.docs[PATH].is_dirty());
}

#[test]
fn edits_made_just_before_the_project_changes_reach_the_record() {
    let mut s = opened();
    typed(&mut s, PATH, "b");
    s.sync_drafts(10.0);
    assert_eq!(
        s.workspace
            .files
            .get(PATH)
            .and_then(|f| f.draft_content.clone()),
        None,
        "still inside the debounce"
    );
    s.flush_drafts();
    assert_eq!(
        s.workspace
            .files
            .get(PATH)
            .and_then(|f| f.draft_content.clone())
            .as_deref(),
        Some("ab")
    );
}

#[test]
fn the_dialogs_save_with_no_open_file_and_no_draft_writes_nothing() {
    let mut s = State::default();
    s.save_and_close(PATH.into());
    assert!(s.editors.effects.is_empty() && s.editors.docs.docs.is_empty());
    assert!(!s.editor_host.closing.contains(PATH));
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

fn hydrated_project(
    s: &mut State,
    root: &str,
    tabs: Vec<Value>,
    files: Vec<Value>,
    active: &str,
) -> Hydrated {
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
        .map(|id| TerminalInfo {
            id: id.to_owned(),
            name: String::new(),
            shell: String::new(),
            cwd: None,
        })
        .collect();
    hydrate(
        Some(record),
        Some(root),
        &live,
        None,
        s.workspace.ids(),
        &mut Vec::new(),
    )
}

fn activate_project(
    s: &mut State,
    project: &str,
    root: &str,
    tabs: Vec<Value>,
    files: Vec<Value>,
    active: &str,
) {
    let hydrated = hydrated_project(s, root, tabs, files, active);
    s.activate_workspace(project, Some(hydrated));
}

fn dirty_editor(s: &mut State, path: &str) {
    s.editors.open(path, None);
    let read = Read {
        content: "a".into(),
        modified_at: 1.0,
        content_hash: Some(sha256_hex("a")),
    };
    s.editors.step(Event::Loaded {
        path: path.into(),
        result: Ok(read),
    });
    typed(s, path, "b");
    s.editors.effects.clear();
}

fn workspace_tab_ids(s: &State) -> Vec<String> {
    model::workspace::leaves(s.workspace.root())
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

    s.workspace.close_many(vec!["edit-/p/a.md".to_owned()]);
    s.workspace.bulk_close_confirm();
    let token_a = s
        .workspace
        .bulk_close
        .as_ref()
        .map(|bulk| bulk.token)
        .expect("project A save is in flight");
    assert!(s.run_workspace_requests());
    assert!(
        s.editor_host
            .bulk
            .as_ref()
            .is_some_and(|bulk| bulk.token == token_a && bulk.paths.contains("/p/a.md"))
    );
    assert_eq!(s.editors.docs.docs["/p/a.md"].saving.as_deref(), Some("ab"));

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
    assert!(
        s.editor_host.bulk.is_none(),
        "switching projects abandons project A's bulk operation"
    );

    s.workspace.close_many(vec![
        "edit-/p/a.md".to_owned(),
        "edit-/q/b.md".to_owned(),
        "term-t1".to_owned(),
    ]);
    let token_b = s
        .workspace
        .bulk_close
        .as_ref()
        .map(|bulk| bulk.token)
        .expect("project B dialog is open");
    assert_ne!(token_a, token_b);
    let before = workspace_tab_ids(&s);

    s.editor_fetched(
        Fetch::FileWrite {
            path: "/p/a.md".into(),
            content: "ab".into(),
        },
        Ok(Value::Null),
    );

    assert!(
        s.workspace
            .bulk_close
            .as_ref()
            .is_some_and(|bulk| bulk.token == token_b && !bulk.saving),
        "project B's dialog is still waiting for its own choice"
    );
    assert_eq!(workspace_tab_ids(&s), before, "no project B tab closed");
    let file = s
        .workspace
        .files
        .get("/q/b.md")
        .expect("project B dirty file");
    assert!(
        file.needs_attention(),
        "project B's dirty file was not discarded"
    );
    assert_eq!(file.draft_content.as_deref(), Some("unsaved draft"));
}
