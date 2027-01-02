use serde_json::{Value, json};

use super::{is_on, with};

#[test]
fn one_agent_goes_on_and_off_and_the_others_stay() {
    let on = with(&Value::Null, "a", true);
    assert_eq!(on, json!(["a"]));
    let both = with(&on, "b", true);
    assert_eq!(both, json!(["a", "b"]));
    assert_eq!(with(&both, "b", true), both);
    assert_eq!(with(&both, "a", false), json!(["b"]));
    assert!(is_on(&both, "b"));
    assert!(!is_on(&both, "c"));
}

#[test]
fn a_broken_list_reads_as_off() {
    for broken in [json!("a"), json!({ "a": true }), json!(true)] {
        assert!(!is_on(&broken, "a"), "{broken}");
        assert_eq!(with(&broken, "a", true), json!(["a"]));
    }
}
