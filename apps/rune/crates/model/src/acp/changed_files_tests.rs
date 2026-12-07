use serde_json::json;

use super::changed_files::*;
use super::types::Object;
use crate::git::{DiffStat, FileDiffStat, StatusDetail};

fn call(value: serde_json::Value) -> Object {
    value.as_object().cloned().expect("object")
}

fn edit(path: &str, status: &str, old: &str, new: &str) -> Object {
    call(json!({
        "toolCallId": path, "kind": "edit", "status": status,
        "locations": [{ "path": path }],
        "content": [{ "type": "diff", "path": path, "oldText": old, "newText": new }]
    }))
}

fn detail(path: &str, status: &str, staged: bool) -> StatusDetail {
    StatusDetail { path: path.to_owned(), status: status.to_owned(), staged }
}

#[test]
fn paths_canonicalize_like_the_renderer() {
    assert_eq!(canonicalize_path("/w/a//b/./c/../d/"), "/w/a/b/d");
    assert_eq!(canonicalize_path("c:/x/../y"), "C:/y");
    assert_eq!(canonicalize_path("C:/.."), "C:");
    assert_eq!(canonicalize_path("//srv/share/../x"), "//srv/x");
    assert_eq!(canonicalize_path("../a/../../b"), "../../b");
    assert_eq!(canonicalize_path("/.."), "/");
    assert_eq!(resolve_file_path("src\\foo.ts", "/work/"), "/work/src/foo.ts");
    assert_eq!(resolve_file_path("/abs/x", "/work"), "/abs/x");
    assert_eq!(resolve_file_path("./a/../x", "/w"), "/w/x");
    assert_eq!(resolve_file_path("x", ""), "x");
}

#[test]
fn row_subtitles_are_relative_to_the_base() {
    assert_eq!(dir_name("/work/src/components/a.tsx", "/work"), "src/components");
    assert_eq!(dir_name("/work/a.tsx", "/work"), "");
    assert_eq!(dir_name("/other/b/a.tsx", "/work"), "/other/b");
    assert_eq!(dir_name("/a/b.ts", "/"), "a");
    assert_eq!(base_name("/w/src/a.ts"), "a.ts");
    assert_eq!(base_name("/"), "");
    assert_eq!(repo_relative("/repo/src/a.ts", "/repo/"), "src/a.ts");
    assert_eq!(repo_relative("/else/a.ts", "/repo"), "/else/a.ts");
}

#[test]
fn session_files_merge_spellings_and_sum_counts() {
    let calls = vec![
        edit("src/foo.ts", "completed", "a\n", "a\nb\n"),
        edit("/work/src/foo.ts", "completed", "a\nb\n", "c\n"),
        call(json!({ "kind": "read", "locations": [{ "path": "/work/r.ts" }] })),
        call(json!({ "kind": "delete", "status": "in_progress", "locations": [{ "path": "gone.ts" }] })),
        edit("bad.ts", "failed", "", "x\n"),
        call(json!({ "kind": "edit", "status": "completed", "locations": [{ "path": "   " }] })),
    ];
    let files = extract_changed_files(&calls, "/work");
    assert_eq!(files.len(), 3);
    assert_eq!(files[0], ChangedFile { path: "/work/src/foo.ts".into(), status: Some(FileStatus::Modified), added: 2, removed: 2 });
    assert_eq!(files[1].path, "/work/gone.ts");
    assert_eq!(files[1].status, None, "a running delete removed nothing yet");
    assert_eq!(files[2].status, None, "a failed edit changed nothing");
}

#[test]
fn a_later_call_settles_the_status() {
    let calls = vec![
        edit("a.ts", "completed", "", "x\n"),
        call(json!({ "kind": "delete", "status": "completed", "locations": [{ "path": "a.ts" }] })),
        call(json!({ "kind": "move", "status": "failed", "locations": [{ "path": "a.ts" }] })),
    ];
    let files = extract_changed_files(&calls, "/w");
    assert_eq!(files[0].status, Some(FileStatus::Deleted));
    assert_eq!((files[0].added, files[0].removed), (1, 0));
}

#[test]
fn git_rows_keep_porcelain_order_and_prefer_the_working_tree() {
    let statuses = vec![
        detail("b.ts", "modified", false),
        detail("a.ts", "added", true),
        detail("a.ts", "modified", false),
        detail("c.ts", "staged", true),
        detail("d.ts", "untracked", false),
    ];
    let stat = DiffStat {
        added: 3,
        removed: 1,
        files: Some(vec![FileDiffStat { path: "a.ts".into(), added: 3, removed: 1 }]),
        root: Some("/repo".into()),
    };
    let files = git_changed_files(&statuses, Some(&stat));
    let shown: Vec<_> = files.iter().map(|f| (f.path.as_str(), f.status, f.added, f.removed)).collect();
    assert_eq!(
        shown,
        vec![
            ("b.ts", Some(FileStatus::Modified), 0, 0),
            ("a.ts", Some(FileStatus::Added), 3, 1),
            ("c.ts", Some(FileStatus::Modified), 0, 0),
            ("d.ts", Some(FileStatus::Untracked), 0, 0),
        ]
    );
}

#[test]
fn git_state_waits_for_status_and_stat() {
    let statuses = vec![detail("a.ts", "modified", false)];
    assert_eq!(git_files("", None, false, None, false), GitFiles::Unavailable);
    assert_eq!(git_files("/w", None, false, None, false), GitFiles::Loading);
    assert_eq!(git_files("/w", None, true, None, false), GitFiles::Unavailable, "not a repository");
    assert_eq!(git_files("/w", Some(&statuses), false, None, false), GitFiles::Loading);
    match git_files("/w/sub", Some(&statuses), false, None, true) {
        GitFiles::Ready { root, files } => {
            assert_eq!(root, "/w/sub", "a failed stat falls back to the folder");
            assert_eq!(files.len(), 1);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn git_rows_list_only_what_the_session_touched() {
    let calls = vec![
        edit("src/a.ts", "completed", "", "x\n"),
        call(json!({ "kind": "move", "status": "completed", "locations": [{ "path": "old.ts" }, { "path": "new.ts" }] })),
        edit("skip.ts", "failed", "", "x\n"),
    ];
    let git = GitFiles::Ready {
        root: "/repo".into(),
        files: vec![
            ChangedFile { path: "src/a.ts".into(), status: Some(FileStatus::Modified), added: 4, removed: 1 },
            ChangedFile { path: "new.ts".into(), status: Some(FileStatus::Renamed), added: 0, removed: 0 },
            ChangedFile { path: "mine.ts".into(), status: Some(FileStatus::Modified), added: 9, removed: 0 },
            ChangedFile { path: "skip.ts".into(), status: Some(FileStatus::Added), added: 1, removed: 0 },
        ],
    };
    let changes = chat_changed_files("/repo", &calls, git);
    let paths: Vec<_> = changes.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["/repo/src/a.ts", "/repo/new.ts"]);
    assert_eq!((changes.total_added, changes.total_removed), (4, 1));
    assert_eq!(changes.row_base, "/repo");
    assert_eq!(changes.source, Source::Git);
    assert_eq!(summary(&changes), "This chat · 2 files, not committed");
}

#[test]
fn outside_git_every_touched_file_lists() {
    let calls = vec![edit("a.ts", "completed", "", "x\n")];
    let changes = chat_changed_files("/w", &calls, GitFiles::Unavailable);
    assert_eq!(changes.source, Source::Session);
    assert_eq!(summary(&changes), "This chat · 1 file edited");
    let loading = chat_changed_files("/w", &calls, GitFiles::Loading);
    assert!(loading.files.is_empty());
}

#[test]
fn the_fingerprint_ignores_order_and_tracks_counts() {
    let a = ChangedFile { path: "/w/a".into(), status: Some(FileStatus::Modified), added: 1, removed: 0 };
    let b = ChangedFile { path: "/w/b".into(), status: None, added: 0, removed: 2 };
    assert_eq!(fingerprint(&[a.clone(), b.clone()]), fingerprint(&[b.clone(), a.clone()]));
    assert_eq!(fingerprint(&[a.clone(), b.clone()]), "/w/a:1:0:modified\n/w/b:0:2:");
    let grown = ChangedFile { added: 2, ..a };
    assert_ne!(fingerprint(&[grown, b.clone()]), fingerprint(&[b]));
    assert_eq!(plural(1, "file"), "1 file");
    assert_eq!(plural(0, "file"), "0 files");
}

#[test]
fn the_store_path_builds_only_the_touched_rows_and_matches_the_hook() {
    let calls = vec![edit("src/a.rs", "completed", "", "x\n"), edit("gone.rs", "completed", "", "x\n")];
    let statuses = vec![
        detail("src/a.rs", "modified", false),
        detail("mine.rs", "modified", false),
        detail("src/a.rs", "added", true),
    ];
    let stat = DiffStat {
        added: 5,
        removed: 1,
        files: Some(vec![FileDiffStat { path: "src/a.rs".into(), added: 4, removed: 1 }, FileDiffStat { path: "mine.rs".into(), added: 1, removed: 0 }]),
        root: Some("/repo".into()),
    };
    let state = git_state("/repo/sub", Some(&statuses), false, Some(&stat), false);
    let fast = chat_changed_files_in("/repo", &calls, state);
    let slow = chat_changed_files("/repo", &calls, git_files("/repo/sub", Some(&statuses), false, Some(&stat), false));
    assert_eq!(fast, slow);
    assert_eq!(fast.files, [ChangedFile { path: "/repo/src/a.rs".into(), status: Some(FileStatus::Added), added: 4, removed: 1 }]);
    assert_eq!(git_state("/w", None, false, None, false), GitState::Loading);
    assert_eq!(git_state("/w", None, true, None, false), GitState::Unavailable);
    assert!(chat_changed_files_in("/w", &[], git_state("/w", Some(&statuses), false, None, true)).files.is_empty(), "nothing touched, nothing built");
}
