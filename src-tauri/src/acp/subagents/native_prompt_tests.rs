use serde_json::json;

use super::*;

#[test]
fn a_prompt_joins_its_text_blocks() {
    let content = [
        json!({ "type": "text", "text": "  Read the repo " }),
        json!({ "type": "image", "data": "AAAA", "mimeType": "image/png" }),
        json!({ "type": "text", "text": "  " }),
        json!({ "type": "text", "text": "Then report." }),
    ];
    assert_eq!(
        prompt_of(&content).as_deref(),
        Some("Read the repo\n\nThen report.")
    );
    assert_eq!(prompt_of(&[json!({ "type": "text", "text": " " })]), None);
}

#[test]
fn a_long_prompt_is_cut_to_fit_the_durable_record() {
    let of = |text: String| prompt_of(&[json!({ "type": "text", "text": text })]).unwrap();
    assert_eq!(of("a".repeat(20_000)).len(), MAX_PROMPT_CHARS);
    for long in [
        "界".repeat(9_000),
        "\"".repeat(9_000),
        "\u{1}x".repeat(5_000),
    ] {
        let kept = of(long);
        assert!(!kept.is_empty());
        assert!(serde_json::to_string(&kept).unwrap().len() <= MAX_PROMPT_BYTES + 2);
    }
}

#[test]
fn only_the_claude_adapter_is_known_to_send_no_usage() {
    assert!(sends_no_usage(Some(
        "@agentclientprotocol/claude-agent-acp"
    )));
    assert!(!sends_no_usage(Some("@agentclientprotocol/codex-acp")));
    assert!(!sends_no_usage(None));
}
