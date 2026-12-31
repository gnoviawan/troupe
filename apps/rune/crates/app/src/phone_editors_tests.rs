use model::persistence::{Cursor, OpenFile, ViewMode};
use model::workspace::Event;
use rune::Runtime;
use troupe_protocol::ws::WsRequestType::{StoreRead, StoreWrite};

use super::{label, rows};
use crate::phone_terminals::Section;
use crate::State;
use crate::tests::{present, tap};

/// A phone showing project `p-a`, with `open` applied to its workspace, and the drawer open.
fn drawer(open: impl FnOnce(&mut State)) -> Runtime<State> {
    let mut s = crate::tests::showing_alpha();
    s.apply(client::ws::Output::Reply { call: 8, result: Ok(None) });
    s.apply(client::ws::Output::Reply { call: 9, result: Ok(None) });
    open(&mut s);
    let mut rt = crate::tests::runtime_with(s, (390.0, 844.0));
    tap(&mut rt, "phone-menu");
    rt.frame(0.3);
    rt
}

fn labels(rt: &Runtime<State>) -> Vec<String> {
    rows(&rt.state).iter().map(|r| label(&rt.state, &r.tab)).collect()
}

fn element_label(rt: &Runtime<State>, key: &str) -> Option<String> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).and_then(|e| e.label)
}

fn texts(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect()
}

fn active_tab(s: &State) -> Option<String> {
    let pane = s.session.workspace.tree().active_pane_id.clone();
    model::workspace::leaves(s.session.workspace.root()).into_iter().find(|l| l.id == pane).and_then(|l| l.active_tab_id.clone())
}

fn open_file(path: &str, dirty: bool) -> OpenFile {
    OpenFile {
        file_path: path.into(),
        cursor_position: Cursor { line: 1, col: 1 },
        scroll_top: 0.0,
        view_mode: ViewMode::Code,
        is_dirty: dirty,
        draft_content: None,
        last_modified: 0.0,
    }
}

#[test]
fn the_drawer_has_an_editors_tab_that_lists_editor_kind_tabs() {
    let mut rt = drawer(|s| {
        s.session.workspace.step(Event::AddGitHistoryTab("/w/alpha".into(), None));
        s.session.workspace.step(Event::AddEditorTab("/w/alpha/src/main.rs".into(), None));
        s.session.workspace.step(Event::AddGitTab("/w/alpha".into(), None));
        s.session.workspace.step(Event::AddDiffTab("/w/alpha".into(), "src/lib.rs".into(), true, None));
    });
    assert_eq!(rt.state.phone.section, Section::Editors, "a Diff tab shows, so Editors is preselected");
    assert_eq!(element_label(&rt, "drawer-tab-editors").as_deref(), Some("Editors"));
    assert_eq!(labels(&rt), ["main.rs", "Git Changes", "lib.rs (staged)"], "Git History belongs to no section");
    for r in rows(&rt.state) {
        assert!(present(&rt, &format!("drawer-editor-{}", r.tab.id())));
        assert!(present(&rt, &format!("drawer-editor-close-{}", r.tab.id())));
    }
    assert!(!present(&rt, "drawer-search"), "the chat search is the Chats section's");
    assert_eq!(element_label(&rt, "drawer-browse-files").as_deref(), Some("Browse files"));
    tap(&mut rt, "drawer-tab-chats");
    assert!(present(&rt, "drawer-search"));
    tap(&mut rt, "drawer-tab-editors");
    assert_eq!(rt.state.phone.section, Section::Editors);
    assert!(rt.state.overlays.is_open(crate::DRAWER), "a section tab switches the list without closing");
}

#[test]
fn no_open_editors_says_so() {
    let mut rt = drawer(|_| {});
    tap(&mut rt, "drawer-tab-editors");
    assert!(present(&rt, "drawer-editors-empty"));
    assert!(texts(&rt).iter().any(|t| t == "No open editors"));
}

#[test]
fn browse_files_hands_off_to_the_files_sheet() {
    let mut rt = drawer(|_| {});
    tap(&mut rt, "drawer-tab-editors");
    tap(&mut rt, "drawer-browse-files");
    assert!(!rt.state.overlays.is_open(crate::DRAWER));
    assert!(rt.state.overlays.is_open(ui::explorer::FILES));
}

#[test]
fn a_row_shows_its_tab_and_closes_the_drawer() {
    let mut rt = drawer(|s| {
        s.session.workspace.step(Event::AddEditorTab("/w/alpha/a.md".into(), None));
        s.session.workspace.step(Event::AddEditorTab("/w/alpha/b.md".into(), None));
    });
    let first = rows(&rt.state).remove(0);
    assert_ne!(active_tab(&rt.state).as_deref(), Some(first.tab.id()));
    tap(&mut rt, &format!("drawer-editor-{}", first.tab.id()));
    assert_eq!(active_tab(&rt.state).as_deref(), Some(first.tab.id()));
    assert!(!rt.state.overlays.is_open(crate::DRAWER));
}

#[test]
fn close_removes_a_clean_tab_and_asks_first_for_a_dirty_one() {
    let mut rt = drawer(|s| {
        s.session.workspace.step(Event::AddEditorTab("/w/alpha/clean.md".into(), None));
        s.session.workspace.step(Event::AddEditorTab("/w/alpha/dirty.md".into(), None));
        s.session.workspace.files.open.push(open_file("/w/alpha/clean.md", false));
        s.session.workspace.files.open.push(open_file("/w/alpha/dirty.md", true));
    });
    let [clean, dirty]: [super::EditorRow; 2] = rows(&rt.state).try_into().expect("two rows");
    assert_eq!(element_label(&rt, &format!("drawer-editor-{}", dirty.tab.id())).as_deref(), Some("dirty.md, unsaved changes"));
    assert!(present(&rt, &format!("drawer-editor-dirty-{}", dirty.tab.id())), "the dirty dot");
    assert!(!present(&rt, &format!("drawer-editor-dirty-{}", clean.tab.id())));
    assert_eq!(element_label(&rt, &format!("drawer-editor-close-{}", clean.tab.id())).as_deref(), Some("Close clean.md"));
    tap(&mut rt, &format!("drawer-editor-close-{}", clean.tab.id()));
    assert_eq!(labels(&rt), ["dirty.md"], "a clean file closes at once");
    assert!(rt.state.overlays.is_open(crate::DRAWER), "and the drawer stays");
    tap(&mut rt, &format!("drawer-editor-close-{}", dirty.tab.id()));
    assert_eq!(rt.state.session.workspace.confirm_close.as_deref(), Some("/w/alpha/dirty.md"), "a dirty file asks first");
    assert_eq!(labels(&rt), ["dirty.md"]);
    assert!(!rt.state.overlays.is_open(crate::DRAWER), "and the drawer gets out of the confirm's way");
}

#[test]
fn labels_follow_reacts_editor_tab_label() {
    let mut s = crate::tests::showing_alpha();
    let tab = |e: Event, s: &mut State| {
        s.session.workspace.step(e);
        rows(s).pop().expect("a row").tab
    };
    let commit = tab(Event::AddCommitDiffTab("/w".into(), "0123456789abc".into(), "src/x.rs".into(), None, None), &mut s);
    assert_eq!(label(&s, &commit), "x.rs @ 0123456");
    let canvas = tab(Event::AddCanvasTab("p-a".into(), "/w/doc.figcraft".into(), None), &mut s);
    assert_eq!(label(&s, &canvas), "doc.figcraft");
    let browser = tab(Event::AddBrowserTab("bt-1".into(), None), &mut s);
    assert_eq!(label(&s, &browser), "Browser", "no page known yet");
}

#[test]
fn every_section_pill_fills_with_primary_fill() {
    let mut rt = drawer(|_| {});
    let fill = |rt: &Runtime<State>, key: &str| {
        rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("no {key}")).fill
    };
    let want = rt.state.tokens().colors.primary_fill;
    for (tab, pill) in [
        ("drawer-tab-chats", "drawer-new-chat-fill"),
        ("drawer-tab-terminals", "drawer-new-terminal-fill"),
        ("drawer-tab-editors", "drawer-browse-files-fill"),
    ] {
        tap(&mut rt, tab);
        rt.frame(1.0);
        assert_eq!(fill(&rt, pill), want, "{pill} uses bg-primary-fill");
    }
}

#[test]
fn closing_the_second_panes_duplicate_editor_row_leaves_the_first_panes_tab_open() {
    use model::workspace::{Direction, Tab};
    let mut rt = drawer(|s| {
        s.session.workspace.step(Event::AddEditorTab("/w/alpha/a.ts".into(), None));
        let pane1 = model::workspace::leaves(s.session.workspace.root())[0].id.clone();
        s.session.workspace.step(Event::SplitPane(
            pane1,
            Direction::Horizontal,
            Tab::Editor {
                id: model::workspace::editor_tab_id("/w/alpha/a.ts"),
                file_path: "/w/alpha/a.ts".into(),
            },
            None,
            None,
        ));
        let pane2 = model::workspace::leaves(s.session.workspace.root())[1].id.clone();
        s.session.workspace.step(Event::AddTabToPane(
            pane2,
            Tab::Editor {
                id: model::workspace::editor_tab_id("/w/alpha/b.ts"),
                file_path: "/w/alpha/b.ts".into(),
            },
            None,
        ));
        s.session.workspace.files.open.push(open_file("/w/alpha/a.ts", false));
        s.session.workspace.files.open.push(open_file("/w/alpha/b.ts", false));
    });
    let initial = rows(&rt.state);
    assert_eq!(initial.len(), 3);
    let (pane1, pane2) = (initial[0].pane.clone(), initial[1].pane.clone());
    assert_ne!(pane1, pane2);
    let tab_id = model::workspace::editor_tab_id("/w/alpha/a.ts");

    tap(&mut rt, &format!("drawer-editor-close-{pane2}-{tab_id}"));

    let remaining = rows(&rt.state);
    assert_eq!(
        remaining.iter().map(|r| (r.pane.as_str(), r.tab.id())).collect::<Vec<_>>(),
        [(pane1.as_str(), tab_id.as_str()), (pane2.as_str(), "edit-/w/alpha/b.ts")],
        "closing pane 2's row leaves pane 1's duplicate tab open"
    );
    assert!(
        rt.state.session.workspace.files.get("/w/alpha/a.ts").is_some(),
        "shared open file record stays open while pane 1 still holds a.ts"
    );
}

#[test]
fn a_toast_over_the_open_drawer_can_be_read_and_dismissed() {
    let mut s = crate::tests::showing_alpha();
    s.apply(client::ws::Output::Reply { call: 8, result: Ok(None) });
    let mut rt = rune::Runtime::new(s, crate::view, (390.0, 844.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    crate::tests::tap(&mut rt, "phone-menu");
    rt.frame(0.3);
    rt.update_if(|s, _| {
        s.toasts.push(s.now, ui::overlay::ToastKind::Success, "Chat reference copied", None);
        true
    });
    rt.frame(0.35);
    rt.frame(0.6);
    let toast = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.text.as_deref() == Some("Chat reference copied"))
        .expect("the toast shows");
    assert!(!toast.inert, "the drawer leaves the toast reachable");
    assert!(rt.state.overlays.is_open(crate::DRAWER), "the drawer stays open");
}

/// #2525 (6c, 6e): the drawer opens on its Close, not the chat search, so a phone keeps its
/// keyboard down, and the search reads as React's ("Search chats…").
#[test]
fn the_drawer_opens_with_its_search_unfocused() {
    let rt = drawer(|_| {});
    let search = rt.elements().into_iter().find(|e| e.label.as_deref() == Some("Search chats")).expect("the search field");
    assert!(!search.focused, "the search field does not take focus on open");
    assert!(rt.elements().into_iter().any(|e| e.key.as_deref() == Some("drawer-close") && e.focused), "with no chat on screen it lands on Close");
    let source = include_str!("phone.rs");
    assert!(source.contains("\"Search chats…\""), "React's placeholder, with its ellipsis");
}

/// The store calls for alpha's Files folder.
fn folder_calls(s: &State, kind: troupe_protocol::ws::WsRequestType) -> Vec<(u64, serde_json::Value)> {
    s.session.sync.sent.iter().filter_map(|c| match c {
        client::ws::Command::Call { call, kind: k, payload, .. } if *k == kind && payload["key"].as_str().is_some_and(|key| key.ends_with("mobile-file-explorer/p-a")) => Some((*call, payload.clone())),
        _ => None,
    }).collect()
}

/// The Files sheet opened for the first time in alpha, and the call that asks for its folder.
fn files_opened() -> (rune::Runtime<State>, u64) {
    let mut rt = drawer(|_| {});
    rt.state.session.explorer.step(model::explorer::Event::Root(Some("/w/alpha".into())));
    rt.update_if(|s, _| {
        s.open_files();
        true
    });
    assert_eq!(rt.state.session.explorer.phone_folder().as_deref(), Some("/w/alpha"), "until the answer comes");
    let (call, _) = folder_calls(&rt.state, StoreRead).pop().expect("the folder is asked for");
    (rt, call)
}

fn answer_folder(s: &mut State, call: u64, stored: &str) {
    s.apply(client::ws::Output::Reply { call, result: Ok(Some(serde_json::json!({ "revision": 1, "value": { "_version": 1, "data": stored } }))) });
}

fn refuse_call(s: &mut State, call: u64) {
    let error = troupe_protocol::ws::WsError { code: "CLOSED".into(), message: "gone".into(), details: None };
    s.apply(client::ws::Output::Reply { call, result: Err(error) });
}

fn written(s: &State) -> Vec<String> {
    folder_calls(s, StoreWrite).into_iter().map(|(_, p)| p["value"]["data"].as_str().unwrap_or_default().to_owned()).collect()
}

/// `mobileFileExplorerFolder`: the sheet opens where it was left, per project, after a reload too.
#[test]
fn the_files_sheet_opens_where_it_was_left() {
    let shown = |s: &State| s.session.explorer.phone_folder();
    let (mut rt, call) = files_opened();
    answer_folder(&mut rt.state, call, "/w/alpha/src");
    assert_eq!(shown(&rt.state).as_deref(), Some("/w/alpha/src"));
    crate::tests::polled(&mut rt);
    assert!(written(&rt.state).is_empty(), "nothing moved");
    rt.state.session.explorer.browse("/w/alpha/src/app".into());
    crate::tests::polled(&mut rt);
    crate::tests::polled(&mut rt);
    assert_eq!(written(&rt.state), ["/w/alpha/src/app"]);
    rt.state.close(ui::explorer::FILES);
    rt.state.open_files();
    assert_eq!(shown(&rt.state).as_deref(), Some("/w/alpha/src/app"));
    assert_eq!(folder_calls(&rt.state, StoreRead).len(), 1, "read once");

    for outside in ["/w/beta", "/w/alphabet", "/w/alpha/../beta"] {
        let (mut rt, call) = files_opened();
        answer_folder(&mut rt.state, call, outside);
        assert_eq!(shown(&rt.state).as_deref(), Some("/w/alpha"), "{outside}");
    }
}

/// The answer can come after the sheet closed, and a call can fail or be lost with its link.
#[test]
fn a_late_answer_or_a_lost_call_does_not_lose_the_files_folder() {
    let (mut rt, call) = files_opened();
    rt.state.close(ui::explorer::FILES);
    crate::tests::polled(&mut rt);
    answer_folder(&mut rt.state, call, "/w/alpha/src");
    crate::tests::polled(&mut rt);
    rt.state.open_files();
    crate::tests::polled(&mut rt);
    assert_eq!(rt.state.session.explorer.phone_folder().as_deref(), Some("/w/alpha/src"));
    assert!(written(&rt.state).is_empty(), "the project's folder isn't written over it");

    let (mut rt, call) = files_opened();
    refuse_call(&mut rt.state, call);
    rt.state.session.explorer.browse("/w/alpha/docs".into());
    crate::tests::polled(&mut rt);
    assert!(written(&rt.state).is_empty(), "nothing is written over what could not be read");
    rt.state.open_files();
    let reads = folder_calls(&rt.state, StoreRead);
    assert_eq!(reads.len(), 2, "it is asked for again");
    answer_folder(&mut rt.state, reads[1].0, "/w/alpha/src");
    assert_eq!(rt.state.session.explorer.phone_folder().as_deref(), Some("/w/alpha/docs"), "where the user went stays");
    crate::tests::polled(&mut rt);
    assert_eq!(written(&rt.state), ["/w/alpha/docs"]);
    let write = folder_calls(&rt.state, StoreWrite)[0].0;
    refuse_call(&mut rt.state, write);
    crate::tests::polled(&mut rt);
    assert_eq!(written(&rt.state).len(), 1, "not at once again");
    rt.state.now += 31.0;
    crate::tests::polled(&mut rt);
    assert_eq!(written(&rt.state), ["/w/alpha/docs", "/w/alpha/docs"]);
}

#[test]
fn a_project_at_the_root_of_the_disk_can_be_browsed() {
    for (root, inside) in [("/", "/tmp"), ("C:\\", "C:\\work"), ("/w/alpha", "/w/alpha/src")] {
        let mut x = ui::explorer::Explorer::default();
        x.step(model::explorer::Event::Root(Some(root.into())));
        x.browse(inside.into());
        assert_eq!(x.phone_folder().as_deref(), Some(inside));
    }
}

#[test]
fn a_toast_on_the_phone_leaves_the_composer_free() {
    let mut s = crate::tests::showing_alpha();
    for call in [8, 9] {
        s.apply(client::ws::Output::Reply { call, result: Ok(None) });
    }
    s.install_new_chat("chat-1", "agent-1");
    s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-1".into(), None));
    let mut rt = rune::Runtime::new(s, crate::view, (390.0, 844.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update_if(|s, _| {
        s.toasts.push(s.now, ui::overlay::ToastKind::Error, "Could not save", None);
        true
    });
    let card = format!("toast{}", rt.state.toasts.visible()[0].id);
    for n in 0..20 {
        rt.frame(0.1 + f64::from(n) * 0.05);
    }
    let found = rt.elements();
    let tray = found.iter().find(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.ends_with("-tray"))).expect("the composer").rect;
    let toast = found.iter().find(|e| !e.exiting && e.key.as_deref() == Some(&card)).expect("the toast's card").rect;
    assert!(toast[1] + toast[3] <= tray[1], "{toast:?} over {tray:?}");
}

/// The folder couldn't be stored, and the user opened another project's files before the retry.
#[test]
fn a_files_folder_that_was_not_stored_survives_another_project() {
    // The project's own folder is a choice like any other.
    for chosen in ["/w/alpha/docs", "/w/alpha"] {
        unstored_folder(chosen);
    }
}

fn unstored_folder(chosen: &str) {
    let (mut rt, call) = files_opened();
    answer_folder(&mut rt.state, call, "/w/alpha/src");
    rt.state.session.explorer.browse(chosen.into());
    crate::tests::polled(&mut rt);
    let write = folder_calls(&rt.state, StoreWrite)[0].0;
    refuse_call(&mut rt.state, write);
    let to = |s: &mut State, id: &str, root: &str| {
        s.close(ui::explorer::FILES);
        s.select_project(id);
        s.session.explorer.step(model::explorer::Event::Root(Some(root.into())));
        s.open_files();
    };
    to(&mut rt.state, "p-b", "/w/beta");
    assert_eq!(rt.state.session.explorer.phone_folder().as_deref(), Some("/w/beta"));
    to(&mut rt.state, "p-a", "/w/alpha");
    // Away and back before the stored folder was read.
    to(&mut rt.state, "p-b", "/w/beta");
    to(&mut rt.state, "p-a", "/w/alpha");
    let reads = folder_calls(&rt.state, StoreRead);
    // One read each time, and both are answered.
    for read in &reads[reads.len() - 2..] {
        answer_folder(&mut rt.state, read.0, "/w/alpha/src");
    }
    assert_eq!(rt.state.session.explorer.phone_folder().as_deref(), Some(chosen));
    crate::tests::polled(&mut rt);
    assert_eq!(written(&rt.state).last().map(String::as_str), Some(chosen), "and it is stored now");
    assert_eq!(written(&rt.state).len(), 2);
}

/// The project is left and opened again while its folder is being read: the first read fails or
/// says something else, late. Only the newest one's answer counts.
#[test]
fn only_the_newest_read_of_the_files_folder_counts() {
    for (late, old_first) in [(None, true), (Some("/w/alpha/old"), true), (Some("/w/alpha/old"), false)] {
        let (mut rt, old) = files_opened();
        let to = |s: &mut State, id: &str, root: &str| {
            s.close(ui::explorer::FILES);
            s.select_project(id);
            s.session.explorer.step(model::explorer::Event::Root(Some(root.into())));
            s.open_files();
        };
        to(&mut rt.state, "p-b", "/w/beta");
        to(&mut rt.state, "p-a", "/w/alpha");
        let new = folder_calls(&rt.state, StoreRead).last().expect("a second read").0;
        assert_ne!(new, old);
        let answer_old = |s: &mut State| match late {
            Some(folder) => answer_folder(s, old, folder),
            None => refuse_call(s, old),
        };
        if old_first {
            answer_old(&mut rt.state);
        }
        answer_folder(&mut rt.state, new, "/w/alpha/src");
        if !old_first {
            answer_old(&mut rt.state);
        }
        assert_eq!(rt.state.session.explorer.phone_folder().as_deref(), Some("/w/alpha/src"), "{late:?} {old_first}");
        rt.state.session.explorer.browse("/w/alpha/docs".into());
        crate::tests::polled(&mut rt);
        assert_eq!(written(&rt.state), ["/w/alpha/docs"], "a move is stored: {late:?} {old_first}");
    }
}

/// The pixels of the icon at the start of the row that shows `name`.
fn icon_pixels(rt: &Runtime<State>, name: &str) -> Vec<u8> {
    let row = rows(&rt.state).into_iter().find(|r| label(&rt.state, &r.tab) == name).unwrap_or_else(|| panic!("no row {name}"));
    let key = format!("drawer-editor-{}", row.tab.id());
    let [x, y, _, h] = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(&key) && !e.exiting).expect("the row").rect;
    let (w, tall) = (390u32, 844u32);
    let scene = rune::render::cpu_boot::Scene::new(&rt.instances, &rt.text.atlas, &rt.images, (w, tall), rt.clear_color())
        .srgb_blend(true)
        .fade_stops(rt.fade_stops());
    let mut px = vec![0u8; (w * tall * 4) as usize];
    rune::render::cpu_boot::paint(&scene, &mut rune::render::cpu_boot::Target::new(&mut px, w, tall), 1).expect("the CPU canvas draws it");
    // 16 points of padding, then the 16 point icon, in the middle of the row.
    let (left, top) = ((x + 16.0) as u32, (y + h / 2.0 - 8.0) as u32);
    (top..top + 16).flat_map(|row| px[((row * w + left) * 4) as usize..((row * w + left + 16) * 4) as usize].to_vec()).collect()
}

/// In a list of open files the icon tells a script from a style sheet at a glance, as it does in the file tree.
#[test]
fn a_files_row_shows_the_icon_of_its_type() {
    let mut rt = drawer(|s| {
        for path in ["/w/alpha/main.rs", "/w/alpha/src/lib.rs", "/w/alpha/tool.py", "/w/alpha/notes.unknownext"] {
            s.session.workspace.step(Event::AddEditorTab(path.into(), None));
        }
        // The active row has a ground of its own: it is none of the files.
        s.session.workspace.step(Event::AddGitTab("/w/alpha".into(), None));
    });
    for _ in 0..20 {
        rt.frame(0.1);
    }
    let [rust, other_rust, python, plain] = ["main.rs", "lib.rs", "tool.py", "notes.unknownext"].map(|name| icon_pixels(&rt, name));
    assert!(rust == other_rust, "two Rust files share an icon");
    assert!(rust != python, "a Rust and a Python file do not");
    assert!(rust != plain && python != plain, "a known type does not get the plain file icon");
}

/// A long file name must not push the row's Close off the narrow drawer.
#[test]
fn a_long_file_name_is_cut_and_its_close_stays_on_screen() {
    let name = "a-component-with-a-very-long-descriptive-name-that-never-fits-a-phone.stories.tsx";
    let mut rt = drawer(|s| {
        s.session.workspace.step(Event::AddEditorTab(format!("/w/alpha/{name}"), None));
    });
    for _ in 0..10 {
        rt.frame(0.1);
    }
    let id = rows(&rt.state).remove(0).tab.id().to_owned();
    let elements = rt.elements();
    let find = |key: String| elements.iter().find(|e| e.key.as_deref() == Some(&key) && !e.exiting).unwrap_or_else(|| panic!("no {key}"));
    let row = find(format!("drawer-editor-{id}"));
    let words = elements.iter().find(|e| e.text.as_deref() == Some(name) && e.path.starts_with(&row.path)).expect("the name");
    let close = find(format!("drawer-editor-close-{id}")).rect;
    let drawer = find(crate::DRAWER.to_owned()).rect;
    assert!(words.text_cut, "the name is cut");
    assert!(words.rect[0] + words.rect[2] <= close[0], "before Close: {:?} {close:?}", words.rect);
    assert!(close[2] >= 44.0 && close[0] + close[2] <= drawer[0] + drawer[2], "Close is whole, in the drawer: {close:?} {drawer:?}");
}
