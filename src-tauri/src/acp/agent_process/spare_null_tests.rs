use serde_json::{json, Value};

use super::spare_null::without_spare_null;

fn cleaned(line: &str) -> Value {
    serde_json::from_str(&without_spare_null(line.to_string())).expect("json")
}

#[test]
fn a_result_beside_a_null_error_stays_an_answer() {
    assert_eq!(
        cleaned(r#"{"jsonrpc":"2.0","id":"x","result":{"stopReason":"end_turn"},"error" : null}"#),
        json!({"jsonrpc": "2.0", "id": "x", "result": {"stopReason": "end_turn"}})
    );
    assert_eq!(
        cleaned(r#"{"jsonrpc":"2.0","id":"x","result":null,"error":null}"#),
        json!({"jsonrpc": "2.0", "id": "x", "result": null})
    );
}

#[test]
fn an_error_beside_a_null_result_stays_an_error() {
    assert_eq!(
        cleaned(
            r#"{"jsonrpc":"2.0","id":"x","result":null,"error":{"code":-32603,"message":"no"}}"#
        ),
        json!({"jsonrpc": "2.0", "id": "x", "error": {"code": -32603, "message": "no"}})
    );
}

#[test]
fn an_update_with_null_result_and_error_stays_an_update() {
    assert_eq!(
        cleaned(
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"error":null},"result":null,"error":null}"#
        ),
        json!({"jsonrpc": "2.0", "method": "session/update", "params": {"error": null}})
    );
}

#[test]
fn every_other_line_passes_untouched() {
    for line in [
        r#"{"jsonrpc":"2.0", "id":"x", "result":null}"#,
        r#"{"jsonrpc":"2.0", "id":"x", "result":{"error":null}}"#,
        r#"{"jsonrpc":"2.0", "id":"x", "error":null}"#,
        r#"{"jsonrpc":"2.0", "method":"session/update", "params":{"text":"\"error\":null"}}"#,
        r#"not json, "error":null"#,
    ] {
        assert_eq!(without_spare_null(line.to_string()), line);
    }
}
