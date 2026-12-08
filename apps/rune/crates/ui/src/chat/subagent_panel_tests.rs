//! `formatTokens`, `diffStatParts` and the panel's meta line.

use serde_json::json;

use super::subagent_panel::{diff_stat_parts, format_tokens, meta, streams};

#[test]
fn tokens_read_compact() {
    assert_eq!(format_tokens(950.0), "950 tok");
    assert_eq!(format_tokens(12_500.0), "12.5k tok");
    assert_eq!(format_tokens(3_000.0), "3k tok");
    assert_eq!(format_tokens(1_200_000.0), "1.2M tok");
    assert_eq!(format_tokens(-4.0), "0 tok");
}

#[test]
fn a_diff_stat_splits_into_files_additions_and_removals() {
    assert_eq!(diff_stat_parts("3 files changed, +42 -7"), Some(("3 files changed", "42", Some("7"))));
    assert_eq!(diff_stat_parts("1 file changed, +5"), Some(("1 file changed", "5", None)));
    assert_eq!(diff_stat_parts("no changes"), None, "not the host's shape: shown raw");
}

#[test]
fn the_meta_line_names_the_agent_model_tools_and_tokens() {
    let tool = json!({ "toolCallId": "d1", "subagent": { "agent": { "name": "Codex" }, "role": "Explore", "model": "gpt-5", "usage": { "toolUses": 4, "totalTokens": 900 } } });
    let tool = tool.as_object().cloned().expect("an object");
    assert_eq!(meta(&tool, 2).as_deref(), Some("Codex · gpt-5 · 4 tools · 900 tok"), "an orchestrated run leads with its agent");
    let bare = json!({ "toolCallId": "d2", "subagent": {} }).as_object().cloned().expect("an object");
    assert_eq!(meta(&bare, 1).as_deref(), Some("1 tool"));
    assert_eq!(meta(&bare, 0), None);
}

/// Only the final message streams, and only when it is the agent's: a parent follow-up after
/// the agent's last message means that message is finished.
#[test]
fn only_a_final_agent_message_streams() {
    assert!(streams(true, 2, Some(2), 3), "the agent's message is last");
    assert!(!streams(true, 1, Some(1), 3), "a follow-up came after it");
    assert!(!streams(false, 2, Some(2), 3), "the run settled");
}
