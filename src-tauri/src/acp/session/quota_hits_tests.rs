use agent_client_protocol::v1::schema::{
    ContentBlock, ContentChunk, SessionUpdate, StopReason, TextContent, ToolCall, ToolCallUpdate,
    ToolCallUpdateFields,
};

use super::{AntigravityTurnFailure, QuotaHits};
use crate::acp::events::AcpErrorDetail;

const LIMIT: &str = "Usage Limit Reached\n\nYou have reached your current quota for this period. Your limit will reset in 1 hour.";
const CLI_LIMIT: &str = "\n⚠ You have exhausted your quota on this model.\n";

fn content(text: &str) -> ContentChunk {
    ContentChunk::new(ContentBlock::Text(TextContent::new(text)))
}

fn chunk(text: &str) -> SessionUpdate {
    SessionUpdate::AgentMessageChunk(content(text))
}

fn watching() -> QuotaHits {
    let mut hits = QuotaHits::default();
    hits.enable();
    hits
}

fn ended(hits: &mut QuotaHits) -> Option<AntigravityTurnFailure> {
    hits.take("s1", StopReason::EndTurn, false)
}

#[test]
fn a_disabled_agent_never_marks_a_session() {
    let mut hits = QuotaHits::default();
    assert!(hits.note("s1", &chunk(LIMIT)).is_none());
    assert_eq!(ended(&mut hits), None);
}

#[test]
fn the_limit_message_marks_its_session_until_taken() {
    let mut hits = watching();
    assert!(hits.note("s1", &chunk("Working on it.")).is_none());
    assert_eq!(hits.note("s1", &chunk(LIMIT)), Some("its usage limit"));
    assert!(hits.take("s2", StopReason::EndTurn, false).is_none());
    let Some(AntigravityTurnFailure::Quota(hit)) = ended(&mut hits) else {
        panic!("marked");
    };
    assert!(hit.reset_at.is_some());
    assert!(ended(&mut hits).is_none());
}

#[test]
fn a_new_turn_clears_an_old_mark() {
    let mut hits = watching();
    assert!(hits.note("s1", &chunk(LIMIT)).is_some());
    hits.clear("s1");
    assert!(ended(&mut hits).is_none());
}

#[test]
fn a_user_or_thought_chunk_is_not_the_limit_message() {
    let mut hits = watching();
    assert!(hits
        .note("s1", &SessionUpdate::UserMessageChunk(content(LIMIT)))
        .is_none());
    assert!(hits
        .note("s1", &SessionUpdate::AgentThoughtChunk(content(LIMIT)))
        .is_none());
}

#[test]
fn later_output_clears_the_mark() {
    let mut hits = watching();
    for later in [
        chunk("Here is the answer."),
        SessionUpdate::AgentThoughtChunk(content("Let me think.")),
        SessionUpdate::ToolCall(ToolCall::new("t1".to_string(), "Read")),
    ] {
        hits.note("s1", &chunk(CLI_LIMIT));
        hits.note("s1", &later);
        assert_eq!(ended(&mut hits), None, "{later:?}");
    }
}

#[test]
fn state_updates_and_blank_text_keep_the_mark() {
    let mut hits = watching();
    hits.note("s1", &chunk(CLI_LIMIT));
    let usage: SessionUpdate = serde_json::from_value(
        serde_json::json!({ "sessionUpdate": "usage_update", "used": 1, "size": 10 }),
    )
    .unwrap();
    hits.note("s1", &usage);
    hits.note("s1", &chunk("\n"));
    hits.note(
        "s1",
        &SessionUpdate::ToolCallUpdate(ToolCallUpdate::new(
            "t0".to_string(),
            ToolCallUpdateFields::new(),
        )),
    );
    hits.note("s2", &chunk("Another chat."));
    assert!(ended(&mut hits).is_some());
}

#[test]
fn only_a_normal_end_without_a_cancel_counts() {
    let mut hits = watching();
    for (stop, cancelled) in [
        (StopReason::Cancelled, false),
        (StopReason::MaxTokens, false),
        (StopReason::EndTurn, true),
    ] {
        hits.note("s1", &chunk(CLI_LIMIT));
        assert_eq!(hits.take("s1", stop, cancelled), None);
        assert_eq!(ended(&mut hits), None, "the mark is gone");
    }
}

#[test]
fn an_expired_login_is_the_auth_required_rpc_error() {
    let mut hits = watching();
    hits.note(
        "s1",
        &chunk("\n⚠ Authentication expired. Please log back in.\n"),
    );
    let detail = AcpErrorDetail::antigravity_turn_failure(ended(&mut hits).unwrap(), None, 0);
    assert_eq!(
        detail,
        AcpErrorDetail::from(agent_client_protocol::Error::auth_required())
    );
    assert_eq!(detail.code, Some(-32000));
    assert_eq!(
        crate::acp::provider_errors::tag_provider_error(&detail),
        "Authentication required"
    );
}

#[test]
fn another_failure_is_a_masked_generic_error() {
    let mut hits = watching();
    let text = format!(
        "\n⚠ agent executor error: denied for Bearer abcdefgh12345678 {}\n",
        "x ".repeat(2_000)
    );
    hits.note("s1", &chunk(&text));
    let detail = AcpErrorDetail::antigravity_turn_failure(ended(&mut hits).unwrap(), None, 0);
    assert_eq!(detail.code, Some(-32603));
    assert_eq!(detail.data, None);
    assert!(detail.message.starts_with("agent executor error: denied"));
    assert!(!detail.message.contains("abcdefgh12345678"));
    assert_eq!(detail.message.chars().count(), 1_000);
}
