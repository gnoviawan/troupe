use serde_json::json;

use super::*;
use crate::automations::types::NamedTemplate;

#[test]
fn a_schema_becomes_one_field_per_property() {
    let fields = argument_fields(&json!({
        "type": "object",
        "properties": {
            "title": { "type": ["string", "null"], "description": "The name" },
            "either": { "type": ["number", "boolean"] },
            "size": { "enum": [1, 2] },
            "meta": { "type": "object" }
        },
        "required": ["title"]
    }))
    .expect("fields");
    assert_eq!(fields[0].name, "title");
    assert_eq!(fields[0].kind, ArgumentKind::String);
    assert!(fields[0].required);
    assert_eq!(fields[0].description.as_deref(), Some("The name"));
    assert_eq!(fields[1].kind, ArgumentKind::Json);
    assert_eq!(fields[2].kind, ArgumentKind::Enum);
    assert_eq!(
        fields[2].options.as_deref(),
        Some(&["1".into(), "2".into()][..])
    );
    assert_eq!(fields[3].kind, ArgumentKind::Json);
    assert!(argument_fields(&json!({ "type": "object" })).is_none());
    assert!(!takes_other_arguments(
        &json!({ "additionalProperties": false })
    ));
    assert!(takes_other_arguments(&json!({ "type": "object" })));
}

#[test]
fn set_argument_adds_replaces_and_removes() {
    let start = [NamedTemplate {
        name: "title".into(),
        value: "old".into(),
    }];
    let replaced = set_argument(&start, "title", "new");
    assert_eq!(replaced[0].value, "new");
    let added = set_argument(&start, "limit", "10");
    assert_eq!(added.len(), 2);
    assert!(set_argument(&start, "title", "").is_empty());
    let kind = ArgumentField {
        name: "kind".into(),
        kind: ArgumentKind::Enum,
        required: false,
        types: vec!["string".into()],
        description: None,
        options: Some(vec!["bug".into(), "feature".into()]),
    };
    assert!(argument_error(&kind, "bug").is_none());
    assert_eq!(
        argument_error(&kind, "chore"),
        Some("Not one of the tool's options")
    );
    assert!(argument_error(&kind, "{{ nodes.a.output }}").is_none());
}
