use model::editor::{Event, Read, sha256_hex};
use model::explorer::{Entry, Event as Tree, Op};
use model::persistence::{Cursor, OpenFile, ViewMode};
use rune::{Key, KeyEvent, Mods};

use crate::State;

/// `files` open and loaded, each typed into so it holds unsaved edits, with their records.
fn editing(files: &[&str]) -> State {
    let mut s = crate::tests::booted();
    for path in files {
        s.session.workspace.files.open.push(OpenFile {
            file_path: (*path).into(),
            cursor_position: Cursor { line: 1, col: 1 },
            scroll_top: 0.0,
            view_mode: ViewMode::Code,
            is_dirty: true,
            draft_content: Some("xdisk".into()),
            last_modified: 0.0,
        });
        s.session.editors.open(path, None);
        let read = Read { content: "disk".into(), modified_at: 1.0, content_hash: Some(sha256_hex("disk")) };
        s.session.editors.step(Event::Loaded { path: (*path).into(), result: Ok(read) });
        s.session.editors.key(path, &KeyEvent { key: Key::Text("x".into()), mods: Mods::default() });
    }
    s.session.editors.effects.clear();
    s.session.explorer.step(Tree::Root(Some("/w/alpha".into())));
    s
}

fn renamed(s: &mut State, from: &str, to: &str, dir: bool) {
    let entry = Entry { name: from.rsplit('/').next().unwrap().into(), path: from.into(), dir, ignored: false };
    s.session.explorer.tree.listings.insert("/w/alpha".into(), model::explorer::Listing::Ready(vec![entry.clone()]));
    s.session.explorer.step(Tree::StartRename(from.into()));
    s.session.explorer.step(Tree::Done { op: Op::Rename { from: from.into(), to: to.into() }, result: Ok(()) });
    s.run_explorer_effects();
}

fn buffer(s: &State, path: &str) -> Option<(String, bool)> {
    s.session.editors.docs.docs.get(path).map(|d| (d.editor.text(), d.is_dirty()))
}

#[test]
fn renaming_a_file_with_unsaved_edits_keeps_them_under_the_new_name() {
    let mut s = editing(&["/w/alpha/a.rs"]);
    renamed(&mut s, "/w/alpha/a.rs", "/w/alpha/b.rs", false);
    assert_eq!(buffer(&s, "/w/alpha/b.rs"), Some(("xdisk".into(), true)));
    assert_eq!(buffer(&s, "/w/alpha/a.rs"), None);
    let record = s.session.workspace.files.get("/w/alpha/b.rs").expect("the record follows");
    assert_eq!((record.is_dirty, record.draft_content.as_deref()), (true, Some("xdisk")));
    assert!(s.session.workspace.files.get("/w/alpha/a.rs").is_none());
}

#[test]
fn renaming_a_folder_moves_every_open_file_inside_it_with_its_edits() {
    let mut s = editing(&["/w/alpha/src/a.rs", "/w/alpha/src/deep/b.rs", "/w/alpha/srcx.rs"]);
    renamed(&mut s, "/w/alpha/src", "/w/alpha/lib", true);
    assert_eq!(buffer(&s, "/w/alpha/lib/a.rs"), Some(("xdisk".into(), true)));
    assert_eq!(buffer(&s, "/w/alpha/lib/deep/b.rs"), Some(("xdisk".into(), true)));
    assert_eq!(buffer(&s, "/w/alpha/srcx.rs"), Some(("xdisk".into(), true)), "a sibling sharing the prefix stays");
    assert!(s.session.workspace.files.get("/w/alpha/lib/deep/b.rs").is_some());
}

/// The app with its project's folder listed as `a.rs` and `b.rs`, on screen.
fn listed_tree() -> rune::Runtime<State> {
    let mut rt = crate::tests::runtime_at((1280.0, 800.0));
    rt.update_if(|s, _tx| {
        let root = s.active_project().and_then(|p| p.path.clone()).expect("the project has a folder");
        let file = |name: &str| Entry { name: name.into(), path: format!("{root}/{name}"), dir: false, ignored: false };
        let entries = vec![file("a.rs"), file("b.rs")];
        s.session.explorer.step(Tree::Root(Some(root.clone())));
        s.session.explorer.step(Tree::Listed { dir: root, result: Ok(entries) });
        s.session.explorer.effects.clear();
        s.layout_step(model::shell_layout::Event::SetSidePanelVisible(serde_json::json!(true)));
        true
    });
    rt.frame(0.05);
    rt.frame(0.1);
    rt
}

/// A long file name must not push the tree wider than its panel: it is cut, and the rows keep the panel's width.
#[test]
fn a_long_file_name_is_cut_and_does_not_widen_the_explorer() {
    let mut rt = listed_tree();
    let row = |rt: &rune::Runtime<State>, name: &str| {
        let text = rt.elements().into_iter().find(|e| !e.exiting && e.text.as_deref() == Some(name)).unwrap_or_else(|| panic!("{name} is not listed"));
        let row = rt.elements().into_iter().filter(|e| e.role == "treeitem" && text.path.starts_with(&e.path)).last().expect("its row").rect;
        (text, row)
    };
    let (short, before) = row(&rt, "a.rs");
    assert!(!short.text_cut);
    let long = format!("{}.rs", "a-very-long-name-".repeat(20));
    rt.update_if(|s, _tx| {
        let root = s.active_project().and_then(|p| p.path.clone()).expect("the project has a folder");
        let file = |name: &str| Entry { name: name.into(), path: format!("{root}/{name}"), dir: false, ignored: false };
        s.session.explorer.step(Tree::Listed { dir: root.clone(), result: Ok(vec![file("a.rs"), file(&long)]) });
        true
    });
    rt.frame(0.05);
    rt.frame(0.1);
    let (name, wide) = row(&rt, &long);
    assert_eq!((wide[0], wide[2]), (before[0], before[2]), "the long row is as wide as the others");
    assert_eq!(row(&rt, "a.rs").1[2], before[2], "and the others stay as they were");
    assert!(name.text_cut && name.rect[0] + name.rect[2] <= wide[0] + wide[2], "the name ends in its row: {:?} {wide:?}", name.rect);
}

fn shortcut(rt: &mut rune::Runtime<State>, key: Key) {
    rt.update_if(|s, tx| crate::keys::on_key(s, &KeyEvent { key: key.clone(), mods: Mods::default() }, tx));
    rt.frame(0.2);
}

#[test]
fn the_rename_and_delete_shortcuts_act_on_the_explorer_only_while_it_has_focus() {
    let mut rt = listed_tree();
    let root = rt.state.session.explorer.tree.root.clone().expect("a root");
    let a = format!("{root}/a.rs");
    rt.update_if(|s, _tx| {
        s.session.explorer.step(Tree::Select(a.clone()));
        true
    });
    shortcut(&mut rt, Key::Function(2));
    assert!(rt.state.session.explorer.tree.inline.is_none(), "F2 elsewhere leaves the explorer alone");
    crate::tests::tap(&mut rt, &ui::explorer::row_key(&a));
    shortcut(&mut rt, Key::Delete);
    assert_eq!(rt.state.session.explorer.tree.deleting.len(), 1, "Delete asks to delete the selection");
    rt.update_if(|s, _tx| {
        s.session.explorer.step(Tree::CancelDelete);
        true
    });
    crate::tests::tap(&mut rt, &ui::explorer::row_key(&a));
    shortcut(&mut rt, Key::Function(2));
    assert!(matches!(&rt.state.session.explorer.tree.inline, Some(model::explorer::Inline::Rename { entry }) if entry.path == a));
}

#[test]
fn a_search_match_opens_its_file_with_the_caret_waiting_for_its_line() {
    use model::explorer::search::{FileHits, Match};
    let mut rt = listed_tree();
    let root = rt.state.session.explorer.tree.root.clone().expect("a root");
    let path = format!("{root}/a.rs");
    let hits = FileHits { path: path.clone(), matches: vec![Match { line: 7, text: "fn main() {}".into() }] };
    rt.update_if(|s, _tx| {
        s.session.explorer.query = rune::TextEdit::new("main");
        let search = &mut s.session.explorer.tree.search;
        search.query = "main".into();
        search.completed = "main".into();
        search.results = vec![hits.clone()];
        search.files = Some(vec![]);
        true
    });
    rt.frame(0.3);
    rt.frame(0.35);
    assert!(crate::tests::present(&rt, "explorer-search-results"), "the results show for a query");
    assert!(!crate::tests::present(&rt, "explorer-rows"), "the tree gives way to current results");
    crate::tests::tap(&mut rt, &format!("explorer-search-match-{path}:7:0"));
    let tabs: Vec<String> = model::workspace::leaves(rt.state.session.workspace.root())
        .into_iter()
        .flat_map(|leaf| leaf.tabs.iter())
        .filter_map(|tab| match tab {
            model::workspace::Tab::Editor { file_path, .. } => Some(file_path.clone()),
            _ => None,
        })
        .collect();
    assert!(tabs.contains(&path), "the file opens in a tab: {tabs:?}");
    assert_eq!(rt.state.session.editors.lines.get(&path), Some(&7), "the caret waits for the file to load");
    assert_eq!(rt.state.session.explorer.tree.search.active.as_ref().map(|(p, l, _)| (p.as_str(), *l)), Some((path.as_str(), 7)));
}

fn editor_tabs(rt: &rune::Runtime<State>) -> Vec<String> {
    model::workspace::leaves(rt.state.session.workspace.root())
        .into_iter()
        .flat_map(|leaf| leaf.tabs.iter())
        .filter_map(|tab| match tab {
            model::workspace::Tab::Editor { file_path, .. } => Some(file_path.clone()),
            _ => None,
        })
        .collect()
}

fn press(rt: &mut rune::Runtime<State>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    rt.frame(0.5);
    rt.frame(0.55);
}

/// `a.rs` selected in the tree, and a finished search whose one result is `b.rs`, on screen.
fn searched(files_tab: bool) -> (rune::Runtime<State>, String, String) {
    use model::explorer::search::{FileHits, Match, Tab as SearchTab};
    let mut rt = listed_tree();
    let root = rt.state.session.explorer.tree.root.clone().expect("a root");
    let (a, b) = (format!("{root}/a.rs"), format!("{root}/b.rs"));
    let hits = FileHits { path: b.clone(), matches: vec![Match { line: 2, text: "fn b() {}".into() }] };
    rt.update_if(|s, _tx| {
        s.session.explorer.step(Tree::Select(a.clone()));
        s.session.explorer.query = rune::TextEdit::new("fn b");
        let search = &mut s.session.explorer.tree.search;
        search.query = "fn b".into();
        search.completed = "fn b".into();
        search.results = vec![hits.clone()];
        search.files = Some(vec![b.clone()]);
        if files_tab {
            search.pick_tab(SearchTab::Files);
        }
        true
    });
    rt.frame(0.3);
    rt.frame(0.35);
    assert!(!crate::tests::present(&rt, "explorer-rows"), "the results stand in for the tree");
    (rt, a, b)
}

#[test]
fn return_on_a_focused_search_result_opens_the_match_not_the_hidden_tree_selection() {
    let (mut rt, a, b) = searched(false);
    let key = format!("explorer-search-match-{b}:2:0");
    rt.update_if(|_s, tx| {
        tx.focus(key.clone(), false);
        true
    });
    rt.frame(0.4);
    press(&mut rt, Key::Enter, Mods::default());
    let tabs = editor_tabs(&rt);
    assert!(tabs.contains(&b), "the match opens: {tabs:?}");
    assert!(!tabs.contains(&a), "the tree's hidden selection does not open: {tabs:?}");
    assert_eq!(rt.state.session.editors.lines.get(&b), Some(&2));
}

#[test]
fn keys_from_the_search_field_skip_the_hidden_tree_and_reach_the_results() {
    let (mut rt, a, b) = searched(true);
    rt.update_if(|_s, tx| {
        tx.focus(ui::explorer::SEARCH_KEY, false);
        true
    });
    rt.frame(0.4);
    press(&mut rt, Key::Down, Mods::default());
    assert_eq!(rt.state.session.explorer.tree.selected.as_deref(), Some(a.as_str()), "Down does not walk the hidden tree");
    let ctrl = Mods { ctrl: true, ..Mods::default() };
    press(&mut rt, Key::Text("a".into()), ctrl);
    press(&mut rt, Key::Text("c".into()), ctrl);
    assert!(rt.state.session.explorer.tree.clipboard.is_none(), "Ctrl+C does not copy the hidden selection");
    assert_eq!(rt.state.session.explorer.tree.selection.len(), 1, "Ctrl+A does not select the hidden rows");
    press(&mut rt, Key::Enter, Mods::default());
    let tabs = editor_tabs(&rt);
    assert!(tabs.contains(&b) && !tabs.contains(&a), "Return opens the first file result: {tabs:?}");
}

#[test]
fn shift_with_an_arrow_leaves_the_tree_alone() {
    let mut rt = listed_tree();
    let root = rt.state.session.explorer.tree.root.clone().expect("a root");
    let a = format!("{root}/a.rs");
    crate::tests::tap(&mut rt, &ui::explorer::row_key(&a));
    press(&mut rt, Key::Down, Mods { shift: true, ..Mods::default() });
    assert_eq!(rt.state.session.explorer.tree.selected.as_deref(), Some(a.as_str()));
    press(&mut rt, Key::Down, Mods::default());
    assert_eq!(rt.state.session.explorer.tree.selected, Some(format!("{root}/b.rs")));
}

/// `poll`'s blur check, with the focus as the frame left it. The test runtime does not run `poll`.
fn name_blur(rt: &mut rune::Runtime<State>) -> bool {
    let mut cancelled = false;
    rt.update(|s, tx| {
        let focused = tx.focused().map(str::to_owned);
        cancelled = s.explorer_name_blur(focused.as_deref());
    });
    rt.frame(0.016);
    cancelled
}

#[test]
fn blur_cancels_an_inline_name_after_the_field_has_had_focus() {
    let mut rt = listed_tree();
    rt.update_if(|s, _| {
        s.session.explorer.step(model::explorer::Event::StartCreate { parent: None, kind: model::explorer::Kind::File });
        true
    });
    rt.frame(0.05);
    rt.frame(0.08);
    assert!(crate::tests::present(&rt, ui::explorer::NAME_KEY), "New File draws the name field");
    rt.update_if(|_, tx| {
        tx.focus(ui::explorer::NAME_KEY, false);
        true
    });
    rt.frame(0.1);
    rt.frame(0.12);
    assert!(!name_blur(&mut rt), "focus on the field keeps the input");
    rt.update(|_, tx| tx.blur());
    rt.frame(0.14);
    assert!(name_blur(&mut rt), "focus leaving the field cancels it");
    assert!(rt.state.session.explorer.tree.inline.is_none());
}

#[test]
fn a_create_stays_on_screen_while_a_search_hides_the_tree() {
    let mut rt = listed_tree();
    rt.update_if(|s, _| {
        s.session.explorer.step(model::explorer::Event::StartCreate { parent: None, kind: model::explorer::Kind::Folder });
        s.session.explorer.query = rune::TextEdit::new("main");
        let search = &mut s.session.explorer.tree.search;
        search.query = "main".into();
        search.completed = "main".into();
        search.due = None;
        true
    });
    rt.frame(0.2);
    assert!(!rt.state.session.explorer.tree.search.shows_tree(), "the query hides the tree");
    assert!(rt.find(ui::explorer::NAME_KEY).is_some(), "the name field stays above the results");
    assert!(rt.state.session.explorer.tree.inline.is_some());
}

#[test]
fn a_live_link_retries_a_failed_root_and_leaves_a_listed_one() {
    use client::link::Status;
    use client::ws::Output;
    let mut s = State::default();
    s.session.status = Status::Reconnecting { tries: 1, delay_s: 1.0 };
    s.session.explorer.step(model::explorer::Event::Root(Some("/w/alpha".into())));
    s.session.explorer.step(model::explorer::Event::Listed { dir: "/w/alpha".into(), result: Err("nope".into()) });
    s.session.explorer.effects.clear();
    s.apply(Output::Status(Status::Live));
    assert!(matches!(s.session.explorer.tree.listings.get("/w/alpha"), Some(model::explorer::Listing::Loading)));
    assert!(s.session.explorer.effects.iter().any(|e| matches!(e, model::explorer::Effect::List(d) if d == "/w/alpha")));
    s.session.explorer.effects.clear();
    s.session.explorer.step(model::explorer::Event::Listed { dir: "/w/alpha".into(), result: Ok(vec![]) });
    s.apply(Output::Status(Status::Live));
    assert!(s.session.explorer.effects.is_empty(), "a link that is already live does not list the root again");
}

#[test]
fn a_match_in_a_file_that_opens_without_a_text_doc_leaves_no_line_waiting() {
    let mut s = editing(&[]);
    s.session.editors.reveal_line("/w/alpha/logo.png", 4);
    s.sync_editors();
    assert!(s.session.editors.lines.is_empty(), "no doc will ever take the line");
}

const A: &str = "/w/alpha/a.rs";
const B: &str = "/w/alpha/b.rs";

/// `a.rs` holding unsaved edits, on a host that answers nothing by itself.
fn editing_on_a_host() -> State {
    let mut s = editing(&[A]);
    s.session.host = Some(crate::host::Host::quiet());
    s
}

fn rename_asked(s: &mut State) {
    s.session.explorer.effects.push(model::explorer::Effect::Run(Op::Rename { from: A.into(), to: B.into() }));
    s.run_explorer_effects();
}

fn rename_sent(s: &State) -> bool {
    s.session.editor_host.renames.iter().any(|hold| hold.from == A && hold.sent)
}

fn rename_answered(s: &mut State, result: Result<serde_json::Value, client::http::HttpError>) {
    s.explorer_fetched(crate::host::Fetch::ExplorerOp(Op::Rename { from: A.into(), to: B.into() }), result);
}

fn write_answered(s: &mut State, path: &str, content: &str) {
    s.editor_fetched(crate::host::Fetch::FileWrite { path: path.into(), content: content.into() }, Ok(serde_json::Value::Null));
}

#[test]
fn a_rename_waits_for_the_auto_save_in_flight_and_the_file_keeps_saving_under_its_new_name() {
    let mut s = editing_on_a_host();
    s.set_setting("editorAutoSaveDelayMs", serde_json::json!(1000));
    s.set_setting("editorAutoSave", serde_json::json!(true));
    s.now = 10.0;
    s.auto_save_tick(10.0);
    s.now = 11.0;
    s.auto_save_tick(11.0);
    assert_eq!(s.session.editors.docs.docs[A].saving.as_deref(), Some("xdisk"), "the auto save is on the wire");

    rename_asked(&mut s);
    assert!(!rename_sent(&s), "the rename waits for the write in flight");
    s.session.editors.key(A, &KeyEvent { key: Key::Text("y".into()), mods: Mods::default() });
    write_answered(&mut s, A, "xdisk");
    assert!(rename_sent(&s), "the write landed, so the rename goes");

    for now in [13.0, 14.0] {
        s.now = now;
        s.auto_save_tick(now);
    }
    let doc = &s.session.editors.docs.docs[A];
    assert!(doc.saving.is_none() && doc.is_dirty(), "a write asked for during the rename waits for it");
    assert_eq!(s.session.editor_host.writes.len(), 1);

    rename_answered(&mut s, Ok(serde_json::Value::Null));
    let doc = &s.session.editors.docs.docs[B];
    let text = doc.editor.text();
    assert_eq!(doc.saving.as_deref(), Some(text.as_str()), "the held save writes the new path");
    assert_eq!(s.session.editor_host.writes.last().map(|w| w.0.as_str()), Some(B));
    write_answered(&mut s, B, &text);
    let doc = &s.session.editors.docs.docs[B];
    assert!(doc.saving.is_none() && !doc.is_dirty(), "the file keeps saving under its new name");
    assert!(s.toasts.visible().is_empty(), "both writes were auto saves");
}

#[test]
fn a_save_asked_for_during_a_rename_that_fails_writes_the_old_path() {
    let mut s = editing_on_a_host();
    rename_asked(&mut s);
    assert!(rename_sent(&s), "nothing in flight: the rename goes at once");
    s.session.editors.save(A);
    s.run_editor_effects();
    assert!(s.session.editor_host.writes.is_empty(), "the save waits for the rename");
    rename_answered(&mut s, Err(client::http::HttpError::Refused { status: 409, code: "EXISTS".into(), message: "taken".into() }));
    assert!(s.session.editor_host.renames.is_empty());
    assert_eq!(s.session.editor_host.writes.iter().map(|w| w.0.as_str()).collect::<Vec<_>>(), [A]);
    write_answered(&mut s, A, "xdisk");
    assert!(s.toasts.visible().iter().any(|t| t.title == "a.rs saved"));
}

#[test]
fn an_overwrite_held_by_a_rename_stays_an_overwrite_when_a_save_follows() {
    let mut s = editing_on_a_host();
    rename_asked(&mut s);
    s.session.editors.step(Event::Overwrite { path: A.into() });
    s.run_editor_effects();
    s.session.editors.save(A);
    s.run_editor_effects();
    assert!(s.session.editor_host.writes.is_empty(), "both wait for the rename");
    rename_answered(&mut s, Ok(serde_json::Value::Null));
    assert_eq!(s.session.editor_host.writes.iter().map(|w| (w.0.as_str(), w.2.as_deref())).collect::<Vec<_>>(), [(B, None)]);
}

#[test]
fn a_save_held_by_a_rename_arms_no_auto_save_and_writes_the_later_edits_with_its_toast() {
    let mut s = editing_on_a_host();
    s.set_setting("editorAutoSaveDelayMs", serde_json::json!(1000));
    s.set_setting("editorAutoSave", serde_json::json!(true));
    rename_asked(&mut s);
    s.session.editors.save(A);
    s.run_editor_effects();
    s.session.editors.key(A, &KeyEvent { key: Key::Text("y".into()), mods: Mods::default() });
    for now in [10.0, 11.0, 12.0] {
        s.now = now;
        s.auto_save_tick(now);
        assert_eq!(s.next_auto_save(), None, "no auto save timer runs for a held save");
    }
    assert!(!s.session.editor_host.auto.writing.contains(A), "no auto save came due");
    assert!(s.session.editor_host.writes.is_empty());
    rename_answered(&mut s, Ok(serde_json::Value::Null));
    assert_eq!(s.session.editor_host.writes, [(B.to_owned(), "xydisk".to_owned(), Some(sha256_hex("disk")))]);
    write_answered(&mut s, B, "xydisk");
    assert!(s.toasts.visible().iter().any(|t| t.title == "b.rs saved"));
}

#[test]
fn auto_save_picks_a_file_up_again_once_its_held_save_is_released_and_fails() {
    let mut s = editing_on_a_host();
    s.set_setting("editorAutoSaveDelayMs", serde_json::json!(1000));
    s.set_setting("editorAutoSave", serde_json::json!(true));
    rename_asked(&mut s);
    s.session.editors.save(A);
    s.run_editor_effects();
    s.session.editors.key(A, &KeyEvent { key: Key::Text("y".into()), mods: Mods::default() });
    s.now = 10.0;
    s.auto_save_tick(10.0);
    assert_eq!(s.next_auto_save(), None, "held");
    rename_answered(&mut s, Err(client::http::HttpError::Refused { status: 409, code: "EXISTS".into(), message: "taken".into() }));
    assert_eq!(s.session.editor_host.writes.iter().map(|w| (w.0.as_str(), w.1.as_str())).collect::<Vec<_>>(), [(A, "xydisk")]);
    s.editor_fetched(
        crate::host::Fetch::FileWrite { path: A.into(), content: "xydisk".into() },
        Err(client::http::HttpError::Refused { status: 500, code: "WRITE_FAILED".into(), message: "disk full".into() }),
    );
    s.now = 11.0;
    s.auto_save_tick(11.0);
    assert_eq!(s.next_auto_save(), Some(12.0), "the dirty buffer is auto saved again");
}

/// A project on screen rooted under a folder another project renames still follows it: the
/// roots overlap, so its open file moved on disk too.
#[test]
fn a_rename_answering_after_its_project_was_left_moves_the_visible_projects_overlapping_files() {
    let mut s = State::default();
    s.session.host = Some(crate::host::Host::quiet());
    activate_project(&mut s, "project-a", "/p", "/p/src/a.md", true);
    let rename = Op::Rename { from: "/p/src".into(), to: "/p/lib".into() };
    s.session.explorer.effects.push(model::explorer::Effect::Run(rename.clone()));
    s.run_explorer_effects();
    assert!(s.session.editor_host.renames.iter().any(|hold| hold.sent), "project A's rename is on the wire");

    activate_project(&mut s, "project-b", "/p/src", "/p/src/b.md", false);
    s.sync_editors();
    s.explorer_fetched(crate::host::Fetch::ExplorerOp(rename), Ok(serde_json::Value::Null));

    let tabs: Vec<String> = model::workspace::leaves(s.session.workspace.root())
        .into_iter()
        .flat_map(|leaf| leaf.tabs.iter())
        .filter_map(|tab| match tab {
            model::workspace::Tab::Editor { file_path, .. } => Some(file_path.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(tabs, ["/p/lib/b.md"], "project B's tab follows its folder");
    assert!(s.session.workspace.files.get("/p/lib/b.md").is_some(), "and its record");
    assert!(s.session.workspace.files.get("/p/src/b.md").is_none());
}

/// One project, rooted at `root`, with `path` open in a tab and its record.
fn activate_project(s: &mut State, project: &str, root: &str, path: &str, dirty: bool) {
    let record = serde_json::json!({
        "_version": 1,
        "data": {
            "openFiles": [{
                "filePath": path,
                "cursorPosition": { "line": 1, "col": 1 },
                "scrollTop": 0.0,
                "viewMode": "code",
                "isDirty": dirty,
                "draftContent": if dirty { serde_json::Value::String("unsaved draft".into()) } else { serde_json::Value::Null },
                "lastModified": 1000.0
            }],
            "activeFilePath": serde_json::Value::Null,
            "expandedDirs": [],
            "activeTabId": model::workspace::editor_tab_id(path),
            "paneLayout": { "type": "leaf", "id": "left", "tabs": [{ "type": "editor", "filePath": path }], "activeTabId": model::workspace::editor_tab_id(path) },
            "activePaneId": "left"
        }
    });
    let hydrated = model::persistence::hydrate(Some(record), Some(root), &[], None, s.session.workspace.ids(), &mut Vec::new());
    s.activate_workspace(project, Some(hydrated));
}

/// The explorer's new root reads its git status, but not while a git write holds the index:
/// the read goes out once, after the write settles.
#[test]
fn a_new_roots_status_read_waits_for_a_git_write_to_settle() {
    let mut s = crate::git_tests::on_alpha();
    crate::git_tests::answer_all(&mut s, crate::git_tests::host);
    s.session.explorer.step(Tree::Root(None));
    s.session.git.mutating = true;
    let status = |s: &State| s.session.git.unsent.iter().filter(|(_, r)| r.path == "/git/status").count();
    s.sync_explorer();
    assert_eq!(status(&s), 0, "no read during the write");
    s.session.git.mutating = false;
    s.sync_explorer();
    assert_eq!(status(&s), 1, "the read once the write settles");
    s.sync_explorer();
    assert_eq!(status(&s), 1, "and only once");
}

static OPENED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn count(_: &str) -> Result<(), String> {
    OPENED.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    Ok(())
}

pub(crate) fn install_openers() {
    crate::explorer_host::set_openers(crate::explorer_host::Openers { open_external: count, reveal: count });
}

#[test]
fn the_desktop_openers_are_offered_only_while_the_host_is_this_machine() {
    assert!(crate::explorer_host::openers_offered(true, true));
    assert!(!crate::explorer_host::openers_offered(true, false), "a remote host's paths are not on this machine");
    assert!(!crate::explorer_host::openers_offered(false, true), "the web has no openers");
    install_openers();
    let mut s = State::default();
    s.host_switcher.active_host_id = model::remote_cache::LOCAL_HOST_ID.to_owned();
    s.host_switcher.is_local_supervised = true;
    let local = crate::explorer_host::hooks(&s);
    assert!(local.open_external.is_some() && local.reveal.is_some(), "Open with External App and Show in File Manager");
    s.host_switcher.is_local_supervised = false;
    let remote = crate::explorer_host::hooks(&s);
    assert!(remote.open_external.is_none() && remote.reveal.is_none(), "neither is offered for a remote host");
}

#[test]
fn an_opener_press_on_a_remote_host_opens_nothing_and_on_the_local_host_opens_once() {
    use std::sync::atomic::Ordering;
    install_openers();
    let mut s = State::default();
    s.host_switcher.is_local_supervised = false;
    let before = OPENED.load(Ordering::SeqCst);
    crate::explorer_host::open_external(&mut s, "/w/alpha/a.txt");
    crate::explorer_host::reveal(&mut s, "/w/alpha/a.txt");
    assert_eq!(OPENED.load(Ordering::SeqCst), before, "a stale menu press reaches no opener");
    assert!(s.toasts.visible().is_empty(), "ignored without an error toast");
    s.host_switcher.active_host_id = model::remote_cache::LOCAL_HOST_ID.to_owned();
    s.host_switcher.is_local_supervised = true;
    crate::explorer_host::open_external(&mut s, "/w/alpha/a.txt");
    assert_eq!(OPENED.load(Ordering::SeqCst), before + 1);
}

#[test]
fn a_new_file_in_a_folder_that_will_not_list_toasts_and_opens_no_input() {
    use crate::explorer_host::{TARGET_FAILED, TARGET_FAILED_BODY};
    let mut s = State::default();
    s.session.explorer.step(Tree::Root(Some("/w/alpha".into())));
    s.session.explorer.step(Tree::Listed { dir: "/w/alpha".into(), result: Ok(vec![]) });
    s.session.explorer.step(Tree::StartCreate { parent: Some("/w/alpha/src".into()), kind: model::explorer::Kind::File });
    assert!(s.session.explorer.tree.inline.is_some(), "the row waits on the folder's listing");
    s.explorer_listed("/w/alpha/src".into(), Err("denied".into()));
    assert!(s.session.explorer.tree.inline.is_none(), "no input row opens in a folder that is not on screen");
    let toasts: Vec<_> = s.toasts.visible().iter().map(|t| (t.title.clone(), t.description.clone())).collect();
    assert_eq!(toasts, [(TARGET_FAILED.to_owned(), Some(TARGET_FAILED_BODY.to_owned()))]);
    assert_eq!(TARGET_FAILED, "Could not open the target directory");
    assert_eq!(TARGET_FAILED_BODY, "The folder could not be expanded. Try again once the tree is loaded.");
}

#[test]
fn a_listing_that_answers_in_time_opens_the_row_and_a_refresh_failure_stays_silent() {
    let mut s = State::default();
    s.session.explorer.step(Tree::Root(Some("/w/alpha".into())));
    s.session.explorer.step(Tree::Listed { dir: "/w/alpha".into(), result: Ok(vec![]) });
    s.session.explorer.step(Tree::StartCreate { parent: Some("/w/alpha/src".into()), kind: model::explorer::Kind::Folder });
    s.explorer_listed("/w/alpha/src".into(), Ok(vec![]));
    assert!(s.session.explorer.tree.inline.is_some());
    s.explorer_listed("/w/alpha/src".into(), Err("flaky".into()));
    assert!(s.session.explorer.tree.inline.is_some(), "a refresh of a listed folder fails silently, as in React");
    assert!(s.toasts.visible().is_empty());
}

#[test]
fn a_tab_that_waits_for_its_save_closes_under_its_new_name() {
    let mut s = editing_on_a_host();
    s.session.workspace.step(model::workspace::Event::AddEditorTab(A.into(), None));
    let shows = |s: &State, path: &str| {
        let id = model::workspace::editor_tab_id(path);
        model::workspace::leaves(s.session.workspace.root()).iter().any(|leaf| leaf.tabs.iter().any(|tab| tab.id() == id))
    };
    rename_asked(&mut s);
    assert!(rename_sent(&s));
    s.session.workspace.close(&model::workspace::editor_tab_id(A));
    s.session.workspace.save_and_close();
    s.session.workspace.requests.clear();
    s.save_and_close(A.into());
    assert!(s.session.editor_host.writes.is_empty(), "the save waits for the rename");
    rename_answered(&mut s, Ok(serde_json::Value::Null));
    assert!(shows(&s, B), "it waits under the new name");
    write_answered(&mut s, B, "xdisk");
    assert!(!shows(&s, B), "it is saved");
}

/// Whether names that differ in case are one file: the host's system says so. Its paths are only
/// asked when it doesn't say what it is.
#[test]
fn the_hosts_system_decides_whether_names_fold_their_case() {
    let folds = |os: Option<&str>, root: &str| {
        let mut s = State::default();
        s.session.composer.selector.acp_catalog = os.map(|os| serde_json::json!({ "host": { "os": os }, "agents": [] }));
        s.server_folds_case(Some(root))
    };
    for (os, root, want) in [
        (Some("linux"), "/Users/me/p", false),
        (Some("macos"), "/w/p", true),
        (Some("windows"), "/w/p", true),
        (None, "/w/p", false),
        (None, "/Users/me/p", true),
        (None, r"C:\p", true),
        (None, r"\\server\p", true),
    ] {
        assert_eq!(folds(os, root), want, "{os:?} {root}");
    }
}

/// People look for `.env` and `.github` in the tree. What git ignores is dimmed, so it is out of the way and still there.
#[test]
fn the_tree_lists_dotfiles_and_dims_what_git_ignores() {
    let mut rt = listed_tree();
    let names = [(".git", "directory", false), (".github", "directory", false), ("node_modules", "directory", true), (".env", "file", true), ("a.rs", "file", false)];
    rt.update_if(|s, _tx| {
        let root = s.active_project().and_then(|p| p.path.clone()).expect("the project has a folder");
        let row = |(name, kind, ignored): (&str, &str, bool)| serde_json::json!({ "name": name, "path": format!("{root}/{name}"), "type": kind, "ignored": ignored });
        let answer = serde_json::json!(names.map(row));
        s.session.explorer.step(Tree::Listed { dir: root, result: Ok(Entry::parse_listing(&answer).expect("a listing")) });
        true
    });
    for _ in 0..10 {
        rt.frame(0.1);
    }
    let ink = |name: &str| {
        let row = rt.elements().into_iter().find(|e| !e.exiting && e.text.as_deref() == Some(name)).unwrap_or_else(|| panic!("{name} is not listed"));
        row.text_color.expect("a colour").a * row.opacity
    };
    for (name, _, ignored) in names {
        assert_eq!(ink(name) < 0.9, ignored, "{name} dimmed: ink {}", ink(name));
    }
}
