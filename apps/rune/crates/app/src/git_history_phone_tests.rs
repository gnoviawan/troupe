//! The phone Git History tab is the two-line list, not the desktop table.

use rune::Runtime;
use serde_json::{Value, json};

use crate::State;
use crate::tests::{present, read_reply, runtime_with, showing_alpha, tap};

fn texts(rt: &Runtime<State>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.text)
        .collect()
}

fn phone_with_log() -> Runtime<State> {
    let mut s = showing_alpha();
    s.apply(read_reply(7, Value::Null));
    s.apply(read_reply(8, Value::Null));
    s.workspace.step(model::workspace::Event::AddGitHistoryTab(
        "/w/alpha".into(),
        None,
    ));
    let mut rt = runtime_with(s, (390.0, 844.0));
    rt.update_if(|s, _| {
        s.history_tick();
        let at = s.history.unsent.iter().position(|(path, _)| path == "/git/log").expect("a log read");
        let (_, tag) = s.history.unsent.remove(at);
        let log = json!([
            { "hash": "aaaaaaa1", "shortHash": "aaaaaaa", "parents": ["bbbbbbb2"], "refs": ["HEAD -> refs/heads/main"], "author": "Ada", "date": "2026-11-25T10:00:00Z", "subject": "link the guide" },
            { "hash": "bbbbbbb2", "shortHash": "bbbbbbb", "parents": [], "refs": ["refs/heads/feature/login"], "author": "Bo", "date": "2026-11-24T10:00:00Z", "subject": "add utils" },
        ]);
        s.history_replied(tag, Ok(log));
        true
    });
    rt.frame(0.016);
    rt
}

#[test]
fn the_phone_history_is_a_two_line_list() {
    let rt = phone_with_log();
    let lines = texts(&rt);
    assert_eq!(
        lines
            .iter()
            .filter(|line| line.as_str() == "Git History")
            .count(),
        2,
        "the header and the panel both read Git History: {lines:?}"
    );
    assert!(lines.iter().any(|line| line == "link the guide"));
    assert!(lines.iter().any(|line| line == "add utils"));
    assert!(
        lines.iter().any(|line| line == "main"),
        "the HEAD ref is a chip"
    );
    assert!(
        lines.iter().any(|line| line == "feature/login"),
        "a branch ref is a chip"
    );
    assert!(
        !lines.iter().any(|line| line == "Graph"),
        "the desktop table columns stay off the phone"
    );
    assert!(present(&rt, "git-history-phone-refresh"));
    let filter = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.label.as_deref() == Some("Filter commits"));
    assert!(filter.is_some(), "the phone filter is named Filter commits");
}

#[test]
fn an_author_filter_hides_the_phone_lane_graph() {
    let mut rt = phone_with_log();
    let graph = "git-lane-graph-git-history-/w/alpha";
    assert!(present(&rt, graph), "the full list draws the lane graph");
    rt.update_if(|s, _| {
        s.history
            .filters
            .entry("/w/alpha".into())
            .or_default()
            .author = Some("Ada".into());
        true
    });
    rt.frame(0.016);
    let lines = texts(&rt);
    assert!(lines.iter().any(|line| line == "link the guide"));
    assert!(
        !lines.iter().any(|line| line == "add utils"),
        "Bo's commit is not Ada's"
    );
    assert!(
        !present(&rt, graph),
        "the graph is the full list, so it stays off a filtered list"
    );

    rt.update_if(|s, _| {
        s.history
            .filters
            .get_mut("/w/alpha")
            .expect("filters")
            .author = Some("Nobody".into());
        true
    });
    rt.frame(0.016);
    let lines = texts(&rt);
    assert!(
        lines
            .iter()
            .any(|line| line == "No commits match this filter."),
        "{lines:?}"
    );
    assert!(!present(&rt, graph));
}

#[test]
fn a_refresh_keeps_the_rows_and_ignores_a_second_press() {
    let mut rt = phone_with_log();
    assert!(!present(&rt, "git-history-phone-refresh-busy"));
    tap(&mut rt, "git-history-phone-refresh");
    assert!(
        present(&rt, "git-history-phone-refresh-busy"),
        "the button shows it is working"
    );
    assert!(
        texts(&rt).iter().any(|line| line == "link the guide"),
        "the cached rows stay"
    );
    assert_eq!(
        rt.state
            .history
            .unsent
            .iter()
            .filter(|(path, _)| path == "/git/log")
            .count(),
        1
    );
    tap(&mut rt, "git-history-phone-refresh");
    assert_eq!(
        rt.state
            .history
            .unsent
            .iter()
            .filter(|(path, _)| path == "/git/log")
            .count(),
        1,
        "a second press does not send again"
    );
    let tag = rt
        .state
        .history
        .unsent
        .iter()
        .find(|(path, _)| path == "/git/log")
        .map(|(_, tag)| tag.clone())
        .expect("the log read");
    rt.update_if(|s, _| {
        let at = s.history.unsent.iter().position(|(path, _)| path == "/git/log").expect("the log read");
        s.history.unsent.remove(at);
        s.history_replied(tag, Ok(json!([
            { "hash": "aaaaaaa1", "shortHash": "aaaaaaa", "parents": ["bbbbbbb2"], "refs": ["HEAD -> refs/heads/main"], "author": "Ada", "date": "2026-11-25T10:00:00Z", "subject": "link the guide" },
        ])));
        true
    });
    rt.frame(0.016);
    assert!(!present(&rt, "git-history-phone-refresh-busy"));
    assert!(texts(&rt).iter().any(|line| line == "link the guide"));
}
