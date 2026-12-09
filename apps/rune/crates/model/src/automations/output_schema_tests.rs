use serde_json::json;

use super::*;

#[test]
fn a_string_and_an_object_are_accepted_and_a_bad_keyword_is_refused() {
    assert!(output_schema_error(&json!({ "type": "string" })).is_none());
    assert!(
        output_schema_error(&json!({
            "type": "object",
            "properties": { "summary": { "type": "string" } },
            "required": ["summary"]
        }))
        .is_none()
    );
    assert_eq!(
        output_schema_error(&json!({ "type": "string", "format": "email" })).as_deref(),
        Some("$: unsupported keyword \"format\"")
    );
    assert_eq!(
        output_schema_error(&json!({ "type": "string", "items": { "type": "string" } })).as_deref(),
        Some("$: items is not allowed with type \"string\"")
    );
    assert_eq!(
        output_schema_error(&json!({ "type": "integer", "enum": [1, 1.5] })).as_deref(),
        Some("$.enum[1]: does not match the declared type: expected integer, got number")
    );
}

#[test]
fn fields_round_trip_and_a_fresh_name_avoids_the_ones_in_use() {
    let schema = json!({
        "type": "object",
        "properties": { "summary": { "type": "string" }, "urgent": { "type": "boolean" } },
        "required": ["summary"]
    });
    let fields = schema_fields(&schema);
    assert_eq!(fields[0].name, "summary");
    assert!(fields[0].required);
    assert!(!fields[1].required);
    assert_eq!(schema_kind(&of_kind("array", None)), "array");
    assert_eq!(fresh_field_name(&fields), "field");
    let taken = [SchemaField {
        name: "field".into(),
        schema: json!({ "type": "string" }),
        required: true,
    }];
    assert_eq!(fresh_field_name(&taken), "field_2");
}
