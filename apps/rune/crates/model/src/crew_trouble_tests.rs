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
fn an_ai_that_is_signed_in_again_is_not_told_to_be_signed_out() {
    assert_eq!(trouble(SIGNED_IN_AGAIN, None, None), Some(Trouble::SignedInAgain));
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

/// The data often names the model next to a failure that has nothing to do with it.
#[test]
fn each_text_in_the_data_is_read_by_itself() {
    let other = [
        json!({"model": "opus", "message": "File not found"}),
        json!({"error": {"model": "opus", "errors": ["No longer connected"]}}),
        json!({"details": r#"{"model":"opus","message":"File not found"}"#}),
        json!({"type": "not_found_error", "message": "file: a-model.txt", "retry": 2}),
    ];
    for data in other {
        let got = trouble("Internal error", Some(-32603.0), Some(&data));
        assert_eq!(got, None, "{data}");
    }
    let gone = [
        json!("The model opus-0 does not exist"),
        json!({"model": "opus-0", "errors": [{"message": "Unknown model"}]}),
        json!({"details": r#"{"error":{"type":"not_found_error","message":"model: opus-0"}}"#}),
        json!({"error": {"type": "not_found_error", "message": "model: opus-0"}}),
    ];
    for data in gone {
        let got = trouble("Internal error", Some(-32603.0), Some(&data));
        assert_eq!(got, Some(Trouble::ModelGone), "{data}");
    }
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

/// The texts that the host's code and its tests hold for a plan that is used up.
#[test]
fn a_plan_that_is_used_up_is_told_apart() {
    let used_up = [
        "Internal error: You've hit your session limit · resets 8:20pm",
        "Internal error: You've hit your 5-hour limit · resets 4am (Europe/Berlin)",
        "session limit reached",
        "The provider's session limit was reached. Wait for it to reset, then try again.",
        "Internal error: usage limit",
        "You have reached your usage limit for this period",
        "You exceeded your current quota, please check your plan",
        "You've hit your usage limit",
        "Codex reached its usage limit",
        "Antigravity reached its usage limit",
        "Usage Limit Reached\n\nYou have reached your current quota for this period.",
    ];
    for raw in used_up {
        assert_eq!(trouble(raw, None, None), Some(Trouble::Limit), "{raw}");
    }
    let data = [
        json!({"errorKind": "quota_exhausted"}),
        json!({"errorKind": "rate_limited"}),
        json!({"codexErrorInfo": "usageLimitExceeded"}),
        json!({"codexErrorInfo": "rateLimitExceeded"}),
        json!({"error": {"title": "You've hit your usage limit"}}),
    ];
    for data in data {
        let got = trouble("Internal error", Some(-32603.0), Some(&data));
        assert_eq!(got, Some(Trouble::Limit), "{data}");
    }
}

/// The host's sentence about a usage limit also stands before a failure that is about speed or
/// money, with the AI's own words after it.
#[test]
fn the_hosts_sentence_alone_does_not_prove_a_limit() {
    let own = |own: &str| describe_provider_failure(Some("provider_quota_exceeded"), own).expect("a known code");
    for words in ["", "429 Too many requests", "insufficient credit"] {
        assert_eq!(trouble(&own(words), None, None), None, "{words}");
    }
    let raw = own("Internal error: usage limit");
    assert_eq!(trouble(&raw, None, None), Some(Trouble::Limit));
}
