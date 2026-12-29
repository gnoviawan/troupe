//! `isAuthRetriableSessionError` on error texts. The expected values are what
//! the TypeScript classifier answered for each text (`classifySetupError`).

use super::auth_retry::is_auth_retriable;
use super::host_error::HostError;

const CASES: &[(&str, bool)] = &[
    ("ACP_AUTH_REQUIRED: sign in", true),
    ("ACP_AUTH_REQUIRED", true),
    ("ACP_CLAUDE_ACCOUNT_SIGNED_OUT: x", true),
    ("ACP_CODEX_ACCOUNT_SIGNED_OUT: x", true),
    ("ACP_ANTIGRAVITY_ACCOUNT_SIGNED_OUT: x", true),
    ("ACP_CLAUDE_ACCOUNT_SIGNED_OUT", false),
    ("ACP_AGENT_UNAVAILABLE: auth", false),
    ("ACP_INVALID_AGENT_CONFIG: login", false),
    ("spawn auth fail", false),
    ("spawn\nauth fail", true),
    ("ENOENT auth", false),
    ("command not found: login", false),
    ("failed to spawn: auth", false),
    ("auth: broken pipe", false),
    ("epipe auth", false),
    ("pipeline auth", true),
    ("pipe_x auth", true),
    ("connection timed out: auth", false),
    ("connection\ntimed out: auth", true),
    ("Transport closed: auth", false),
    ("agent thread dropped login", false),
    ("stream error: auth", false),
    ("disconnected auth", false),
    ("Unauthorized", true),
    ("unauthorised", true),
    ("Please Sign-In", true),
    ("sign in", true),
    ("signin", true),
    ("sign\tin", true),
    ("sign  in", false),
    ("API key missing", true),
    ("api-key", true),
    ("apikey", true),
    ("Not logged in", true),
    ("Logged out", true),
    ("HTTP 401", true),
    ("x401", false),
    ("401x", false),
    ("4012", false),
    ("_401", false),
    ("code 403!", true),
    ("Forbidden", true),
    ("credentials expired", true),
    ("Login required", true),
    ("timed out", false),
    ("rate limited", false),
    ("something else", false),
    ("", false),
    ("AUTHENTICATION", true),
    ("Ünauthorized", true),
];

/// `/ws` errors: the code, the message without the desktop tag, and what
/// `isAuthRetriableSessionError` answers for an `AcpTransportError` of them.
const CODED: [(&str, &str, bool); 13] = [
    ("agent_auth_required", "nope", true),
    (
        "claude_account_signed_out",
        "Sign in to the Claude account first",
        true,
    ),
    ("codex_account_signed_out", "gone", true),
    ("antigravity_account_signed_out", "gone", true),
    ("agent_unavailable", "login binary missing", false),
    ("invalid_agent_config", "bad auth config", false),
    ("provider_quota_exceeded", "login quota exceeded", false),
    ("provider_session_limit", "auth limit", false),
    ("provider_request_rejected", "401 rejected", false),
    ("ACP_MULTI_AUTH", "pick a method to sign in", false),
    ("not_implemented", "not logged in", true),
    ("not_implemented", "boom", false),
    ("not_found", "unknown agent: a", false),
];

#[test]
fn auth_retriable_errors_match_the_typescript_classifier() {
    let wrong: Vec<&(&str, bool)> = CASES
        .iter()
        .filter(|(message, want)| {
            is_auth_retriable(&HostError::new((*message).into(), None)) != *want
        })
        .collect();
    assert!(wrong.is_empty(), "misclassified: {wrong:?}");
    let wrong: Vec<&(&str, &str, bool)> = CODED
        .iter()
        .filter(|(code, message, want)| {
            let error = HostError::new((*message).into(), Some((*code).into()));
            is_auth_retriable(&error) != *want
        })
        .collect();
    assert!(wrong.is_empty(), "misclassified with a code: {wrong:?}");
}

struct Counter(u32);

impl crate::Ids for Counter {
    fn next_id(&mut self) -> String {
        self.0 += 1;
        format!("id{}", self.0)
    }
}

fn start_queued_prompt_auth_retry() -> (super::State, Counter, super::Effect) {
    use serde_json::json;

    use super::prompt::{DispatchOutcome, PromptSettled};
    use super::{Effect, Env, Event, State, step};

    let mut value = serde_json::to_value(State::default()).expect("default state");
    value["agents"] = json!({
        "agent-1": {
            "id": "agent-1",
            "authMethods": [{ "id": "oauth", "name": "OAuth" }]
        }
    });
    value["sessions"] = json!({
        "s1": {
            "id": "s1",
            "agentId": "agent-1",
            "status": "active",
            "title": null,
            "activeTurn": false,
            "openTurnId": null,
            "lastError": null
        }
    });
    value["sessionIndex"] = json!([{ "id": "s1", "agentId": "agent-1" }]);
    value["promptQueues"] = json!({
        "s1": [{ "id": "q1", "blocks": [{ "type": "text", "text": "queued" }] }]
    });
    let mut state: State = serde_json::from_value(value).expect("fixture state");
    let mut ids = Counter(0);
    let mut env = Env {
        now: 1_000.0,
        ids: &mut ids,
        server_history: true,
    };

    let mut dispatch_fx = Vec::new();
    state.flush_next_queued_prompt("s1", &mut env, &mut dispatch_fx);
    let turn_id = dispatch_fx
        .iter()
        .find_map(|effect| match effect {
            Effect::DispatchPrompt { turn_id, .. } => Some(turn_id.clone()),
            _ => None,
        })
        .expect("queued prompt dispatched");

    let fail_fx = step(
        &mut state,
        Event::PromptSettled(PromptSettled {
            session_id: "s1".into(),
            turn_id,
            outcome: DispatchOutcome::Failed {
                message: "ACP_AUTH_REQUIRED: sign in".into(),
                agent_dead: false,
                code: None,
            },
        }),
        &mut env,
    );
    assert!(
        !fail_fx
            .iter()
            .any(|effect| matches!(effect, Effect::Toast { .. })),
        "toast must wait until sign-in ends: {fail_fx:?}"
    );
    let auth_effect = fail_fx
        .into_iter()
        .find(|effect| matches!(effect, Effect::Authenticate { .. }))
        .expect("sign-in started");
    (state, ids, auth_effect)
}

fn has_queued_auth_toast(effects: &[super::Effect]) -> bool {
    effects.iter().any(|effect| {
        matches!(
            effect,
            super::Effect::Toast {
                level,
                message,
                detail: None,
            } if level == "error"
                && message == "Failed to send queued message: Error: ACP_AUTH_REQUIRED: sign in"
        )
    })
}

#[test]
fn queued_prompt_auth_failure_defers_toast_until_sign_in_succeeds() {
    use serde_json::json;

    use super::{Env, Event, step};

    let (mut state, mut ids, auth_effect) = start_queued_prompt_auth_retry();
    let mut env = Env {
        now: 1_000.0,
        ids: &mut ids,
        server_history: true,
    };

    let settle_fx = step(
        &mut state,
        Event::AgentCommandDone(auth_effect, json!({})),
        &mut env,
    );
    assert!(
        has_queued_auth_toast(&settle_fx),
        "toast must be emitted when sign-in succeeds: {settle_fx:?}"
    );
}

#[test]
fn queued_prompt_auth_failure_defers_toast_until_sign_in_fails() {
    use super::{Env, Event, step};

    let (mut state, mut ids, auth_effect) = start_queued_prompt_auth_retry();
    let mut env = Env {
        now: 1_000.0,
        ids: &mut ids,
        server_history: true,
    };

    let settle_fx = step(
        &mut state,
        Event::AgentCommandFailed(auth_effect, "sign-in cancelled".into(), None),
        &mut env,
    );
    assert!(
        has_queued_auth_toast(&settle_fx),
        "toast must be emitted when sign-in fails: {settle_fx:?}"
    );
}
