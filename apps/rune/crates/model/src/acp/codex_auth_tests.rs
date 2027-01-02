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
fn an_account_row_gives_its_login_state() {
    assert_eq!(codex_auth::auth_state(Some(&json!({ "signedIn": false }))), Some(AuthState::SignedOut));
    assert_eq!(codex_auth::auth_state(Some(&json!({ "signedIn": null }))), Some(AuthState::Unavailable));
}

#[test]
fn a_codex_package_arg_matches() {
    assert!(codex_auth::is_codex_config(&json!({ "id": "acp-registry:codex-acp" })));
    assert!(codex_auth::is_codex_config(&json!({ "args": ["@agentclientprotocol/codex-acp@1"] })));
    assert!(!codex_auth::is_codex_config(&json!({ "args": ["/opt/not-codex-acp/bin"] })));
}
