#![allow(clippy::expect_used)]
use serde_json::json;

use super::{is_on_in, lists};
use crate::acp::config::AgentConfig;

#[test]
fn v2_is_on_only_for_the_agents_the_user_picked() {
    let picked = json!(["codex-acp"]);
    assert!(lists(&picked, "codex-acp"));
    assert!(!lists(&picked, "claude-acp"));
    for broken in [
        json!(null),
        json!(true),
        json!("codex-acp"),
        json!({ "codex-acp": true }),
    ] {
        assert!(!lists(&broken, "codex-acp"), "{broken}");
    }
}

/// The adapter of Cursor and Grok Build reads and writes v1.
#[test]
fn an_agent_with_an_adapter_of_its_own_stays_on_v1() {
    let picked = json!(["acp-registry:cursor", "acp-registry:codex-acp"]);
    let config = |id: &str| -> AgentConfig {
        serde_json::from_value(
            json!({ "configId": id, "name": "a", "command": "a", "args": [], "env": {} }),
        )
        .expect("a config")
    };
    assert!(is_on_in(&picked, &config("acp-registry:codex-acp")));
    assert!(!is_on_in(&picked, &config("acp-registry:cursor")));
    assert!(!is_on_in(&picked, &config("acp-registry:claude-acp")));
}
