use model::editor::{Event, Read, sha256_hex};
use model::workspace::Tab;
use rune::{Key, KeyEvent, Mods};

use crate::State;
use crate::editor_tab_limit::{EDITOR_TAB_LIMIT, TOO_MANY_BODY, TOO_MANY_TITLE};
use crate::tests::loaded;

fn path(i: usize) -> String {
    format!("/w/alpha/src/f{i}.rs")
}

fn editor_tabs(s: &State) -> Vec<String> {
    model::workspace::leaves(s.session.workspace.root())
        .iter()
        .flat_map(|l| l.tabs.iter())
        .filter_map(|t| match t {
            Tab::Editor { file_path, .. } => Some(file_path.clone()),
            _ => None,
        })
        .collect()
}

/// Opens `count` files, each read from disk at time `i + 1`, so file 0 is the oldest.
fn opened(count: usize) -> State {
    let mut s = loaded();
    // The project's workspace is on screen: only then do editor tabs mount their files.
    s.session.workspace.ready = true;
    for i in 0..count {
        s.open_file(&path(i));
        let read = Read { content: "a".into(), modified_at: i as f64 + 1.0, content_hash: Some(sha256_hex("a")) };
        s.session.editors.step(Event::Loaded { path: path(i), result: Ok(read) });
        s.session.editors.effects.clear();
    }
    s
}

fn dirty(s: &mut State, p: &str) {
    s.session.editors.key(p, &KeyEvent { key: Key::Text("x".into()), mods: Mods::default() });
}

fn toasts(s: &State) -> Vec<(String, Option<String>)> {
    s.toasts.visible().iter().map(|t| (t.title.clone(), t.description.clone())).collect()
}

#[test]
fn fifteen_files_open_without_a_toast() {
    let s = opened(EDITOR_TAB_LIMIT);
    assert_eq!(editor_tabs(&s).len(), 15);
    assert!(toasts(&s).is_empty());
}

#[test]
fn the_sixteenth_file_closes_the_oldest_clean_one_that_is_not_active() {
    let mut s = opened(EDITOR_TAB_LIMIT);
    s.session.workspace.files.active = Some(path(14));
    s.open_file(&path(15));
    let tabs = editor_tabs(&s);
    assert_eq!(tabs.len(), 15);
    assert!(!tabs.contains(&path(0)), "the oldest clean file went");
    assert!(tabs.contains(&path(15)));
    assert!(s.session.workspace.files.get(&path(0)).is_none() && !s.session.editors.docs.docs.contains_key(&path(0)));
    assert!(toasts(&s).is_empty(), "an eviction says nothing, as in React");
}

#[test]
fn the_active_file_and_files_with_unsaved_work_are_not_evicted() {
    let mut s = opened(EDITOR_TAB_LIMIT);
    dirty(&mut s, &path(0));
    s.session.workspace.files.active = Some(path(1));
    s.open_file(&path(15));
    let tabs = editor_tabs(&s);
    assert!(tabs.contains(&path(0)), "the oldest file is dirty");
    assert!(tabs.contains(&path(1)), "and the next is active");
    assert!(!tabs.contains(&path(2)), "so the oldest clean inactive one went");
    assert_eq!(tabs.len(), 15);
}

#[test]
fn with_every_other_file_unsaved_the_sixteenth_is_refused_with_the_toast() {
    let mut s = opened(EDITOR_TAB_LIMIT);
    for i in 0..EDITOR_TAB_LIMIT {
        dirty(&mut s, &path(i));
    }
    s.session.workspace.files.active = Some(path(3));
    s.open_file(&path(15));
    assert_eq!(editor_tabs(&s).len(), 15);
    assert!(!editor_tabs(&s).contains(&path(15)), "a refused file gets no tab");
    s.open_file_at(&path(15), 4);
    assert!(!s.session.editors.lines.contains_key(&path(15)), "nor does its cited line wait for a later open");
    assert_eq!(toasts(&s).first(), Some(&(TOO_MANY_TITLE.to_owned(), Some(TOO_MANY_BODY.to_owned()))));
    assert_eq!(TOO_MANY_TITLE, "Too many open tabs");
    assert_eq!(TOO_MANY_BODY, "Close a tab or save your changes to open more files.");
}

#[test]
fn a_file_already_open_activates_at_the_limit_without_evicting() {
    let mut s = opened(EDITOR_TAB_LIMIT);
    s.open_file(&path(0));
    assert_eq!(editor_tabs(&s).len(), 15);
    assert!(editor_tabs(&s).contains(&path(0)));
    assert!(toasts(&s).is_empty());
}

#[test]
fn a_conflicted_draft_counts_as_unsaved_work() {
    let mut s = opened(EDITOR_TAB_LIMIT - 1);
    s.open_file(&path(14));
    s.session.editors.docs.docs.get_mut(&path(0)).expect("doc").draft_conflict =
        Some(model::editor::Draft { content: "d".into(), saved_at: 0.0 });
    s.session.workspace.files.active = Some(path(14));
    s.open_file(&path(15));
    assert!(editor_tabs(&s).contains(&path(0)), "its draft is unsaved work");
    assert!(!editor_tabs(&s).contains(&path(1)));
}

#[test]
fn a_drop_whose_pane_the_tab_limit_closed_opens_in_the_active_pane() {
    let mut s = opened(EDITOR_TAB_LIMIT);
    let new = path(EDITOR_TAB_LIMIT);
    s.open_dropped_file(new.clone(), "a-pane-that-is-gone", model::workspace::Position::Center);
    assert!(editor_tabs(&s).contains(&new), "the dropped file opens instead of being lost");
    assert_eq!(editor_tabs(&s).len(), EDITOR_TAB_LIMIT);
}
