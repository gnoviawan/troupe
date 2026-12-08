use client::ws::{Command, Output};
use model::editor::{Event, Read, sha256_hex};
use model::explorer::{Entry, Listing};
use model::persistence::{Cursor, OpenFile, ViewMode};
use rune::{Key, KeyEvent, Mods};
use serde_json::{Value, json};
use troupe_protocol::ws::WsWatchName;

use crate::State;
use crate::fs_watch::WatchFetch;
use crate::tests::showing_alpha;

const ROOT: &str = "/w/alpha";
const SRC: &str = "/w/alpha/src";
const MAIN: &str = "/w/alpha/src/main.rs";

/// Alpha shown, its explorer following its folder, with `src` expanded and listed.
fn watching() -> State {
    let mut s = showing_alpha();
    s.sync_explorer();
    s.explorer.tree.listings.insert(ROOT.into(), Listing::Ready(vec![entry(SRC, true)]));
    s.explorer.tree.listings.insert(SRC.into(), Listing::Ready(vec![entry(MAIN, false)]));
    s.explorer.tree.open.insert(SRC.into());
    s.fs_watch_tick(0.0);
    s.apply(Output::WatchState { watch: WsWatchName::Fs, scope: "p-a".into(), state: json!({ "root": ROOT }) });
    s
}

fn entry(path: &str, dir: bool) -> Entry {
    Entry { name: path.rsplit('/').next().unwrap().into(), path: path.into(), dir, ignored: false }
}

fn fs_watches(s: &State) -> Vec<(bool, String)> {
    s.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Watch { watch: WsWatchName::Fs, scope } => Some((true, scope.clone())),
            Command::Unwatch { watch: WsWatchName::Fs, scope } => Some((false, scope.clone())),
            _ => None,
        })
        .collect()
}

fn changed(s: &mut State, paths: &[&str]) {
    s.apply(Output::WatchDelta { watch: WsWatchName::Fs, scope: "p-a".into(), delta: json!({ "root": ROOT, "paths": paths }) });
}

/// `main.rs` open in an editor tab, read as "a" at `modified_at` (epoch milliseconds).
fn open_main(s: &mut State, modified_at: f64) {
    s.workspace.files.open.push(OpenFile {
        file_path: MAIN.into(),
        cursor_position: Cursor { line: 1, col: 1 },
        scroll_top: 0.0,
        view_mode: ViewMode::Code,
        is_dirty: false,
        draft_content: None,
        last_modified: 0.0,
    });
    s.editors.open(MAIN, None);
    let read = Read { content: "a".into(), modified_at, content_hash: Some(sha256_hex("a")) };
    s.editors.step(Event::Loaded { path: MAIN.into(), result: Ok(read) });
    s.editors.effects.clear();
    s.editors.now = modified_at + 60_000.0;
}

fn disk(content: &str) -> Value {
    json!({ "content": content, "modifiedAt": 99.0, "contentHash": sha256_hex(content) })
}

fn text(s: &State) -> String {
    s.editors.docs.docs[MAIN].editor.text()
}

fn status_reads(s: &State) -> usize {
    s.git.unsent.iter().filter(|(_, r)| r.path == "/git/status").count()
}

#[test]
fn the_active_projects_folder_is_watched_and_the_watch_follows_the_project() {
    let mut s = watching();
    assert_eq!(fs_watches(&s), [(true, "p-a".to_owned())]);
    s.fs_watch_tick(1.0);
    assert_eq!(fs_watches(&s).len(), 1, "one watch per project, not per folder");
    s.select_project("p-b");
    s.sync_explorer();
    s.fs_watch_tick(2.0);
    assert_eq!(fs_watches(&s), [(true, "p-a".to_owned()), (false, "p-a".to_owned()), (true, "p-b".to_owned())]);
}

#[test]
fn a_project_with_no_watched_folder_releases_its_watch() {
    let mut s = watching();
    s.explorer.step(model::explorer::Event::Root(None));
    s.fs_watch_tick(1.0);
    assert_eq!(fs_watches(&s), [(true, "p-a".to_owned()), (false, "p-a".to_owned())]);
}

#[test]
fn a_change_lists_its_expanded_folder_again_after_the_debounce() {
    let mut s = watching();
    changed(&mut s, &["/w/alpha/src/new.rs", "/w/alpha/closed/x.rs", "/elsewhere/y.rs"]);
    s.fs_watch_tick(0.2);
    assert_eq!(s.fs_watch.unsent, [], "inside the 300 ms debounce");
    s.fs_watch_tick(0.31);
    assert_eq!(s.fs_watch.unsent, [WatchFetch::List(SRC.into())], "only expanded folders list again");
    let listing = json!([{ "name": "main.rs", "path": MAIN, "type": "file" }, { "name": "new.rs", "path": "/w/alpha/src/new.rs", "type": "file" }]);
    s.fs_watch_fetched(WatchFetch::List(SRC.into()), Ok(listing));
    assert_eq!(s.explorer.tree.listings[SRC], Listing::Ready(vec![entry(MAIN, false), entry("/w/alpha/src/new.rs", false)]));
}

#[test]
fn a_folder_collapsed_before_the_debounce_ends_is_not_listed_and_a_failed_list_keeps_the_rows() {
    let mut s = watching();
    changed(&mut s, &["/w/alpha/src/new.rs", "/w/alpha/README.md"]);
    s.explorer.tree.open.remove(SRC);
    s.fs_watch_tick(0.31);
    assert_eq!(s.fs_watch.unsent, [WatchFetch::List(ROOT.into())]);
    s.fs_watch_fetched(WatchFetch::List(ROOT.into()), Err(client::http::HttpError::Network("down".into())));
    assert_eq!(s.explorer.tree.listings[ROOT], Listing::Ready(vec![entry(SRC, true)]), "refreshDirectory fails silently");
}

#[test]
fn a_clean_open_buffer_reloads_in_place() {
    let mut s = watching();
    open_main(&mut s, 1_000.0);
    changed(&mut s, &[MAIN]);
    assert_eq!(s.fs_watch.unsent, [WatchFetch::Read(MAIN.into())], "not debounced");
    s.fs_watch_fetched(WatchFetch::Read(MAIN.into()), Ok(disk("from disk")));
    assert_eq!(text(&s), "from disk");
    assert!(!s.editors.docs.docs[MAIN].is_dirty());
}

#[test]
fn a_dirty_buffer_asks_before_reloading() {
    let mut s = watching();
    open_main(&mut s, 1_000.0);
    s.editors.key(MAIN, &KeyEvent { key: Key::Text("x".into()), mods: Mods::default() });
    changed(&mut s, &[MAIN]);
    assert_eq!(s.fs_watch.unsent, [], "the edits are not replaced");
    let toast = s.toasts.visible().last().cloned().expect("a toast");
    assert_eq!(
        (toast.title.as_str(), toast.description.as_deref(), toast.action.as_deref()),
        ("File changed externally", Some("main.rs"), Some("Reload"))
    );
    s.run_fs_watch_reload(toast.id);
    assert!(s.toasts.visible().iter().all(|t| t.id != toast.id), "the action closes the toast");
    assert_eq!(s.fs_watch.unsent, [WatchFetch::Read(MAIN.into())]);
    s.fs_watch_fetched(WatchFetch::Read(MAIN.into()), Ok(disk("from disk")));
    assert_eq!(text(&s), "from disk", "Reload takes the disk version over the edits");
}

#[test]
fn this_clients_own_save_and_a_just_modified_file_do_not_reload() {
    let mut s = watching();
    open_main(&mut s, 1_000.0);
    s.fs_watch_self_saved(MAIN);
    changed(&mut s, &[MAIN]);
    assert_eq!(s.fs_watch.unsent, [], "consumeEditorSelfSave");
    s.editors.now += 4_000.0;
    changed(&mut s, &[MAIN]);
    assert_eq!(s.fs_watch.unsent, [WatchFetch::Read(MAIN.into())], "the self-save mark is one-shot");

    let mut s = watching();
    open_main(&mut s, 1_000.0);
    s.editors.now = 2_500.0;
    changed(&mut s, &[MAIN]);
    assert_eq!(s.fs_watch.unsent, [], "modified less than 2 s ago");
}

#[test]
fn git_status_refreshes_once_the_changes_settle_for_a_second() {
    let mut s = watching();
    let before = status_reads(&s);
    assert!(before > 0, "the explorer read the root's status");
    changed(&mut s, &["/w/alpha/src/a.rs"]);
    s.now = 0.6;
    s.fs_watch_tick(0.6);
    changed(&mut s, &["/w/alpha/src/b.rs"]);
    s.now = 1.2;
    s.fs_watch_tick(1.2);
    assert_eq!(status_reads(&s), before, "the second change restarted the debounce");
    s.fs_watch_tick(1.61);
    assert_eq!(status_reads(&s), before + 1, "one refresh for the batch");
}

#[test]
fn an_ended_watch_is_asked_for_again_with_backoff() {
    let mut s = watching();
    s.apply(Output::WatchDelta { watch: WsWatchName::Fs, scope: "p-a".into(), delta: json!({ "ended": true, "reason": "root_gone" }) });
    assert_eq!(fs_watches(&s), [(true, "p-a".to_owned()), (false, "p-a".to_owned())]);
    s.now = 0.0;
    assert_eq!(s.fs_watch_tick(1.0), Some(2.0));
    assert_eq!(fs_watches(&s).len(), 2);
    s.fs_watch_tick(2.0);
    assert_eq!(fs_watches(&s).last(), Some(&(true, "p-a".to_owned())));
    assert_eq!(s.fs_watch_tick(2.5), None, "no wake while the new watch is asked for");
}

#[test]
fn a_later_state_frame_lists_every_watched_folder_again() {
    let mut s = watching();
    s.apply(Output::WatchState { watch: WsWatchName::Fs, scope: "p-a".into(), state: json!({ "root": ROOT }) });
    s.fs_watch_tick(0.31);
    assert_eq!(s.fs_watch.unsent, [WatchFetch::List(ROOT.into()), WatchFetch::List(SRC.into())]);
}
