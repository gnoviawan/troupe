use serde_json::json;

use super::*;

fn options() -> Vec<Value> {
    let pick = |id: &str, cat: &str, vals: &[&str]| json!({ "id": id, "name": id, "category": cat, "type": "select", "currentValue": vals[0],
        "options": vals.iter().map(|v| json!({ "value": v, "name": v })).collect::<Vec<_>>() });
    vec![pick("model", "model", &["a/one", "a/two"]), pick("effort", "thought_level", &["low", "high"]), pick("mode", "mode", &["build", "plan"])]
}

fn modes() -> Value {
    json!({ "currentModeId": "plan", "availableModes": [{ "id": "build", "name": "Build" }, { "id": "plan", "name": "Plan" }, { "id": "troupe-ask", "name": "troupe-ask" }] })
}

fn labels(sections: &[Section]) -> Vec<&str> {
    menu::flat(sections).into_iter().map(|i| i.label.as_str()).collect()
}

#[test]
fn one_row_stands_for_every_model() {
    let s = option_sections(&options(), &BTreeMap::new(), Some(&modes()), Some("A / One"), "");
    assert_eq!(labels(&s), ["/models", "low", "high", "Build", "Plan", "Ask first"]);
    assert!(opens_models(&s[0].items[0].row));
    for q in ["model", "models"] {
        assert_eq!(labels(&option_sections(&options(), &BTreeMap::new(), Some(&modes()), Some(""), q)), ["/models"]);
    }
}

#[test]
fn agents_are_mode_rows_marked_by_the_chip() {
    let s = option_sections(&options(), &BTreeMap::new(), Some(&modes()), None, "plan");
    assert_eq!(s[0].items[0].row, Row::Mode { mode_id: "plan".into(), selected: true });
    let s = option_sections(&[], &BTreeMap::new(), Some(&modes()), None, "");
    assert_eq!(labels(&s), ["Build", "Plan", "Ask first"]);
}

#[test]
fn without_legacy_modes_the_option_stays() {
    let s = option_sections(&options(), &BTreeMap::new(), None, None, "build");
    assert!(matches!(s[0].items[0].row, Row::Config { .. }));
}

#[test]
fn the_typed_command_is_known() {
    assert!(is_models_command(" /models "));
    assert!(!is_models_command("/models now"));
}
