use serde_json::{Value, json};

use crate::git_history::*;
use crate::tests::{connected, projects_frame, read_reply};

#[test]
fn iso_dates_read_as_utc_milliseconds() {
    assert_eq!(parse_iso("1970-01-01T00:00:00Z"), Some(0.0));
    assert_eq!(parse_iso("2026-11-25T10:00:00+07:00"), parse_iso("2026-11-25T03:00:00Z"));
    assert_eq!(parse_iso("2000-03-01T00:00:00Z"), Some(951_868_800_000.0));
}

#[test]
fn relative_times_match_the_web_client() {
    let now = parse_iso("2026-11-25T12:00:00Z").unwrap();
    assert_eq!(relative_time("2026-11-25T11:59:30Z", now), "now");
    assert_eq!(relative_time("2026-11-25T11:15:00Z", now), "45m");
    assert_eq!(relative_time("2026-11-24T09:00:00Z", now), "1d");
    assert_eq!(relative_time("2026-10-01T09:00:00Z", now), "7w");
    assert_eq!(relative_time("2026-01-05T09:00:00Z", now), "Jan 5, 2026");
    assert_eq!(count_label(1), "1 commit");
    assert_eq!(count_label(200), "200+ commits");
}

#[test]
fn refs_read_like_describe_ref() {
    assert_eq!(describe_ref("HEAD -> refs/heads/main"), ("main".to_owned(), RefKind::Head));
    assert_eq!(describe_ref("HEAD"), ("HEAD".to_owned(), RefKind::Head));
    assert_eq!(describe_ref("refs/heads/feature/login"), ("feature/login".to_owned(), RefKind::Branch));
    assert_eq!(describe_ref("refs/remotes/origin/main"), ("origin/main".to_owned(), RefKind::Remote));
    assert_eq!(describe_ref("tag: refs/tags/v1.0"), ("v1.0".to_owned(), RefKind::Tag));
    assert_eq!(describe_ref("tag: v1.0"), ("v1.0".to_owned(), RefKind::Tag));
}

fn commit(hash: &str, author: &str, subject: &str) -> Value {
    json!({ "hash": hash, "shortHash": &hash[..7], "parents": [], "refs": [], "author": author, "date": "2026-11-25T10:00:00Z", "subject": subject })
}

#[test]
fn a_history_tab_reads_the_log_and_a_commit_opens_its_file_diff() {
    let mut s = connected();
    s.apply(read_reply(2, Value::Null));
    s.apply(read_reply(3, Value::Null));
    s.apply(projects_frame());
    for call in 4..=10 {
        s.apply(read_reply(call, Value::Null));
    }
    s.session.workspace.step(model::workspace::Event::AddGitHistoryTab("/w/alpha".into(), None));
    s.history_tick();
    let (path, tag) = s.session.history.unsent.pop().expect("a log read");
    assert_eq!(path, "/git/log");
    let log = json!([commit("aaaaaaa1", "Ada", "link the guide"), commit("bbbbbbb2", "Bo", "add utils")]);
    s.history_replied(tag, Ok(log));
    assert_eq!(s.visible_commits("/w/alpha").len(), 2);
    s.session.history.filters.entry("/w/alpha".into()).or_default().author = Some("Bo".into());
    assert_eq!(s.visible_commits("/w/beta").len(), 0, "another working copy keeps its own filters");
    assert!(s.history_filters("/w/beta").author.is_none());
    assert_eq!(s.visible_commits("/w/alpha").iter().map(|c| c.subject.as_str()).collect::<Vec<_>>(), ["add utils"]);
    s.select_commit("/w/alpha", "bbbbbbb2");
    let (path, tag) = s.session.history.unsent.pop().expect("a detail read");
    assert_eq!(path, "/git/commit-detail");
    s.history_replied(tag, Ok(json!({ "hash": "bbbbbbb2", "authorEmail": "bo@x", "message": "add utils", "parents": [], "files": [{ "path": "src/utils.ts", "oldPath": null, "status": "added", "added": 3, "removed": 0 }], "filesTruncated": false })));
    let file = match s.session.history.details.get(&("/w/alpha".to_owned(), "bbbbbbb2".to_owned())) {
        Some(Read::Ready(d)) => d.files[0].clone(),
        other => panic!("{other:?}"),
    };
    s.open_commit_file("/w/alpha", "bbbbbbb2", &file);
    s.history_tick();
    let (path, tag) = s.session.history.unsent.pop().expect("a file diff read");
    assert_eq!(path, "/git/commit-file-diff");
    let HistoryFetch::FileDiff { tab } = tag.clone() else { panic!() };
    s.history_replied(tag, Ok(json!({ "diff": "diff --git a/src/utils.ts b/src/utils.ts\nnew file mode 100644\n--- /dev/null\n+++ b/src/utils.ts\n@@ -0,0 +1 @@\n+export {}\n", "tooLarge": false })));
    assert_eq!(s.session.history.diff_views[&tab].files()[0].additions(), 1);
}

#[test]
fn a_stale_log_reply_is_ignored() {
    let mut s = connected();
    s.refresh_log("/r");
    s.refresh_log("/r");
    let (_, second) = s.session.history.unsent.pop().unwrap();
    let (_, first) = s.session.history.unsent.pop().unwrap();
    s.history_replied(second, Ok(json!([commit("ccccccc3", "A", "new")])));
    s.history_replied(first, Ok(json!([])));
    assert_eq!(s.visible_commits("/r").len(), 1);
}

fn stored(hash: &str, short: &str, refs: &[&str], author: &str, subject: &str) -> Commit {
    Commit {
        hash: hash.to_owned(),
        short_hash: short.to_owned(),
        parents: Vec::new(),
        refs: refs.iter().map(|r| (*r).to_owned()).collect(),
        author: author.to_owned(),
        date: "2026-11-25T10:00:00Z".to_owned(),
        subject: subject.to_owned(),
    }
}

fn subjects(s: &crate::State) -> Vec<&str> {
    s.visible_commits("/r").iter().map(|c| c.subject.as_str()).collect()
}

#[test]
fn the_history_filter_matches_refs_and_any_part_of_a_hash() {
    let mut s = connected();
    s.session.history.log.insert(
        "/r".into(),
        Read::Ready(vec![
            stored("aaaa1111bbbb2222cccccccccccccccccccccccc", "aaaa111", &["HEAD -> refs/heads/feature/login"], "Ada", "unrelated"),
            stored("dddd3333eeee4444ffffffffffffffffffffffff", "dddd333", &[], "Bo", "add utils"),
        ]),
    );
    let set = |s: &mut crate::State, q: &str| {
        s.session.history.filters.entry("/r".into()).or_default().query = rune::TextEdit::new(q);
    };
    set(&mut s, "login");
    assert_eq!(subjects(&s), ["unrelated"], "a ref name matches");
    set(&mut s, "LOGIN");
    assert_eq!(subjects(&s), ["unrelated"], "the ref match ignores case");
    set(&mut s, "1111bbbb");
    assert_eq!(subjects(&s), ["unrelated"], "a middle slice of the hash matches");
    set(&mut s, "dddd333");
    assert_eq!(subjects(&s), ["add utils"], "the short hash matches");
    set(&mut s, "utils");
    assert_eq!(subjects(&s), ["add utils"]);
    set(&mut s, "bo");
    assert_eq!(subjects(&s), ["add utils"], "the author matches");
    set(&mut s, "nope");
    assert!(subjects(&s).is_empty());
}

#[test]
fn an_empty_log_and_a_failed_log_use_reacts_empty_copy() {
    let mut rt = crate::tests::runtime_at((1280.0, 800.0));
    for call in 7..=10 {
        rt.state.apply(read_reply(call, Value::Null));
    }
    rt.update_if(|s, _| {
        s.session.workspace.step(model::workspace::Event::AddGitHistoryTab("/w/alpha".into(), None));
        s.session.history.log.insert("/w/alpha".into(), Read::Ready(Vec::new()));
        true
    });
    rt.frame(0.016);
    let lines = |rt: &rune::Runtime<crate::State>| -> Vec<String> { rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect() };
    let shown = lines(&rt);
    assert!(shown.iter().any(|l| l == "No commit history"));
    assert!(shown.iter().any(|l| l.contains("Make your first commit")), "{shown:?}");
    rt.update_if(|s, _| {
        s.session.history.log.insert("/w/alpha".into(), Read::Failed("not a git repository".into()));
        true
    });
    rt.frame(0.016);
    let shown = lines(&rt);
    assert!(shown.iter().any(|l| l.contains("may not be a Git repository")), "{shown:?}");
    assert!(!shown.iter().any(|l| l.contains("Make your first commit")));
}

#[test]
fn a_commit_date_is_the_full_local_time_and_its_age() {
    let now = parse_iso("2026-11-25T12:00:00Z").unwrap();
    let iso = "2026-11-25T10:00:00Z";
    // The full date is pinned here rather than asked of the formatter under test; a fixed
    // local time keeps the expected string the same on every machine.
    assert_eq!(
        commit_date_with(iso, now, |_| "Nov 25, 2026, 10:00 AM".to_owned()),
        "Nov 25, 2026, 10:00 AM · 2h"
    );
    assert_eq!(commit_date_with("not a date", now, |_| unreachable!("no date to print")), "not a date", "an unreadable date stays as it came");
}

#[test]
fn closing_the_last_history_tab_drops_its_filters() {
    let mut s = connected();
    s.apply(read_reply(2, Value::Null));
    s.apply(read_reply(3, Value::Null));
    s.apply(projects_frame());
    for call in 4..=10 {
        s.apply(read_reply(call, Value::Null));
    }
    s.session.workspace.step(model::workspace::Event::AddGitHistoryTab("/w/alpha".into(), None));
    s.history_tick();
    s.session.history.filters.entry("/w/alpha".into()).or_default().detail_hidden = true;
    s.history_tick();
    assert!(s.session.history.filters.contains_key("/w/alpha"), "the open tab keeps its details closed");

    let root = s.session.workspace.root().clone();
    let leaf = model::workspace::leaves(&root)
        .into_iter()
        .find(|l| l.tabs.iter().any(|t| matches!(t, model::workspace::Tab::GitHistory { cwd, .. } if cwd == "/w/alpha")))
        .expect("the history tab's pane");
    let tab = leaf
        .tabs
        .iter()
        .find_map(|t| match t {
            model::workspace::Tab::GitHistory { id, .. } => Some(id.clone()),
            _ => None,
        })
        .expect("the history tab");
    s.session.workspace.step(model::workspace::Event::CloseTab(leaf.id.clone(), tab));
    s.history_tick();
    assert!(!s.session.history.filters.contains_key("/w/alpha"), "detail_hidden does not outlive its tab");
}
