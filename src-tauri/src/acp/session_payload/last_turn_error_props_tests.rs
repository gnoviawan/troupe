//! Properties for the last turn's error banner (#3012, P1.3w), from 3ebfea47a (#1327): a
//! failed chat that is reopened shows the failure again, but only while it is still the
//! chat's current state, so a later prompt or agent switch clears it.
//!
//! A session log is generated as records of turn-boundary types (`user_prompt`,
//! `prompt_complete`, `agent_switch`) mixed with others, the terminators carrying stop reasons
//! and `error` fields of right and wrong JSON types (`null` and the `i64` extremes included).
//! The oracle is the documented rule: the newest boundary decides; only a `prompt_complete` whose `stopReason` is `error`, `timeout`
//! or `crashed` reports a failure, with the `error` object's string `message`, integer `code`
//! and string `providerCode` when present.

use proptest::prelude::*;
use proptest::sample::select;
use serde_json::{json, Map, Value};

use super::{last_turn_error, LastTurnError, PersistedEventRecord};

const OTHER_TYPES: [&str; 5] = [
    "agent_message_chunk",
    "tool_call",
    "tool_call_update",
    "plan",
    "session_info",
];
const FAILED: [&str; 3] = ["error", "timeout", "crashed"];

fn stop_reason() -> impl Strategy<Value = Option<Value>> {
    prop_oneof![
        4 => select(&FAILED[..]).prop_map(|s| Some(json!(s))),
        3 => select(&["end_turn", "cancelled", "interrupted", "max_tokens", "Error"][..]).prop_map(|s| Some(json!(s))),
        1 => Just(Some(json!(7))),
        1 => Just(None),
    ]
}

/// A field of the `error` object: absent, the expected type, or a wrong one.
fn field(right: Vec<Value>, wrong: Vec<Value>) -> impl Strategy<Value = Option<Value>> {
    prop_oneof![
        1 => Just(None),
        3 => select(right).prop_map(Some),
        1 => select(wrong).prop_map(Some),
    ]
}

fn error() -> impl Strategy<Value = Option<Value>> {
    let object = (
        field(
            vec![json!("model overloaded"), json!("")],
            vec![json!(5), json!(["x"]), Value::Null],
        ),
        field(
            vec![
                json!(-32603),
                json!(429),
                json!(0),
                json!(i64::MAX),
                json!(i64::MIN),
                json!(1_i64 << 40),
            ],
            vec![json!("429"), json!(3.5), json!(u64::MAX), Value::Null],
        ),
        field(
            vec![json!("rate_limit_error")],
            vec![json!(true), Value::Null],
        ),
    )
        .prop_map(|(message, code, provider)| {
            let mut map = Map::new();
            for (key, value) in [
                ("message", message),
                ("code", code),
                ("providerCode", provider),
            ] {
                if let Some(value) = value {
                    map.insert(key.into(), value);
                }
            }
            Some(Value::Object(map))
        });
    prop_oneof![1 => Just(None), 4 => object, 1 => Just(Some(json!("a plain string")))]
}

fn record() -> impl Strategy<Value = (String, Value)> {
    prop_oneof![
        3 => (stop_reason(), error()).prop_map(|(stop, error)| {
            let mut payload = Map::new();
            if let Some(stop) = stop {
                payload.insert("stopReason".into(), stop);
            }
            if let Some(error) = error {
                payload.insert("error".into(), error);
            }
            ("prompt_complete".to_owned(), Value::Object(payload))
        }),
        2 => Just(("user_prompt".to_owned(), json!({ "turnId": "t" }))),
        1 => Just(("agent_switch".to_owned(), json!({}))),
        3 => select(&OTHER_TYPES[..]).prop_map(|t| (t.to_owned(), json!({ "stopReason": "error" }))),
    ]
}

/// The documented rule, on the generated parts.
fn expected(log: &[(String, Value)]) -> Option<LastTurnError> {
    let (kind, payload) = log.iter().rev().find(|(kind, _)| {
        matches!(
            kind.as_str(),
            "user_prompt" | "prompt_complete" | "agent_switch"
        )
    })?;
    if kind != "prompt_complete" {
        return None;
    }
    let stop = payload
        .get("stopReason")
        .and_then(Value::as_str)
        .filter(|s| FAILED.contains(s))?;
    let error = payload.get("error").filter(|e| e.is_object());
    let string = |key: &str| {
        error
            .and_then(|e| e.get(key))
            .and_then(Value::as_str)
            .map(str::to_owned)
    };
    Some(LastTurnError {
        stop_reason: stop.to_owned(),
        message: string("message"),
        code: error.and_then(|e| e.get("code")).and_then(Value::as_i64),
        provider_code: string("providerCode"),
        times: None,
        opencode: None,
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn the_newest_turn_boundary_decides_the_error_banner(log in proptest::collection::vec(record(), 0..12)) {
        let records: Vec<PersistedEventRecord> = log
            .iter()
            .enumerate()
            .map(|(i, (kind, payload))| PersistedEventRecord {
                schema_version: 1,
                session_id: "s".into(),
                seq: i as u64 + 1,
                type_: kind.clone(),
                recorded_at: 0,
                payload: payload.clone(),
            })
            .collect();
        prop_assert_eq!(last_turn_error(&records), expected(&log), "{:?}", log);
    }

    /// A prompt or an agent switch after a failure clears the banner, whatever follows that is
    /// not a boundary.
    #[test]
    fn a_later_prompt_or_switch_clears_a_failure(
        stop in select(&FAILED[..]),
        later in select(&["user_prompt", "agent_switch"][..]),
        tail in proptest::collection::vec(select(&OTHER_TYPES[..]), 0..4),
    ) {
        let mut kinds = vec![("prompt_complete", json!({ "stopReason": stop }))];
        kinds.push((later, json!({})));
        kinds.extend(tail.into_iter().map(|t| (t, json!({ "stopReason": "error" }))));
        let records: Vec<PersistedEventRecord> = kinds
            .into_iter()
            .enumerate()
            .map(|(i, (kind, payload))| PersistedEventRecord {
                schema_version: 1,
                session_id: "s".into(),
                seq: i as u64 + 1,
                type_: kind.to_owned(),
                recorded_at: 0,
                payload,
            })
            .collect();
        prop_assert_eq!(last_turn_error(&records), None);
    }
}
