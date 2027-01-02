use serde_json::json;

use super::git::{Decorations, Mark};
use super::search::{Content, FileHits, Match, Request, Search, Tab, highlights, parse_file_names, split_path};
use crate::git::StatusDetail;

fn hits(path: &str, lines: &[(usize, &str)]) -> FileHits {
    FileHits { path: path.into(), matches: lines.iter().map(|(line, text)| Match { line: *line, text: (*text).into() }).collect() }
}

#[test]
fn a_query_waits_for_its_debounce_then_asks_for_content_and_file_names() {
    let mut s = Search::default();
    s.set_query("fo".into(), 1000.0);
    assert_eq!(s.tick(Some("/p"), 1100.0), [], "180 ms for a two-character query");
    let sent = s.tick(Some("/p"), 1180.0);
    assert_eq!(
        sent,
        [
            Request::Content { id: 1, root: "/p".into(), query: "fo".into() },
            Request::FileNames { id: 1, root: "/p".into(), query: "fo".into() },
        ]
    );
    assert!(s.loading() && s.shows_tree(), "the tree stays until the first answer");
    assert_eq!(s.status().map(|(t, _)| t), Some("Searching for \u{201c}fo\u{201d}\u{2026}".into()));
    s.set_query("foo".into(), 1200.0);
    assert_eq!(s.due, Some(1290.0), "90 ms from three characters");
}

#[test]
fn answers_fill_the_tabs_and_a_stale_answer_is_dropped() {
    let mut s = Search::default();
    s.set_query("main".into(), 0.0);
    s.tick(Some("/p"), 100.0);
    s.content_done(0, "/p", Ok(Content { results: vec![hits("/p/x.rs", &[(1, "old")])], ..Content::default() }));
    assert!(s.results.is_empty(), "an older request's answer is dropped");
    s.content_done(1, "/p", Ok(Content::default()));
    s.files_done(1, "/p", Ok((vec!["/p/src/main.rs".into()], false)));
    assert!(!s.shows_tree() && !s.loading());
    assert_eq!(s.tab, Tab::Files, "the tab follows the kind that found something");
    assert_eq!(s.status(), None);
    s.pick_tab(Tab::Content);
    assert_eq!(s.tab, Tab::Content);
}

#[test]
fn a_short_query_shows_the_hint_and_nothing_matched_says_so() {
    let mut s = Search::default();
    s.set_query("a".into(), 0.0);
    assert_eq!(s.tick(Some("/p"), 500.0), []);
    assert!(s.too_short() && s.shows_tree());
    assert_eq!(s.status().map(|(t, _)| t), Some("Keep typing to start searching".into()));
    s.set_query("zz".into(), 0.0);
    s.tick(Some("/p"), 500.0);
    s.content_done(2, "/p", Ok(Content::default()));
    s.files_done(2, "/p", Ok((vec![], false)));
    let (title, hint) = s.status().expect("the empty state");
    assert_eq!(title, "No matches for \u{201c}zz\u{201d}");
    assert_eq!(hint, "Try a different term or a shorter phrase to broaden the search.");
}

#[test]
fn a_longer_query_narrows_the_last_results_while_it_runs() {
    let mut s = Search::default();
    s.set_query("fo".into(), 0.0);
    s.tick(Some("/p"), 500.0);
    s.content_done(1, "/p", Ok(Content { results: vec![hits("/p/a", &[(1, "foo"), (2, "fox")])], ..Content::default() }));
    s.set_query("foo".into(), 600.0);
    s.tick(Some("/p"), 700.0);
    assert_eq!(s.results, [hits("/p/a", &[(1, "foo")])]);
}

#[test]
fn a_failed_search_says_why_and_the_note_counts_skipped_files() {
    let mut s = Search::default();
    s.set_query("foo".into(), 0.0);
    s.tick(Some("/p"), 500.0);
    s.content_done(1, "/p", Err("ripgrep missing".into()));
    s.files_done(1, "/p", Ok((vec![], false)));
    assert_eq!(s.status(), Some(("Search unavailable".into(), "ripgrep missing".into())));
    s.truncated = true;
    s.failed = 2;
    s.scanned = 1;
    assert_eq!(s.note().as_deref(), Some("Results were truncated for performance. 2 files were skipped. Scanned 1 file."));
}

#[test]
fn the_host_answers_parse() {
    let content = Content::parse(&json!({
        "results": [{ "filePath": "/p/a.rs", "matches": [{ "lineNumber": 3, "lineText": "fn a()" }] }],
        "truncated": true, "scannedFiles": 9, "failedFiles": 1
    }))
    .expect("content");
    assert_eq!(content, Content { results: vec![hits("/p/a.rs", &[(3, "fn a()")])], truncated: true, scanned: 9, failed: 1 });
    let files = json!({ "files": [{ "path": "src/a.rs", "ignored": false }, { "path": "src", "ignored": false, "kind": "dir" }], "truncated": false });
    assert_eq!(parse_file_names("/p/", &files), Some((vec!["/p/src/a.rs".to_owned()], false)));
}

#[test]
fn file_name_results_join_with_a_windows_roots_backslashes() {
    let files = json!({ "files": [{ "path": "src/a.rs" }], "truncated": false });
    assert_eq!(parse_file_names("C:\\p\\", &files), Some((vec!["C:\\p\\src\\a.rs".to_owned()], false)));
}

#[test]
fn a_slow_answer_from_the_old_project_is_not_taken_for_the_new_ones() {
    use super::{Event, Explorer, step};
    let mut x = Explorer::default();
    step(&mut x, Event::Root(Some("/old".into())));
    x.search.set_query("main".into(), 0.0);
    let old = x.search.tick(x.root.clone().as_deref(), 500.0);
    let Request::Content { id: old_id, .. } = old[0].clone() else { panic!("content first") };
    step(&mut x, Event::Root(Some("/new".into())));
    x.search.set_query("main".into(), 600.0);
    let new = x.search.tick(Some("/new"), 1000.0);
    let Request::Content { id: new_id, .. } = new[0].clone() else { panic!("content first") };
    assert!(new_id > old_id, "the id carries across the project switch");
    x.search.content_done(old_id, "/old", Ok(Content { results: vec![hits("/old/main.rs", &[(1, "main")])], ..Content::default() }));
    x.search.files_done(old_id, "/old", Ok((vec!["/old/main.rs".into()], false)));
    assert!(x.search.results.is_empty() && x.search.files.is_none() && x.search.loading(), "the old answers are dropped");
    x.search.content_done(new_id, "/old", Ok(Content { results: vec![hits("/old/main.rs", &[(1, "main")])], ..Content::default() }));
    assert!(x.search.results.is_empty(), "an answer naming another root is dropped even with the current id");
    x.search.content_done(new_id, "/new", Ok(Content { results: vec![hits("/new/main.rs", &[(1, "main")])], ..Content::default() }));
    assert_eq!(x.search.results[0].path, "/new/main.rs");
}

#[test]
fn highlights_and_paths_split_like_the_web() {
    assert_eq!(highlights("Foo foo", "foo"), [(0, 3), (4, 7)]);
    assert_eq!(highlights("abc", " "), []);
    assert_eq!(split_path("/p/src/deep/a.rs", "/p"), ("a.rs", "src/deep"));
    assert_eq!(split_path("/p/a.rs", "/p"), ("a.rs", ""));
}

fn status(path: &str, status: &str) -> StatusDetail {
    StatusDetail { path: path.into(), status: status.into(), staged: false }
}

#[test]
fn decorations_mark_files_and_every_folder_above_a_change() {
    let d = Decorations::build("/p", &[status("src/a.rs", "modified"), status("src/a.rs", "added"), status("\"b c.txt\"", "deleted"), status("new/", "untracked")]);
    assert_eq!(d.file("/p/src/a.rs"), Some(Mark::Added), "the stronger status wins");
    assert_eq!(d.file("/p/b c.txt"), Some(Mark::Deleted));
    assert_eq!(d.file("/p/new/deep/x.rs"), Some(Mark::Untracked), "inside an untracked folder");
    assert!(d.dirty("/p/src") && d.dirty("/p/new") && d.dirty("/p/new/deep"));
    assert!(!d.dirty("/p") && !d.dirty("/p/other"));
    assert_eq!(d.file("/p/other.rs"), None);
    assert_eq!((Mark::Untracked.letter(), Mark::Renamed.label()), ("U", "Renamed"));
}

#[test]
fn a_search_whose_answers_were_lost_runs_again() {
    let mut s = Search::default();
    s.set_query("main".into(), 0.0);
    assert!(!s.rerun_lost(10.0), "nothing is out yet");
    assert_eq!(s.tick(Some("/p"), 1000.0).len(), 2);
    assert!(s.rerun_lost(1100.0));
    assert_eq!(s.tick(Some("/p"), 1100.0).len(), 2);
    assert!(s.loading());
}
