use client::ws::{Command, Output};
use model::editor::{Event, Read};
use model::explorer::{Entry, Event as Tree, Listing};
use model::projects::Project;
use rune::{Key, KeyEvent, Mods};
use serde_json::json;
use troupe_protocol::ws::{WsError, WsWatchName};

use crate::State;

fn project(id: &str, path: &str) -> Project {
    serde_json::from_value(json!({ "id": id, "name": id, "color": "blue", "path": path })).unwrap()
}

fn activate(s: &mut State, id: &str, path: &str) {
    s.session.projects.store.projects.retain(|p| p.id != id);
    s.session.projects.store.projects.push(project(id, path));
    s.session.projects.store.active_project_id = id.into();
}

fn file(path: &str, dir: bool) -> Entry {
    Entry {
        name: path.rsplit('/').next().unwrap().into(),
        path: path.into(),
        dir,
        ignored: false,
    }
}

/// Root `/w/alpha` with `src/` open.
fn tree(s: &mut State) {
    s.session.explorer.step(Tree::Root(Some("/w/alpha".into())));
    s.session.explorer.step(Tree::Listed {
        dir: "/w/alpha".into(),
        result: Ok(vec![
            file("/w/alpha/src", true),
            file("/w/alpha/a.rs", false),
        ]),
    });
    s.session.explorer.step(Tree::Press("/w/alpha/src".into()));
    s.session.explorer.step(Tree::Listed {
        dir: "/w/alpha/src".into(),
        result: Ok(vec![file("/w/alpha/src/b.rs", false)]),
    });
    s.session.explorer.effects.clear();
}

fn open_clean(s: &mut State, path: &str, text: &str, modified_at: f64) {
    s.session.editors.open(path, None);
    s.session.editors.step(Event::Loaded {
        path: path.into(),
        result: Ok(Read {
            content: text.into(),
            modified_at,
            content_hash: None,
        }),
    });
    s.session.editors.effects.clear();
}

fn delta(paths: &[&str]) -> Output {
    Output::WatchDelta {
        watch: WsWatchName::Fs,
        scope: "p-a".into(),
        delta: json!({ "root": "/w/alpha", "paths": paths }),
    }
}

fn watches(s: &State) -> Vec<(&WsWatchName, &str)> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Watch { watch, scope } | Command::Unwatch { watch, scope } => {
                Some((watch, scope.as_str()))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn the_active_project_is_watched_and_a_switch_moves_the_watch() {
    let mut s = State::default();
    s.sync_fs_watch();
    assert!(watches(&s).is_empty(), "no project, no watch");
    activate(&mut s, "p-a", "/w/alpha");
    s.sync_fs_watch();
    assert_eq!(watches(&s), [(&WsWatchName::Fs, "p-a")]);
    s.sync_fs_watch();
    assert_eq!(
        watches(&s).len(),
        1,
        "the same project is not watched twice"
    );
    activate(&mut s, "p-b", "/w/beta");
    s.sync_fs_watch();
    assert!(watches(&s).contains(&(&WsWatchName::Fs, "p-a")));
    assert!(s.session.sync.sent.iter().any(
        |c| matches!(c, Command::Unwatch { watch: WsWatchName::Fs, scope } if scope == "p-a")
    ));
    assert_eq!(watches(&s).last().copied(), Some((&WsWatchName::Fs, "p-b")));
    s.session.projects.store.active_project_id.clear();
    s.sync_fs_watch();
    assert!(s.session.sync.sent.iter().any(
        |c| matches!(c, Command::Unwatch { watch: WsWatchName::Fs, scope } if scope == "p-b")
    ));
}

#[test]
fn a_change_in_an_open_folder_relists_that_folder_after_300ms_and_git_after_1s() {
    let mut s = State::default();
    activate(&mut s, "p-a", "/w/alpha");
    s.sync_fs_watch();
    tree(&mut s);
    s.now = 10.0;
    s.apply(delta(&["/w/alpha/src/b.rs", "/tmp/other.txt"]));
    assert!(matches!(
        s.session.explorer.tree.listings.get("/w/alpha/src"),
        Some(Listing::Ready(_))
    ));
    assert_eq!(s.sync_fs_watch(), Some(10.3));
    assert!(s.session.git.unsent.is_empty(), "git waits out its own debounce");
    s.now = 10.3;
    s.sync_fs_watch();
    assert!(
        matches!(
            s.session.explorer.tree.listings.get("/w/alpha/src"),
            Some(Listing::Ready(entries)) if entries.len() == 1
        ),
        "the open folder re-lists; the read fails and keeps the entries it had"
    );
    assert!(
        matches!(
            s.session.explorer.tree.listings.get("/w/alpha"),
            Some(Listing::Ready(_))
        ),
        "the root was not the changed folder"
    );
    assert!(s.session.git.unsent.is_empty());
    s.now = 11.0;
    s.sync_fs_watch();
    let paths: Vec<&str> = s
        .session.git
        .unsent
        .iter()
        .map(|(_, req)| req.path.as_str())
        .collect();
    assert_eq!(paths, vec!["/git/status"], "{paths:?}");
}

#[test]
fn a_collapsed_folder_is_not_relisted() {
    let mut s = State::default();
    activate(&mut s, "p-a", "/w/alpha");
    s.sync_fs_watch();
    s.session.explorer.step(Tree::Root(Some("/w/alpha".into())));
    s.session.explorer.step(Tree::Listed {
        dir: "/w/alpha".into(),
        result: Ok(vec![file("/w/alpha/src", true)]),
    });
    s.session.explorer.effects.clear();
    s.now = 10.0;
    s.apply(delta(&["/w/alpha/src/b.rs"]));
    s.now = 11.0;
    s.sync_fs_watch();
    assert!(matches!(
        s.session.explorer.tree.listings.get("/w/alpha"),
        Some(Listing::Ready(_))
    ));
    assert!(s.session.explorer.tree.listings.get("/w/alpha/src").is_none());
}

#[test]
fn a_clean_editor_reloads_and_a_dirty_one_toasts_reload() {
    let mut s = State::default();
    activate(&mut s, "p-a", "/w/alpha");
    s.sync_fs_watch();
    tree(&mut s);
    open_clean(&mut s, "/w/alpha/a.rs", "disk", 1.0);
    open_clean(&mut s, "/w/alpha/src/b.rs", "disk", 1.0);
    s.session.editors.key(
        "/w/alpha/src/b.rs",
        &KeyEvent {
            key: Key::Text("x".into()),
            mods: Mods::default(),
        },
    );
    s.now = 20.0;
    s.apply(delta(&["/w/alpha/a.rs", "/w/alpha/src/b.rs"]));
    assert_eq!(s.session.fs_watch.reads, ["/w/alpha/a.rs".to_owned()]);
    assert_eq!(s.session.editors.docs.docs["/w/alpha/a.rs"].editor.text(), "disk");
    assert!(matches!(
        s.session.editors.docs.docs["/w/alpha/a.rs"].load,
        model::editor::Load::Ready
    ));
    let toast = s
        .toasts
        .visible()
        .iter()
        .find(|t| t.title == "File changed externally")
        .expect("a toast");
    assert_eq!(
        (toast.description.as_deref(), toast.action.as_deref()),
        (Some("b.rs"), Some("Reload"))
    );
    let id = toast.id;
    assert_eq!(
        s.session.editors.docs.docs["/w/alpha/src/b.rs"].editor.text(),
        "xdisk"
    );
    s.fs_watch_action(id);
    assert!(s.toasts.visible().iter().all(|t| t.id != id));
    // There is no host here to read it from: the edits stay, and the user hears of it.
    let doc = &s.session.editors.docs.docs["/w/alpha/src/b.rs"];
    assert_eq!((doc.editor.text().as_str(), doc.is_dirty()), ("xdisk", true));
    assert!(s.toasts.visible().iter().any(|t| t.title == "Could not reload b.rs"));
}

#[test]
fn a_closed_reload_toast_does_not_block_the_next_change() {
    let mut s = State::default();
    activate(&mut s, "p-a", "/w/alpha");
    s.sync_fs_watch();
    open_clean(&mut s, "/w/alpha/a.rs", "disk", 1.0);
    s.session.editors.key(
        "/w/alpha/a.rs",
        &KeyEvent {
            key: Key::Text("x".into()),
            mods: Mods::default(),
        },
    );
    s.now = 20.0;
    s.apply(delta(&["/w/alpha/a.rs"]));
    let id = s.toasts.visible().iter().find(|t| t.title == "File changed externally").expect("toast").id;
    s.toasts.dismiss(id);
    s.sweep_fs_reloads();
    s.now = 30.0;
    s.apply(delta(&["/w/alpha/a.rs"]));
    assert!(s.toasts.visible().iter().any(|t| t.title == "File changed externally"), "a later change toasts again");
}

#[test]
fn our_own_save_and_a_just_written_text_file_do_not_reload() {
    let mut s = State::default();
    activate(&mut s, "p-a", "/w/alpha");
    s.sync_fs_watch();
    open_clean(&mut s, "/w/alpha/a.rs", "disk", 1.0);
    s.now = 5.0;
    s.note_self_save("/w/alpha/a.rs");
    s.apply(delta(&["/w/alpha/a.rs"]));
    assert!(s.session.fs_watch.reads.is_empty());
    assert!(s.toasts.visible().is_empty());

    let mut s = State::default();
    activate(&mut s, "p-a", "/w/alpha");
    s.sync_fs_watch();
    open_clean(
        &mut s,
        "/w/alpha/a.rs",
        "disk",
        crate::editor_host::epoch_ms(),
    );
    s.now = 5.0;
    s.apply(delta(&["/w/alpha/a.rs"]));
    assert!(
        s.session.fs_watch.reads.is_empty(),
        "a text file modified in the last 2s stays"
    );
}

#[test]
fn a_later_state_lists_the_open_folders_again_without_closing_them() {
    let mut s = State::default();
    activate(&mut s, "p-a", "/w/alpha");
    s.sync_fs_watch();
    tree(&mut s);
    let state = || Output::WatchState {
        watch: WsWatchName::Fs,
        scope: "p-a".into(),
        state: json!({ "root": "/w/alpha" }),
    };
    s.now = 1.0;
    s.apply(state());
    s.now = 5.0;
    s.sync_fs_watch();
    assert!(matches!(
        s.session.explorer.tree.listings.get("/w/alpha"),
        Some(Listing::Ready(_))
    ));
    s.apply(state());
    s.now = 5.3;
    s.sync_fs_watch();
    // The re-list's read fails (no host answers), and a refresh that fails keeps the folder
    // open on the entries it had, as React's `refreshDirectory` does.
    assert!(matches!(
        s.session.explorer.tree.listings.get("/w/alpha"),
        Some(Listing::Ready(entries)) if entries.len() == 2
    ));
    assert!(matches!(
        s.session.explorer.tree.listings.get("/w/alpha/src"),
        Some(Listing::Ready(entries)) if entries.len() == 1
    ));
    assert!(s.session.explorer.tree.open.contains("/w/alpha/src"), "the folder stays open");
}

#[test]
fn an_ended_watch_rearms_and_a_refusal_does_too() {
    let mut s = State::default();
    activate(&mut s, "p-a", "/w/alpha");
    s.now = 1.0;
    s.sync_fs_watch();
    s.apply(Output::WatchDelta {
        watch: WsWatchName::Fs,
        scope: "p-a".into(),
        delta: json!({ "ended": true, "reason": "gone" }),
    });
    assert!(s.session.sync.sent.iter().any(
        |c| matches!(c, Command::Unwatch { watch: WsWatchName::Fs, scope } if scope == "p-a")
    ));
    assert_eq!(s.sync_fs_watch(), Some(3.0));
    s.now = 3.0;
    s.sync_fs_watch();
    let armed = s
        .session.sync
        .sent
        .iter()
        .filter(|c| matches!(c, Command::Watch { watch: WsWatchName::Fs, scope } if scope == "p-a"))
        .count();
    assert_eq!(armed, 2, "the watch is asked again after the delay");

    s.apply(Output::WatchRefused {
        watch: WsWatchName::Fs,
        scope: "p-a".into(),
        error: WsError {
            code: "not_found".into(),
            message: "missing".into(),
            details: None,
        },
    });
    assert!(
        s.session.sync
            .sent
            .iter()
            .filter(|c| matches!(
                c,
                Command::Unwatch {
                    watch: WsWatchName::Fs,
                    ..
                }
            ))
            .count()
            >= 2
    );
}

#[test]
fn a_watch_that_keeps_ending_stops_after_three_rearms() {
    let mut s = State::default();
    activate(&mut s, "p-a", "/w/alpha");
    s.now = 0.0;
    s.sync_fs_watch();
    let ended = || Output::WatchDelta {
        watch: WsWatchName::Fs,
        scope: "p-a".into(),
        delta: json!({ "ended": true, "reason": "gone" }),
    };
    for _ in 0..3 {
        s.apply(ended());
        let at = s.sync_fs_watch().expect("a re-arm time");
        s.now = at;
        s.sync_fs_watch();
    }
    s.apply(ended());
    let count = |s: &State| {
        s.session.sync.sent.iter().filter(|c| matches!(c, Command::Watch { watch: WsWatchName::Fs, scope } if scope == "p-a")).count()
    };
    let stopped = count(&s);
    assert_eq!(stopped, 4, "the first watch plus three re-arms");
    s.now += 120.0;
    s.sync_fs_watch();
    s.sync_fs_watch();
    assert_eq!(count(&s), stopped, "giving up stays given up");
    activate(&mut s, "p-b", "/w/beta");
    s.sync_fs_watch();
    assert!(s.session.sync.sent.iter().any(|c| matches!(c, Command::Watch { watch: WsWatchName::Fs, scope } if scope == "p-b")));
}

#[test]
fn a_backslash_path_matches_the_open_folder_and_the_editor() {
    let mut s = State::default();
    activate(&mut s, "p-a", "/w/alpha");
    s.sync_fs_watch();
    tree(&mut s);
    open_clean(&mut s, "/w/alpha/a.rs", "disk", 1.0);
    s.now = 8.0;
    s.apply(Output::WatchDelta {
        watch: WsWatchName::Fs,
        scope: "p-a".into(),
        delta: json!({ "root": "\\w\\alpha", "paths": ["\\w\\alpha\\src\\b.rs", "\\w\\alpha\\a.rs"] }),
    });
    assert_eq!(s.session.fs_watch.reads, vec!["/w/alpha/a.rs".to_owned()]);
    s.now = 8.3;
    s.sync_fs_watch();
    assert!(matches!(
        s.session.explorer.tree.listings.get("/w/alpha/src"),
        Some(Listing::Ready(entries)) if entries.len() == 1
    ));
    assert!(
        matches!(s.session.explorer.tree.listings.get("/w/alpha"), Some(Listing::Ready(entries)) if entries.len() == 2),
        "a.rs sits in the root: both re-list, and a failed read keeps what they had"
    );
}

#[test]
fn a_delta_for_another_project_is_ignored() {
    let mut s = State::default();
    activate(&mut s, "p-a", "/w/alpha");
    s.sync_fs_watch();
    tree(&mut s);
    open_clean(&mut s, "/w/alpha/a.rs", "disk", 1.0);
    s.now = 4.0;
    s.apply(Output::WatchDelta {
        watch: WsWatchName::Fs,
        scope: "p-other".into(),
        delta: json!({ "root": "/w/alpha", "paths": ["/w/alpha/a.rs"] }),
    });
    s.now = 20.0;
    s.sync_fs_watch();
    assert!(s.session.fs_watch.reads.is_empty());
    assert!(matches!(
        s.session.explorer.tree.listings.get("/w/alpha"),
        Some(Listing::Ready(_))
    ));
    assert!(s.session.git.unsent.is_empty());
}

#[test]
fn a_refused_save_replaces_the_reload_toast_with_one_offering_overwrite_and_reload() {
    let mut s = State::default();
    activate(&mut s, "p-a", "/w/alpha");
    s.sync_fs_watch();
    open_clean(&mut s, "/w/alpha/a.rs", "disk", 1.0);
    s.session.editors.key(
        "/w/alpha/a.rs",
        &KeyEvent {
            key: Key::Text("x".into()),
            mods: Mods::default(),
        },
    );
    s.now = 20.0;
    s.apply(delta(&["/w/alpha/a.rs"]));
    read_at_its_hash(&mut s, "/w/alpha/a.rs");
    s.session.editors.save("/w/alpha/a.rs");
    s.run_editor_effects();
    s.editor_fetched(
        crate::host::Fetch::FileWrite { path: "/w/alpha/a.rs".into(), content: "xdisk".into() },
        Err(client::http::HttpError::Refused {
            status: 409,
            code: "PRECONDITION_FAILED".into(),
            message: "the file changed since it was read; nothing was written".into(),
        }),
    );
    let notices: Vec<_> = s.toasts.visible().iter().filter(|t| t.title == "File changed externally").collect();
    assert_eq!(notices.len(), 1, "one notice, not the watcher's and the save's stacked");
    assert_eq!(
        (notices[0].description.as_deref(), notices[0].action.as_deref(), notices[0].cancel.as_deref()),
        (Some("a.rs"), Some("Reload"), Some("Overwrite"))
    );
    assert!(s.toasts.visible().iter().any(|t| t.title == "Failed to save a.rs"));
    let id = notices[0].id;

    // Overwrite writes the buffer with no precondition.
    s.fs_watch_cancel(id);
    assert!(s.toasts.visible().iter().all(|t| t.id != id));
    let doc = &s.session.editors.docs.docs["/w/alpha/a.rs"];
    assert_eq!((doc.saving.as_deref(), doc.external_conflict), (Some("xdisk"), false));
    assert_eq!(
        s.session.editor_host.writes.iter().map(|(_, content, expected)| (content.as_str(), expected.is_some())).collect::<Vec<_>>(),
        [("xdisk", true), ("xdisk", false)],
        "the save carried the hash it was read at; Overwrite carries none"
    );
    s.editor_fetched(crate::host::Fetch::FileWrite { path: "/w/alpha/a.rs".into(), content: "xdisk".into() }, Ok(serde_json::Value::Null));
    assert!(!s.session.editors.docs.docs["/w/alpha/a.rs"].is_dirty());
    assert!(!s.toasts.visible().iter().any(|t| t.title == "a.rs saved"), "React's Overwrite toasts nothing");
}

#[test]
fn reload_on_a_refused_saves_notice_reads_the_disk_version() {
    let mut s = State::default();
    open_clean(&mut s, "/w/alpha/a.rs", "disk", 1.0);
    s.session.editors.key(
        "/w/alpha/a.rs",
        &KeyEvent {
            key: Key::Text("x".into()),
            mods: Mods::default(),
        },
    );
    s.session.editors.save("/w/alpha/a.rs");
    s.run_editor_effects();
    s.editor_fetched(
        crate::host::Fetch::FileWrite { path: "/w/alpha/a.rs".into(), content: "xdisk".into() },
        Err(client::http::HttpError::Refused { status: 409, code: "PRECONDITION_FAILED".into(), message: String::new() }),
    );
    let id = s.toasts.visible().iter().find(|t| t.title == "File changed externally").expect("notice").id;
    s.session.host = Some(crate::host::Host::quiet());
    s.fs_watch_action(id);
    let path = "/w/alpha/a.rs";
    assert_eq!(s.session.editors.docs.docs[path].load, model::editor::Load::Loading, "the disk version is read again");
    s.editor_fetched(crate::host::Fetch::FileRead(path.into()), Ok(json!({ "content": "theirs", "modifiedAt": 2.0 })));
    let doc = &s.session.editors.docs.docs[path];
    assert_eq!((doc.editor.text().as_str(), doc.external_conflict), ("theirs", false));
}

#[test]
fn a_change_during_a_git_write_refreshes_git_once_the_write_settles() {
    let mut s = State::default();
    activate(&mut s, "p-a", "/w/alpha");
    s.sync_fs_watch();
    tree(&mut s);
    s.now = 10.0;
    s.session.git.mutating = true;
    s.apply(delta(&["/w/alpha/src/b.rs"]));
    s.now = 11.0;
    s.sync_fs_watch();
    assert!(s.session.git.unsent.is_empty(), "no read races the write for the index lock");
    s.session.git.mutating = false;
    s.sync_fs_watch();
    let paths: Vec<&str> = s.session.git.unsent.iter().map(|(_, req)| req.path.as_str()).collect();
    assert_eq!(paths, vec!["/git/status"], "{paths:?}");
}

/// `path` as read with the host's hash of "disk", so a save carries it as its precondition.
fn read_at_its_hash(s: &mut State, path: &str) {
    s.session.editors.docs.docs.get_mut(path).expect("open").hash = Some(model::editor::sha256_hex("disk"));
}

#[test]
fn the_overwrite_button_on_the_refused_saves_toast_overwrites() {
    let mut s = crate::tests::loaded();
    open_clean(&mut s, "/w/alpha/a.rs", "disk", 1.0);
    s.session.editors.key("/w/alpha/a.rs", &KeyEvent { key: Key::Text("x".into()), mods: Mods::default() });
    read_at_its_hash(&mut s, "/w/alpha/a.rs");
    s.session.editors.save("/w/alpha/a.rs");
    s.run_editor_effects();
    s.editor_fetched(
        crate::host::Fetch::FileWrite { path: "/w/alpha/a.rs".into(), content: "xdisk".into() },
        Err(client::http::HttpError::Refused { status: 409, code: "PRECONDITION_FAILED".into(), message: String::new() }),
    );
    let mut rt = crate::tests::runtime_with(s, (1280.0, 800.0));
    let button = |rt: &rune::Runtime<State>| {
        rt.elements().iter().find(|e| e.key.as_deref() == Some("cancel") && e.label.as_deref() == Some("Overwrite") && !e.exiting).map(|e| e.rect)
    };
    let [x, y, w, h] = button(&rt).expect("the notice draws its Overwrite button");
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    rt.frame(0.05);
    rt.frame(0.1);
    assert_eq!(rt.state.session.editor_host.writes.last().map(|(_, c, e)| (c.as_str(), e.clone())), Some(("xdisk", None)));
    assert!(!rt.state.toasts.visible().iter().any(|t| t.title == "File changed externally"), "the notice closes");
}

#[test]
fn overwrite_on_a_clean_buffer_sends_nothing_so_a_change_right_after_reloads() {
    let mut s = State::default();
    activate(&mut s, "p-a", "/w/alpha");
    s.sync_fs_watch();
    open_clean(&mut s, "/w/alpha/a.rs", "disk", 1.0);
    read_at_its_hash(&mut s, "/w/alpha/a.rs");
    s.now = 20.0;
    s.toast_save_conflict("/w/alpha/a.rs");
    let id = s.toasts.visible().iter().find(|t| t.title == "File changed externally").expect("notice").id;
    s.fs_watch_cancel(id);
    assert!(s.session.editor_host.writes.is_empty(), "a clean buffer has nothing to write");

    s.now = 21.0;
    s.apply(delta(&["/w/alpha/a.rs"]));
    assert_eq!(s.session.fs_watch.reads, ["/w/alpha/a.rs".to_owned()], "no write was sent, so this change is not ours");
    s.editor_fetched(
        crate::host::Fetch::FileRefresh("/w/alpha/a.rs".into()),
        Ok(json!({ "content": "external", "contentHash": model::editor::sha256_hex("external") })),
    );
    assert_eq!(s.session.editors.docs.docs["/w/alpha/a.rs"].editor.text(), "external");

    s.session.editors.key("/w/alpha/a.rs", &KeyEvent { key: Key::Text("x".into()), mods: Mods::default() });
    s.session.editors.save("/w/alpha/a.rs");
    s.run_editor_effects();
    assert_eq!(
        s.session.editor_host.writes,
        [("/w/alpha/a.rs".to_owned(), "xexternal".to_owned(), Some(model::editor::sha256_hex("external")))],
        "the next save keeps the external text and is checked against it"
    );
}

const CANVAS_DOC: &str = "/w/alpha/design.figcraft";

/// Alpha's canvas mounted on `CANVAS_DOC` (mount 1), ready, holding an unsaved edit.
fn ready_canvas(s: &mut State) {
    let c = &mut s.session.canvases;
    c.facts.in_process = true;
    c.open("p-a", CANVAS_DOC, false, 0.0);
    let _ = c.take_effects();
    c.replied(
        "p-a",
        ui::canvas::Then::Open { generation: 1 },
        Ok(json!({
            "canvasId": "cv1", "baseUrl": "", "canvasToken": "t", "pinTag": "termul-v0.6.0",
            "docKey": CANVAS_DOC, "mountSeq": 1, "evicted": [], "fallbackFonts": []
        })),
        1.0,
    );
    let _ = c.take_effects();
    c.editor_messages("p-a", &[json!({"method": "event.ready", "params": "{}", "mountSeq": 1})], 2.0);
    let _ = c.take_effects();
    c.editor_messages("p-a", &[json!({"id": 1, "ok": true, "result": r#"{"tag":"termul-v0.6.0"}"#, "mountSeq": 1})], 3.0);
    let _ = c.take_effects();
    c.replied("p-a", ui::canvas::Then::ReadDocument { mount_seq: 1 }, Ok(json!({"bytes": null})), 4.0);
    let _ = c.take_effects();
    c.replied(
        "p-a",
        ui::canvas::Then::DocumentLoaded { mount_seq: 1 },
        Ok(json!({"dirty": true, "contentVersion": "2", "savedVersion": "1", "saveError": null, "conflict": null})),
        5.0,
    );
    let _ = c.take_effects();
    assert!(matches!(c.session("p-a").unwrap().phase, ui::canvas::Phase::Ready { .. }));
    s.session.canvas_host.posts.clear();
}

fn disk_checks(s: &State) -> Vec<serde_json::Value> {
    s.session.canvas_host
        .posts
        .iter()
        .filter(|(route, _)| *route == "/canvas/disk-changed")
        .map(|(_, body)| body.clone())
        .collect()
}

/// #2696: React's `canvas-disk-watch.ts` asks the host what changed 250 ms after the last
/// watch event for a mounted canvas's document.
#[test]
fn a_change_to_the_canvas_document_asks_the_host_once_after_250ms() {
    let mut s = State::default();
    activate(&mut s, "p-a", "/w/alpha");
    s.sync_fs_watch();
    ready_canvas(&mut s);
    s.now = 10.0;
    s.apply(delta(&[CANVAS_DOC]));
    s.now = 10.5;
    s.apply(delta(&[CANVAS_DOC]));
    assert_eq!(s.sync_fs_watch(), Some(10.75), "the second event moves the check");
    assert_eq!(disk_checks(&s), Vec::<serde_json::Value>::new());
    s.now = 10.75;
    s.sync_fs_watch();
    assert_eq!(disk_checks(&s), [json!({ "projectId": "p-a", "mountSeq": 1 })]);
    s.now = 12.0;
    s.sync_fs_watch();
    assert_eq!(disk_checks(&s).len(), 1, "two events, one check");
}

#[test]
fn a_change_to_another_file_leaves_the_canvas_alone() {
    let mut s = State::default();
    activate(&mut s, "p-a", "/w/alpha");
    s.sync_fs_watch();
    ready_canvas(&mut s);
    s.now = 10.0;
    s.apply(delta(&["/w/alpha/other.figcraft", "/w/alpha/a.rs"]));
    s.now = 12.0;
    s.sync_fs_watch();
    assert_eq!(disk_checks(&s), Vec::<serde_json::Value>::new());
}

/// The canvas holds an unsaved edit: the host's answer is a conflict the user chooses on, and
/// a reload the host judged against an older version is refused, never replacing the edit.
#[test]
fn a_changed_canvas_with_unsaved_edits_keeps_them_and_asks() {
    use crate::canvas_host::CanvasFetch;
    let mut s = State::default();
    activate(&mut s, "p-a", "/w/alpha");
    s.sync_fs_watch();
    ready_canvas(&mut s);
    s.now = 10.0;
    s.apply(delta(&[CANVAS_DOC]));
    s.now = 11.0;
    s.sync_fs_watch();
    assert_eq!(disk_checks(&s).len(), 1);
    let disk = || CanvasFetch::Post { project_id: "p-a".into(), then: ui::canvas::Then::Disk { mount_seq: 1 } };
    s.canvas_fetched(
        disk(),
        Ok(json!({ "kind": "reload", "bytes": "AAAA", "view": { "dirty": false, "contentVersion": "1", "savedVersion": "1", "saveError": null, "conflict": null } })),
    );
    assert_eq!(
        disk_checks(&s)[1],
        json!({ "projectId": "p-a", "mountSeq": 1, "reloadFailed": true }),
        "the edited canvas is not replaced"
    );
    s.canvas_fetched(
        disk(),
        Ok(json!({ "kind": "conflict", "view": { "dirty": true, "contentVersion": "2", "savedVersion": "1", "saveError": null, "conflict": { "diskHash": "h", "version": "2" } } })),
    );
    assert!(s.session.canvases.session("p-a").unwrap().conflict.is_some(), "the conflict bar shows");
    let titles: Vec<String> = s.toasts.visible().iter().map(|t| t.title.clone()).collect();
    assert_eq!(titles, ["design.figcraft changed on disk"]);
}

#[test]
fn a_watcher_event_that_arrives_before_the_saves_reply_does_not_mark_it_ours_again() {
    let mut s = State::default();
    activate(&mut s, "p-a", "/w/alpha");
    s.sync_fs_watch();
    open_clean(&mut s, "/w/alpha/a.rs", "disk", 1.0);
    s.now = 10.0;
    s.session.editors.key("/w/alpha/a.rs", &KeyEvent { key: Key::Text("x".into()), mods: Mods::default() });
    s.session.editors.save("/w/alpha/a.rs");
    s.run_editor_effects();

    s.now = 10.5;
    s.apply(delta(&["/w/alpha/a.rs"]));
    s.editor_fetched(
        crate::host::Fetch::FileWrite { path: "/w/alpha/a.rs".into(), content: "xdisk".into() },
        Ok(serde_json::Value::Null),
    );

    s.now = 11.0;
    s.apply(delta(&["/w/alpha/a.rs"]));
    assert_eq!(s.session.fs_watch.reads, ["/w/alpha/a.rs"], "a real change after the reply is not swallowed");
}

/// The panel shows a worktree, which lies inside the project's folder.
#[test]
fn a_change_in_the_worktree_on_screen_refreshes_that_worktree() {
    let mut s = State::default();
    activate(&mut s, "p-a", "/w/alpha");
    let x = "/w/alpha/.termul/worktrees/x";
    let worktree = serde_json::from_value(serde_json::json!({ "id": "x", "name": "x", "branch": "x", "createdAt": "2026-01-01T00:00:00Z", "path": x })).expect("a worktree");
    s.session.projects.store.projects[0].client.worktrees = Some(vec![worktree]);
    s.layout.record.worktree_pick_by_project.insert("p-a".into(), model::workspace::normalize_path(x));
    assert_eq!(s.git_cwd().as_deref(), Some(x));
    s.sync_fs_watch();
    tree(&mut s);
    let mut refreshed = |s: &mut State, at: f64, paths: &[&str]| -> Vec<String> {
        s.now = at;
        s.session.git.unsent.clear();
        s.apply(delta(paths));
        s.now = at + 1.0;
        s.sync_fs_watch();
        s.session.git.unsent.iter().filter_map(|(_, r)| r.body.as_ref()?["cwd"].as_str().map(str::to_owned)).collect()
    };
    assert_eq!(refreshed(&mut s, 10.0, &[&format!("{x}/a.rs")]), [x]);
    assert_eq!(refreshed(&mut s, 20.0, &["/w/alpha/a.rs"]), ["/w/alpha"]);
    let both = refreshed(&mut s, 30.0, &["/w/alpha/a.rs", &format!("{x}/a.rs")]);
    assert_eq!(both, ["/w/alpha", x]);
}
