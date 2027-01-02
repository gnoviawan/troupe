use super::*;
use crate::web::ws::protocol_fixture_tests::assert_refusal;

#[test]
fn a_continued_chat_names_its_next_session() {
    let reply = continued_reply(
        "r".into(),
        "sess-next".into(),
        "acp-registry:codex-acp".into(),
    );
    assert!(reply.ok);
    assert_eq!(
        reply.payload,
        Some(json!({ "continuedIn": {
            "newSessionId": "sess-next", "configId": "acp-registry:codex-acp"
        } }))
    );
}

#[test]
fn a_tagged_refusal_keeps_its_tag_as_the_code() {
    let reply = acp_err_to_reply(
        "r".into(),
        "ACP_MODEL_PROVIDER_MISMATCH: This chat uses model provider \"mock\" and cannot continue on \"openai\". Continue it on \"mock\", or start a new session.".into(),
    );
    assert_refusal("resume_session.model_provider_mismatch", &reply);
    let busy = acp_err_to_reply("r".into(), "ACP_THREAD_ACTIVE_WRITER: busy".into());
    assert_eq!(busy.err.expect("error").code, "ACP_THREAD_ACTIVE_WRITER");
    assert!(reopen_refusal("r", "something else").is_none());
}

#[test]
fn only_a_client_that_asks_is_continued() {
    assert!(may_continue(&json!({ "continueIfMissing": true })));
    assert!(!may_continue(&json!({})));
    assert!(!may_continue(&json!({ "continueIfMissing": "true" })));
}

#[tokio::test]
async fn a_malformed_or_unknown_fork_is_refused() {
    let acp = Arc::new(AcpManager::new(vec![]));
    let relay = Arc::new(WsRelaySink::new());
    let registry = Arc::new(ProjectRegistry::new());
    let code = |reply: WsReply| reply.err.expect("error").code;
    let bad = handle_fork_session("r".into(), &json!({}), &acp, &relay, &registry).await;
    assert_eq!(code(bad), "unsupported");
    let payload = json!({ "agentId": "a", "sessionId": "s" });
    let none = handle_fork_session("r".into(), &payload, &acp, &relay, &registry).await;
    assert_eq!(code(none), "unsupported");
    let bad =
        handle_reopen_or_continue("r".into(), "resume_session", &json!({}), &acp, &relay).await;
    assert_eq!(code(bad), "unsupported");
}
