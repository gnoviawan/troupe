use serde_json::json;

use super::lists;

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
