use serde_json::{Value, json};

use super::Follow;
use crate::acp::State;
use crate::acp::types::SessionStatus;

const CLAUDE: &str = "acp-registry:claude-acp";

fn state() -> State {
    let mut value = serde_json::to_value(State::default()).expect("a state");
    value["sessions"] = json!({ "s1": {
        "id": "s1", "agentId": "old", "status": "active", "title": null, "activeTurn": false,
        "openTurnId": null, "lastError": null, "cwd": "/p", "projectId": "proj",
    } });
    value["sessionUsage"] = json!({ "s1": { "used": 1, "size": 10, "baselineUsed": 0, "source": "acp", "rateLimit": { "status": "rejected" } } });
    serde_json::from_value(value).expect("a state")
}

fn keys(s: &State) -> Vec<(String, String)> {
    s.config_to_live_agent.iter().map(|(k, v)| (k.clone(), v.as_str().unwrap_or_default().to_owned())).collect()
}

#[test]
fn a_follow_waits_for_the_new_agent_then_moves_the_chat_and_clears_its_limit() {
    let mut s = state();
    assert_eq!(s.follow_limit_agent("s1", Some("other"), "new", CLAUDE), Follow::Stale, "the chat moved elsewhere first");
    assert_eq!(s.follow_limit_agent("s1", Some("old"), "new", CLAUDE), Follow::Waiting);
    s.agent_status.insert("new".into(), json!("connected"));
    assert_eq!(s.follow_limit_agent("s1", Some("old"), "new", CLAUDE), Follow::Followed);
    let session = &s.sessions["s1"];
    assert_eq!((session.agent_id.as_str(), session.status), ("new", SessionStatus::Active));
    assert_eq!(s.session_usage["s1"].rate_limit, None);
    assert!(keys(&s).is_empty(), "nothing is keyed before the account list read after the move arrives");
}

#[test]
fn a_follow_moves_a_key_of_the_chats_own_at_once() {
    let mut s = state();
    let chat_key = crate::acp::reuse_key::agent_reuse_key(CLAUDE, "/p", Some("proj"), Some("s1"));
    s.config_to_live_agent.insert(chat_key.clone(), json!("old"));
    s.agent_status.insert("new".into(), json!("connected"));
    assert_eq!(s.follow_limit_agent("s1", Some("old"), "new", CLAUDE), Follow::Followed);
    assert_eq!(s.config_to_live_agent.get(&chat_key), Some(&Value::from("new")));
}

#[test]
fn a_project_account_follow_takes_the_projects_key_and_renews_its_launch() {
    let mut s = state();
    s.agent_status.insert("new".into(), json!("connected"));
    assert_eq!(s.follow_limit_agent("s1", Some("old"), "new", CLAUDE), Follow::Followed);
    assert!(s.key_limit_agent("s1", "new", CLAUDE, false));
    let project_key = crate::acp::reuse_key::agent_reuse_key(CLAUDE, "/p", Some("proj"), None);
    assert_eq!(keys(&s), vec![(project_key, "new".to_owned())], "a chat following its Project gets no key of its own");
    assert_eq!(s.credential_epoch(CLAUDE, "proj"), 1, "the Project's launch is renewed");
}

#[test]
fn an_own_account_follow_keys_the_chat_and_leaves_the_project_alone() {
    let mut s = state();
    s.agent_status.insert("new".into(), json!("connected"));
    assert_eq!(s.follow_limit_agent("s1", Some("old"), "new", CLAUDE), Follow::Followed);
    assert!(s.key_limit_agent("s1", "new", CLAUDE, true));
    let chat_key = crate::acp::reuse_key::agent_reuse_key(CLAUDE, "/p", Some("proj"), Some("s1"));
    assert_eq!(keys(&s), vec![(chat_key, "new".to_owned())], "the Project's key is not taken by the chat's own Account's agent");
    assert_eq!(s.credential_epoch(CLAUDE, "proj"), 0, "the Project's launch is not renewed");
}

#[test]
fn keying_skips_a_chat_that_moved_on() {
    let mut s = state();
    assert!(!s.key_limit_agent("s1", "new", CLAUDE, false), "the chat still runs the old agent");
    assert!(keys(&s).is_empty());
    assert_eq!(s.credential_epoch(CLAUDE, "proj"), 0);
}

#[test]
fn a_closed_chat_is_not_reopened_by_a_waiting_follow() {
    let mut s = state();
    s.sessions.get_mut("s1").expect("chat").status = SessionStatus::Closed;
    s.agent_status.insert("new".into(), json!("connected"));
    assert_eq!(s.follow_limit_agent("s1", Some("old"), "new", CLAUDE), Follow::Stale);
    assert_eq!(s.sessions["s1"].status, SessionStatus::Closed);
}
