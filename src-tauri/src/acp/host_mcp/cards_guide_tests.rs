use serde_json::json;

use super::{read_guide, turned_on};

#[test]
fn the_index_answers_without_a_topic_and_names_each() {
    let index = read_guide(None).expect("the index");
    for topic in ["tool", "report", "functions", "data"] {
        assert!(index.contains(&format!("- `{topic}`:")), "{topic}");
        assert_ne!(read_guide(Some(topic)).expect(topic), index);
    }
    assert!(read_guide(Some("charts")).expect_err("no such topic").contains("topics: tool"));
}

#[test]
fn cards_are_off_until_the_setting_is_on() {
    assert!(!turned_on(&json!({ "_version": 1, "data": {} })));
    assert!(!turned_on(&json!({ "_version": 1, "data": { "openUiCards": false } })));
    assert!(turned_on(&json!({ "_version": 1, "data": { "openUiCards": true } })));
}
