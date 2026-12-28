use serde_json::json;

use super::*;

#[test]
fn a_teammate_who_is_not_signed_in_is_told_from_one_who_failed() {
    let signed_out = [
        "Authentication required",
        "Please run /login",
        "Error: 401 Unauthorized",
        "Invalid API key",
        "ACP_CODEX_ACCOUNT_SIGNED_OUT: x",
        crate::chat_activity::CODEX_SIGNED_OUT,
    ];
    for raw in signed_out {
        assert_eq!(trouble(raw, None, None), Some(Trouble::SignedOut), "{raw}");
    }
    assert_eq!(
        trouble("Internal error", Some(-32000.0), None),
        Some(Trouble::SignedOut)
    );
}

#[test]
fn a_model_that_is_gone_is_told_apart() {
    let gone = [
        "The model `gpt-9` does not exist or you do not have access to it.",
        "There's an issue with the selected model (opus-0). It may not exist or you may not have access to it.",
        "ProviderModelNotFoundError: studio/small",
        "The 'gpt-9' model is not supported when using Codex with a ChatGPT account.",
    ];
    for raw in gone {
        assert_eq!(trouble(raw, None, None), Some(Trouble::ModelGone), "{raw}");
    }
    let data = json!({"details": "404 not_found_error: model: opus-0"});
    assert_eq!(
        trouble("Internal error", Some(-32603.0), Some(&data)),
        Some(Trouble::ModelGone),
        "the data says it"
    );
}

#[test]
fn anything_else_may_work_at_the_next_try() {
    let other = [
        "Error: agent crashed",
        "Resume failed: AcpTransportError: Resource not found",
        "429 Too many requests",
        "Stream closed: NGHTTP2_INTERNAL_ERROR",
        "npm error 404 @modelcontextprotocol/server-files is not found",
        "Method not found: session/set_model",
        "The model is overloaded",
        "Images are not supported by this model",
    ];
    for raw in other {
        assert_eq!(trouble(raw, None, None), None, "{raw}");
    }
}
