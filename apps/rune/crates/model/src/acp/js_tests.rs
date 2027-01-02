use serde_json::json;

use super::js;

#[test]
fn serialized_length_counts_numbers_as_javascript_prints_them() {
    // JSON.stringify([1, 2.5, 'a"b', { k: null }]) is `[1,2.5,"a\"b",{"k":null}]`.
    let value = json!([1.0, 2.5, "a\"b", { "k": null }]);
    assert_eq!(js::serialized_len(Some(&value)), 25);
    assert_eq!(js::serialized_len(None), 0);
}

#[test]
fn lengths_and_cuts_count_utf16_units() {
    assert_eq!(js::len("a😀"), 3);
    assert_eq!(js::head("a😀b", 3), "a😀");
    assert_eq!(js::head("a😀b", 2), "a");
}

#[test]
fn truthiness_follows_javascript() {
    for falsy in [json!(null), json!(false), json!(0), json!(0.0), json!("")] {
        assert!(!js::truthy(&falsy), "{falsy} is falsy");
    }
    for truthy in [json!(true), json!(1), json!("x"), json!([]), json!({})] {
        assert!(js::truthy(&truthy), "{truthy} is truthy");
    }
}

fn built_len(text: &str) -> usize {
    js::len(&serde_json::to_string(text).expect("a string serializes"))
}

#[test]
fn every_ascii_character_counts_as_it_serializes() {
    for ch in (0u8..=127).map(char::from).chain(['é', '€', '\u{2028}', '\u{ffff}', '😀', char::MAX]) {
        let text = ch.to_string();
        assert_eq!(js::serialized_len(Some(&json!(text))), built_len(&text), "{ch:?}");
    }
}

proptest::proptest! {
    #[test]
    fn serialized_length_matches_the_built_json(
        entries in proptest::collection::vec((proptest::prelude::any::<String>(), "[\\x00-\\x7f\"\\\\é€😀]{0,40}"), 0..8)
    ) {
        let map: serde_json::Map<String, serde_json::Value> =
            entries.into_iter().map(|(key, value)| (key, json!([value]))).collect();
        let value = serde_json::Value::Object(map);
        proptest::prop_assert_eq!(js::serialized_len(Some(&value)), js::len(&value.to_string()));
    }
}
