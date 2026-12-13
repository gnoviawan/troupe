//! #2696: what a page reload brings back. React keeps image, PDF and video files in the
//! workspace record's `openFiles` and the explorer's open folders in `expandedDirs`.

use client::ws::{Command, Output};
use model::explorer::{Entry, Event as Tree, Listing};
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;

use crate::State;
use crate::tests::{read_reply, showing_alpha};

const MEDIA: [&str; 3] = ["/w/alpha/logo.png", "/w/alpha/spec.pdf", "/w/alpha/demo.mp4"];

/// Alpha shown with no saved record.
fn fresh() -> State {
    let mut s = showing_alpha();
    s.apply(read_reply(8, Value::Null));
    s.apply(read_reply(9, Value::Null));
    s
}

/// Alpha shown again after a reload, from `stored` (the value the last write sent).
fn reloaded(stored: Value) -> State {
    let mut s = showing_alpha();
    s.apply(read_reply(8, stored));
    s.apply(read_reply(9, Value::Null));
    s.sync_editors();
    s
}

/// The value of the last workspace record write for `project`, envelope included.
fn last_write(s: &State, project: &str) -> Value {
    let key = model::persistence::key(project);
    s.session.sync
        .sent
        .iter()
        .rev()
        .find_map(|c| match c {
            Command::Call { kind: WsRequestType::StoreWrite, payload, .. }
                if payload["key"].as_str().is_some_and(|k| k.ends_with(&key)) =>
            {
                Some(payload["value"].clone())
            }
            _ => None,
        })
        .expect("a workspace record was written")
}

fn tab_ids(s: &State) -> Vec<String> {
    model::workspace::leaves(s.session.workspace.root())
        .into_iter()
        .flat_map(|leaf| leaf.tabs.iter().map(|tab| tab.id().to_owned()))
        .collect()
}

fn open_dirs(s: &State) -> Vec<String> {
    s.session.explorer.tree.open.iter().cloned().collect()
}

fn dir(path: &str) -> Entry {
    Entry { name: path.rsplit('/').next().unwrap().into(), path: path.into(), dir: true, ignored: false }
}

/// Alpha with `src/` opened in the explorer and the record written.
fn src_open() -> State {
    let mut s = fresh();
    s.sync_explorer();
    assert_eq!(s.session.explorer.tree.root.as_deref(), Some("/w/alpha"));
    s.session.explorer.step(Tree::Listed { dir: "/w/alpha".into(), result: Ok(vec![dir("/w/alpha/src")]) });
    // These tests have no host to answer a read, so open the folder the way a successful read
    // leaves it.
    s.session.explorer.tree.open.insert("/w/alpha/src".into());
    s.session.explorer.tree.listings.insert("/w/alpha/src".into(), Listing::Ready(vec![]));
    s.sync_explorer();
    s.persist_workspace();
    s
}

#[test]
fn image_pdf_and_video_tabs_come_back_after_a_reload() {
    let mut s = fresh();
    for path in MEDIA {
        s.open_file(path);
    }
    s.persist_workspace();
    let stored = last_write(&s, "p-a");
    let files = &stored["data"]["openFiles"];
    let paths: Vec<&str> = files.as_array().unwrap().iter().map(|f| f["filePath"].as_str().unwrap()).collect();
    assert_eq!(paths, MEDIA);
    assert_eq!(files[0]["viewMode"], json!("code"));
    assert_eq!(files[0]["isDirty"], json!(false));

    let back = reloaded(stored);
    assert_eq!(tab_ids(&back), MEDIA.map(|p| format!("edit-{p}")));
    for path in MEDIA {
        assert!(back.session.viewers.files.contains_key(path), "{path} shows in its viewer");
    }
}

#[test]
fn a_record_written_before_media_tabs_were_kept_still_loads() {
    let old = json!({
        "openFiles": [{ "filePath": "/w/alpha/a.rs", "cursorPosition": { "line": 1, "col": 1 }, "scrollTop": 0,
            "viewMode": "code", "isDirty": false, "lastModified": 0 }],
        "activeFilePath": "/w/alpha/a.rs", "expandedDirs": [], "activeTabId": "edit-/w/alpha/a.rs",
        "paneLayout": { "type": "leaf", "id": "l1", "activeTabId": "edit-/w/alpha/a.rs", "tabs": [
            { "type": "editor", "id": "edit-/w/alpha/a.rs", "filePath": "/w/alpha/a.rs" },
            { "type": "editor", "id": "edit-/w/alpha/logo.png", "filePath": "/w/alpha/logo.png" }
        ] },
        "activePaneId": "l1"
    });
    let back = reloaded(old);
    assert_eq!(tab_ids(&back), ["edit-/w/alpha/a.rs"], "a media tab with no entry is dropped as before");
    assert!(back.session.editors.docs.docs.contains_key("/w/alpha/a.rs"));
}

#[test]
fn open_folders_are_saved_and_open_again_after_a_reload() {
    let s = src_open();
    let mut stored = last_write(&s, "p-a");
    assert_eq!(stored["data"]["expandedDirs"], json!(["/w/alpha/src"]));

    stored["data"]["expandedDirs"] = json!(["/w/alpha", "/w/alpha/src", "/elsewhere"]);
    let mut back = reloaded(stored);
    // Nothing answers a read by itself here, so the saved folder's listing lands by hand.
    back.session.host = Some(crate::host::Host::quiet());
    back.sync_explorer();
    assert_eq!(open_dirs(&back), ["/w/alpha/src"], "the saved folder opens again; the root and the folder outside it do not");
    back.session.explorer.step(Tree::Listed { dir: "/w/alpha/src".into(), result: Ok(vec![dir("/w/alpha/src/a.rs")]) });
    back.run_explorer_effects();
    back.sync_explorer();
    assert_eq!(open_dirs(&back), ["/w/alpha/src"], "a folder whose listing answers Ok stays open");
    assert!(
        matches!(back.session.explorer.tree.listings.get("/w/alpha/src"), Some(Listing::Ready(entries)) if entries.len() == 1),
        "on the listing it asked for"
    );
    assert_eq!(back.session.workspace.files.expanded_dirs, ["/w/alpha/src"], "and the record keeps it");
}

#[test]
fn a_closed_folder_is_saved_closed() {
    let mut s = src_open();
    s.session.explorer.step(Tree::Press("/w/alpha/src".into()));
    s.sync_explorer();
    s.persist_workspace();
    assert_eq!(last_write(&s, "p-a")["data"]["expandedDirs"], json!([]));
}

/// While beta's record is read the tree already shows beta's folder; alpha's saved folders
/// stay, and open again when alpha shows.
#[test]
fn a_project_switch_keeps_the_folders_of_the_project_left() {
    let mut s = src_open();
    s.select_project("p-b");
    s.sync_explorer();
    assert_eq!(s.session.workspace.project(), Some("p-a"), "beta's record is not in yet");
    assert_eq!(s.session.workspace.files.expanded_dirs, ["/w/alpha/src"]);
    let mut answered = Vec::new();
    while s.session.workspace.project() != Some("p-b") || s.session.workspace.record().is_none() {
        let call = s
            .session.sync
            .sent
            .iter()
            .find_map(|c| match c {
                Command::Call { call, payload, .. }
                    if !answered.contains(call) && payload["key"].as_str().is_some_and(|k| k.ends_with("p-b")) =>
                {
                    Some(*call)
                }
                _ => None,
            })
            .expect("beta's reads");
        answered.push(call);
        s.apply(Output::Reply { call, result: Ok(None) });
    }
    s.sync_explorer();
    assert_eq!(s.session.explorer.tree.root.as_deref(), Some("/w/beta"));
    assert_eq!(open_dirs(&s), Vec::<String>::new());
    // Nothing answers a read by itself here, so alpha's restored folder lists by hand.
    s.session.host = Some(crate::host::Host::quiet());
    s.select_project("p-a");
    s.sync_explorer();
    s.sync_explorer();
    assert_eq!(s.session.workspace.project(), Some("p-a"));
    assert!(
        matches!(s.session.explorer.tree.listings.get("/w/alpha/src"), Some(Listing::Loading)),
        "alpha's own saved folder is listed again"
    );
    s.session.explorer.step(Tree::Listed { dir: "/w/alpha/src".into(), result: Ok(vec![]) });
    s.run_explorer_effects();
    assert_eq!(open_dirs(&s), ["/w/alpha/src"], "the folder opens again once its listing answers Ok");
}

/// Answers every read sent for `project` until it is the one shown.
fn show_after_reads(s: &mut State, project: &str) {
    let mut answered = Vec::new();
    while s.session.workspace.project() != Some(project) || s.session.workspace.record().is_none() {
        let call = s
            .session.sync
            .sent
            .iter()
            .find_map(|c| match c {
                Command::Call { call, payload, .. }
                    if !answered.contains(call) && payload["key"].as_str().is_some_and(|k| k.ends_with(project)) =>
                {
                    Some(*call)
                }
                _ => None,
            })
            .expect("the project's reads");
        answered.push(call);
        s.apply(Output::Reply { call, result: Ok(None) });
    }
}

/// A folder opened in the frame the user switches projects is in the record saved on leaving.
#[test]
fn a_folder_opened_just_before_a_switch_is_saved() {
    let mut s = fresh();
    s.sync_explorer();
    s.session.explorer.step(Tree::Listed { dir: "/w/alpha".into(), result: Ok(vec![dir("/w/alpha/src")]) });
    s.session.explorer.step(Tree::Press("/w/alpha/src".into()));
    s.select_project("p-b");
    assert_eq!(last_write(&s, "p-a")["data"]["expandedDirs"], json!(["/w/alpha/src"]));
}

/// Two projects on one folder: the second shows its own (no) saved folders.
#[test]
fn a_project_on_the_same_folder_does_not_inherit_open_folders() {
    let mut s = src_open();
    s.session.projects.store.projects.iter_mut().find(|p| p.id == "p-b").unwrap().path = Some("/w/alpha".into());
    s.select_project("p-b");
    show_after_reads(&mut s, "p-b");
    s.sync_explorer();
    assert_eq!(s.session.explorer.tree.root.as_deref(), Some("/w/alpha"));
    assert_eq!(open_dirs(&s), Vec::<String>::new());
    s.select_project("p-a");
    s.sync_explorer();
    assert_eq!(
        open_dirs(&s),
        ["/w/alpha/src"],
        "the same root keeps its listing, so alpha's own folder opens again without a read"
    );
}
