use serde_json::json;

use super::codex_auth::{self, Action, AuthState};

#[test]
fn the_first_sample_records_and_a_logout_restarts_a_live_agent() {
    assert_eq!(
        codex_auth::decision(None, AuthState::SignedIn, false, true, false),
        (Some(AuthState::SignedIn), Action::None)
    );
    assert_eq!(
        codex_auth::decision(Some(AuthState::SignedIn), AuthState::SignedOut, false, true, false),
        (Some(AuthState::SignedOut), Action::Logout)
    );
    assert_eq!(
        codex_auth::decision(Some(AuthState::SignedOut), AuthState::SignedIn, false, true, true),
        (Some(AuthState::SignedIn), Action::Login)
    );
    assert_eq!(
        codex_auth::decision(Some(AuthState::SignedOut), AuthState::SignedIn, false, true, false),
        (Some(AuthState::SignedIn), Action::None)
    );
    assert_eq!(
        codex_auth::decision(Some(AuthState::SignedIn), AuthState::Unavailable, false, true, false),
        (Some(AuthState::SignedIn), Action::None)
    );
}

#[test]
fn a_codex_package_arg_matches_and_an_absolute_home_is_skipped() {
    assert!(codex_auth::is_codex_config(&json!({ "id": "acp-registry:codex-acp" })));
    assert!(codex_auth::is_codex_config(&json!({ "args": ["@agentclientprotocol/codex-acp@1"] })));
    assert!(!codex_auth::is_codex_config(&json!({ "args": ["/opt/not-codex-acp/bin"] })));
    assert!(codex_auth::absolute_home(Some("/home/me/.codex")));
    assert!(!codex_auth::absolute_home(Some("~/.codex")));
}

#[test]
fn live_agents_group_by_the_project_account() {
    let snapshot = json!({
        "accounts": [{ "id": "work", "signedIn": false }],
        "defaultAccountId": "default",
        "projectAccounts": { "p-a": "work" }
    });
    let live = vec![("acp-registry:codex-acp\u{0}/work\u{0}project\u{0}p-a".into(), "agent-1".into())];
    let sessions = vec![("chat-1".into(), "agent-1".into())];
    let groups = codex_auth::groups(&live, &sessions, &snapshot, |_| true, |_| None);
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].0, "work");
    assert_eq!(groups[0].1.session_ids, vec!["chat-1".to_owned()]);
    assert_eq!(codex_auth::auth_state(Some(&snapshot["accounts"][0])), Some(AuthState::SignedOut));
}
