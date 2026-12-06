use std::collections::BTreeMap;

use serde_json::json;

use super::*;

#[test]
fn the_watch_state_replaces_and_a_delta_updates_or_drops_a_record() {
    let mut a = ChatActivity::default();
    let n = a
        .replace(json!({ "sessions": {
            "s1": { "busy": true, "needsYou": false, "unread": false, "turnEnd": null, "projectId": "p" },
            "s2": { "busy": false, "needsYou": true, "unread": false, "turnEnd": null }
        }}))
        .unwrap();
    assert_eq!(n, 2);
    assert!(a.get("s1").unwrap().busy);
    assert_eq!(a.get("s1").unwrap().project(), Some("p"));
    assert_eq!(a.get("s2").unwrap().project(), None);

    a.apply(json!({ "sessionId": "s3", "busy": false, "needsYou": false, "unread": true,
        "turnEnd": { "seq": 4, "logEpoch": "e" }, "projectId": "__unassigned__" }))
        .unwrap();
    assert!(a.get("s3").unwrap().unread);
    assert_eq!(a.get("s3").unwrap().project(), None);

    a.apply(json!({ "sessionId": "s1", "busy": false, "needsYou": false, "unread": false, "turnEnd": null }))
        .unwrap();
    assert!(a.get("s1").is_none());
    assert!(a.replace(json!("nope")).is_err());
    assert_eq!(a.sessions.len(), 2);
}

#[test]
fn needs_you_wins_then_running_then_unread() {
    assert_eq!(live_state(true, true, true), LiveState::NeedsYou);
    assert_eq!(live_state(false, true, true), LiveState::Running);
    assert_eq!(live_state(false, false, true), LiveState::Done);
    assert_eq!(live_state(false, false, false), LiveState::Idle);
}

#[test]
fn the_rail_and_phone_words_match_react() {
    assert_eq!(LiveState::NeedsYou.rail_word(), Some("Needs you"));
    assert_eq!(LiveState::Running.rail_word(), Some("Running"));
    assert_eq!(LiveState::Done.rail_word(), Some("Finished · not opened yet"));
    assert_eq!(LiveState::Idle.rail_word(), None);
    assert_eq!(LiveState::Done.status_word(), Some("New activity"));
    assert_eq!(needs_you_label(1), "1 needs you");
    assert_eq!(needs_you_label(3), "3 need you");
}

#[test]
fn a_stack_collapses_consecutive_repeats_only() {
    let ids = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    assert_eq!(stack_agent_ids(&ids(&["a", "a", "b", "a"])), ids(&["a", "b", "a"]));
    assert_eq!(stack_layout(2).0, 9.0);
    assert_eq!(stack_layout(5).1.len(), 5);
    assert_eq!(stack_layout(9).1.len(), 5);
}

#[test]
fn the_row_label_and_tooltip_detail_read_like_react() {
    assert_eq!(chat_row_label("Fix it", 1, None, None), "Fix it");
    assert_eq!(
        chat_row_label("Fix it", 3, Some("Started by Plan"), Some("Running")),
        "Fix it, 3 agents, Started by Plan, Running"
    );
    assert_eq!(tooltip_detail(Some("Started by Plan"), "3h"), "Started by Plan · 3h ago");
    assert_eq!(tooltip_detail(None, "now"), "now");
    let title = |id: &str| (id == "parent").then(|| "Plan".to_owned());
    assert_eq!(started_by_label(Some("parent"), title).as_deref(), Some("Started by Plan"));
    assert_eq!(started_by_label(Some("gone"), title), None);
    assert_eq!(started_by_label(None, title), None);
}

#[test]
fn the_project_count_keeps_only_requests_its_rows_do_not_show() {
    let needs: BTreeMap<String, String> = [("c1", "p"), ("c7", "p"), ("c9", "p"), ("x", "other")]
        .into_iter()
        .map(|(a, b)| (a.to_owned(), b.to_owned()))
        .collect();
    let rows = ["c0", "c1", "c2", "c3", "c4", "c5", "c6", "c7"];
    // The first five are drawn: c1 is covered; c7 (past the limit) and c9 (in another copy).
    assert_eq!(attention_outside_rows("p", &needs, &rows, |i| i < 5), (2, Some("c7".to_owned())));
    // Show more open: every row is drawn; only c9 stays outside.
    assert_eq!(attention_outside_rows("p", &needs, &rows, |_| true), (1, Some("c9".to_owned())));
    assert_eq!(attention_outside_rows("q", &needs, &rows, |_| true), (0, None));
}

fn local<'a>(closed: bool, last_error: Option<&'a str>, agent_status: Option<&'a str>) -> LocalChat<'a> {
    LocalChat { project_id: "p", closed, last_error, agent_status }
}

#[test]
fn an_open_chat_that_cannot_resume_needs_you_without_a_host_request() {
    let host = Record { needs_you: true, ..Record::default() };
    assert!(chat_needs_you(Some(&host), None), "the host's request");
    assert!(!chat_needs_you(None, None));
    let failed = local(true, Some("Resume failed: agent exited"), None);
    assert!(chat_needs_you(None, Some(&failed)), "a closed chat whose resume failed");
    assert!(chat_needs_you(None, Some(&local(true, Some(CODEX_SIGNED_OUT), None))), "Codex signed out");
    assert!(chat_needs_you(None, Some(&local(false, None, Some("disconnected")))), "a disconnected agent");
    assert!(!chat_needs_you(None, Some(&local(true, None, None))), "a cleanly stopped chat resumes on its own");
    assert!(!chat_needs_you(None, Some(&local(true, Some("The turn failed"), None))), "a turn that ended in an error");
    assert!(!chat_needs_you(None, Some(&local(false, Some("Resume failed: agent exited"), None))), "only a closed session");
    let no_project = LocalChat { project_id: "", ..failed };
    assert!(!chat_needs_you(None, Some(&no_project)), "a session with no project");
}
