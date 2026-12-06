use serde_json::json;

use super::*;

#[test]
fn reply_text_is_capped_on_a_char_boundary_with_a_marker() {
    assert_eq!(cap("42"), "42");
    let exact = "x".repeat(MAX_DEBUG_RESULT);
    assert_eq!(cap(&exact), exact);

    let long = cap(&"x".repeat(MAX_DEBUG_RESULT + 10));
    assert_eq!(
        long,
        format!("{}\n… (output truncated)", "x".repeat(MAX_DEBUG_RESULT))
    );

    // 65536 is not a multiple of the euro sign's 3 bytes: the cut steps back.
    let euros = cap(&"€".repeat(MAX_DEBUG_RESULT));
    assert_eq!(
        euros,
        format!("{}\n… (output truncated)", "€".repeat(21_845))
    );
}

#[test]
fn primitive_results_print_like_the_console() {
    assert_eq!(describe(&json!({ "type": "undefined" })), "undefined");
    assert_eq!(describe(&json!({ "type": "number", "value": 42 })), "42");
    assert_eq!(describe(&json!({ "type": "string", "value": "hi" })), "hi");
    assert_eq!(
        describe(&json!({ "type": "boolean", "value": true })),
        "true"
    );
    assert_eq!(
        describe(&json!({ "type": "object", "subtype": "null", "value": null })),
        "null"
    );
    assert_eq!(
        describe(&json!({ "type": "number", "unserializableValue": "NaN" })),
        "NaN"
    );
    assert_eq!(
        describe(&json!({ "type": "bigint", "unserializableValue": "12n" })),
        "12n"
    );
}

#[test]
fn exceptions_report_their_first_line() {
    let thrown = json!({
        "text": "Uncaught",
        "exception": { "description": "ReferenceError: myApp is not defined\n    at <anonymous>:1:1" }
    });
    assert_eq!(
        exception_text(&thrown),
        "ReferenceError: myApp is not defined"
    );
    assert_eq!(exception_text(&json!({ "text": "Uncaught" })), "Uncaught");
    assert_eq!(exception_text(&json!({})), "evaluation failed");
}
