//! Some agents write every member of a JSON-RPC frame and fill the unused ones
//! with `null`. The crate tells frames apart by which members are present and
//! drops such a frame, so a prompt would wait for its answer forever.

use serde_json::{Map, Value};

/// The line without a `null` `result` or `error` that says nothing.
pub(super) fn without_spare_null(line: String) -> String {
    if !has_null(&line, "\"error\"") && !has_null(&line, "\"result\"") {
        return line;
    }
    let Ok(Value::Object(mut frame)) = serde_json::from_str::<Value>(&line) else {
        return line;
    };
    if !drop_spare_null(&mut frame) {
        return line;
    }
    Value::Object(frame).to_string()
}

fn drop_spare_null(frame: &mut Map<String, Value>) -> bool {
    let before = frame.len();
    let is_call = frame.contains_key("method");
    if frame.get("error").is_some_and(Value::is_null) && (is_call || frame.contains_key("result")) {
        frame.remove("error");
    }
    // A lone `"result": null` is an answer.
    if frame.get("result").is_some_and(Value::is_null) && (is_call || frame.contains_key("error")) {
        frame.remove("result");
    }
    frame.len() != before
}

/// Whether `key` stands before a `null` anywhere in the line. Cheap, so that
/// the usual line is not parsed twice.
fn has_null(line: &str, key: &str) -> bool {
    line.match_indices(key).any(|(at, _)| {
        line[at + key.len()..]
            .trim_start()
            .strip_prefix(':')
            .is_some_and(|value| value.trim_start().starts_with("null"))
    })
}
