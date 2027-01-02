use super::*;

fn error(message: &str, code: Option<&str>) -> HostError {
    HostError::new(message.into(), code.map(str::to_owned))
}

#[test]
fn only_a_missing_session_counts_as_a_miss() {
    assert!(misses_session(&error("Resource not found", Some("not_found"))));
    assert!(misses_session(&error("Session not found: s1", Some("not_found"))));
    assert!(misses_session(&error("ACP_RESOURCE_NOT_FOUND: Resource not found", None)));
    assert!(!misses_session(&error("unknown agent: a1", Some("not_found"))));
    assert!(!misses_session(&error("persisted session not found", Some("not_found"))));
    assert!(!misses_session(&error("resume timed out after 30s", Some("not_implemented"))));
    assert!(!misses_session(&error("Authentication required", Some("agent_auth_required"))));
}

#[test]
fn a_reopen_waits_once_for_an_unread_list() {
    let mut state = State::default();
    let mut fx = Vec::new();
    assert!(!state.hold_for_accounts(1, "s1", "c", &mut fx), "nothing waits unless the app asks");
    state.await_account_lists(BTreeSet::from(["c".to_owned()]));
    assert!(state.hold_for_accounts(1, "s1", "c", &mut fx));
    assert_eq!(state.release_account_wait("c").len(), 1);
    state.await_account_lists(BTreeSet::from(["c".to_owned()]));
    assert!(!state.hold_for_accounts(1, "s1", "c", &mut fx), "a released reopen goes on");
    assert!(state.hold_for_accounts(2, "s2", "c", &mut fx));
}

#[test]
fn the_chat_keyed_agent_moves_to_the_new_session() {
    let mut state = State::default();
    let old = agent_reuse_key("c", "/w", Some("p"), Some("s1"));
    state.config_to_live_agent.insert(old.clone(), json!("a1"));
    state.move_chat_agent_key("c", "s1", "s2");
    assert!(!state.config_to_live_agent.contains_key(&old));
    assert_eq!(state.config_to_live_agent.get(&agent_reuse_key("c", "/w", Some("p"), Some("s2"))), Some(&json!("a1")));
    assert!(state.book.own_account_chats.contains("s2"));
}
