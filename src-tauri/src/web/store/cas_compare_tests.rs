use serde_json::json;

use super::cas_compare::same_json;

#[test]
fn a_whole_float_matches_the_integer_a_javascript_client_sends_back() {
    // What a Rune write stored, and what React parsed and sent back as `expected`.
    let stored = json!({ "_version": 1, "data": { "chats": { "c": { "archivedAt": 1_797_780_454_787.0 } } } });
    let expected = json!({ "_version": 1, "data": { "chats": { "c": { "archivedAt": 1_797_780_454_787_u64 } } } });
    assert_ne!(stored, expected, "serde_json equality tells them apart");
    assert!(same_json(&stored, &expected));
    assert!(same_json(&expected, &stored));
}

#[test]
fn different_values_still_differ() {
    assert!(!same_json(&json!({ "at": 5 }), &json!({ "at": 5.5 })));
    assert!(!same_json(&json!({ "at": 5 }), &json!({ "at": 6 })));
    assert!(!same_json(&json!({ "at": 5 }), &json!({ "at": "5" })));
    assert!(!same_json(&json!([1, 2]), &json!([1, 2, 3])));
    assert!(!same_json(&json!({ "a": 1 }), &json!({ "a": 1, "b": 2 })));
    assert!(!same_json(&json!({ "a": 1 }), &json!({ "b": 1 })));
    assert!(!same_json(&json!(null), &json!({})));
}

#[test]
fn large_integers_compare_exactly() {
    // 2^53 + 1 rounds to 2^53 as an f64: integers must not compare through f64.
    assert!(!same_json(&json!(9_007_199_254_740_993_u64), &json!(9_007_199_254_740_992_u64)));
    assert!(same_json(&json!(u64::MAX), &json!(u64::MAX)));
    assert!(same_json(&json!(-3), &json!(-3.0)));
}

#[test]
fn a_cas_write_expecting_the_integer_lands_on_a_record_stored_with_a_float() {
    use super::tests::{cleanup, open, tempdir_like, who};
    use super::{Precondition, StoreError, WriteOutcome};

    let cas = |expected: serde_json::Value, id: &str| Precondition {
        expected: Some(expected),
        command_id: Some(id.to_string()),
        ..Precondition::default()
    };
    let dir = tempdir_like("cas-numbers");
    let store = open(&dir.join("store.json"));
    let (rune, react) = (who("dev-rune", "t"), who("dev-react", "t"));
    let key = "shared/cas/sidebar/layout";
    let layout = |collapsed: bool, at: serde_json::Value| {
        json!({ "_version": 1, "data": { "version": 1, "chats": { "c": { "archivedAt": at } }, "sections": { "quick": { "collapsed": collapsed } } } })
    };
    let rune_wrote = layout(false, json!(1_797_780_454_787.0));
    store.write(key, rune_wrote, cas(serde_json::Value::Null, "cmd-rune"), &rune, 1).unwrap();

    // React read the record, parsed `…787.0` to the number `…787`, and sends it back.
    let react_read = layout(false, json!(1_797_780_454_787_u64));
    let folded = layout(true, json!(1_797_780_454_787_u64));
    let written = store.write(key, folded.clone(), cas(react_read, "cmd-react"), &react, 2);
    assert!(matches!(written, Ok(WriteOutcome::Shared { .. })), "{written:?}");

    // A really stale `expected` still loses.
    let stale = layout(false, json!(1_797_780_454_788_u64));
    let lost = store.write(key, layout(false, json!(1)), cas(stale, "cmd-stale"), &react, 3);
    assert!(matches!(lost, Err(StoreError::CasFailed(_))));
    cleanup(&dir);
}
