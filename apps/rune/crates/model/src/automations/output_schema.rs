//! An agent step's output schema (`output-schema.ts`): the JSON Schema subset the host takes.

use serde_json::{Map, Value};

pub const KINDS: [&str; 6] = ["string", "number", "integer", "boolean", "object", "array"];

const KEYWORDS: [&str; 6] = [
    "type",
    "properties",
    "required",
    "items",
    "enum",
    "description",
];

fn rejected(kind: &str) -> &'static [&'static str] {
    match kind {
        "object" => &["items"],
        "array" => &["properties", "required"],
        _ => &["properties", "required", "items"],
    }
}

fn kind_name(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(n) => {
            if n.is_i64() || n.is_u64() {
                "integer"
            } else {
                "number"
            }
        }
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

fn same(a: &Value, b: &Value) -> bool {
    a == b
}

fn mismatch(schema: &Map<String, Value>, value: &Value, path: &str) -> Option<String> {
    let kind = schema.get("type").and_then(Value::as_str).unwrap_or("");
    let ok = match kind {
        "integer" => matches!(kind_name(value), "integer"),
        "number" => value.is_number(),
        other => kind_name(value) == other,
    };
    if !ok {
        return Some(format!("{path}: expected {kind}, got {}", kind_name(value)));
    }
    if let Some(Value::Array(allowed)) = schema.get("enum")
        && !allowed.iter().any(|item| same(item, value))
    {
        return Some(format!("{path}: {value} is not one of the allowed values"));
    }
    if kind == "object"
        && let Value::Object(object) = value
    {
        let required = schema.get("required").and_then(Value::as_array);
        if let Some(missing) = required
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .find(|name| !object.contains_key(*name))
        {
            return Some(format!("{path}: missing required property \"{missing}\""));
        }
        if let Some(Value::Object(props)) = schema.get("properties") {
            for (name, sub) in props {
                if !object.contains_key(name) {
                    continue;
                }
                if let Some(sub) = sub.as_object()
                    && let Some(problem) = mismatch(sub, &object[name], &format!("{path}.{name}"))
                {
                    return Some(problem);
                }
            }
        }
    }
    None
}

fn check(schema: &Value, path: &str) -> Result<(), String> {
    let Some(schema) = schema.as_object() else {
        return Err(format!("{path}: schema must be an object"));
    };
    if let Some(unknown) = schema.keys().find(|key| !KEYWORDS.contains(&key.as_str())) {
        return Err(format!("{path}: unsupported keyword \"{unknown}\""));
    }
    if let Some(description) = schema.get("description")
        && !description.is_string()
    {
        return Err(format!("{path}: description must be a string"));
    }
    let Some(kind) = schema.get("type").and_then(Value::as_str) else {
        return Err(format!("{path}: type is required and must be a string"));
    };
    if !KINDS.contains(&kind) {
        return Err(format!("{path}: unsupported type \"{kind}\""));
    }
    if let Some(rejected) = rejected(kind).iter().find(|key| schema.contains_key(**key)) {
        return Err(format!(
            "{path}: {rejected} is not allowed with type \"{kind}\""
        ));
    }
    if kind == "object" {
        check_object(schema, path)?;
    }
    if kind == "array"
        && let Some(items) = schema.get("items")
    {
        check(items, &format!("{path}.items"))?;
    }
    if let Some(allowed) = schema.get("enum") {
        let Value::Array(items) = allowed else {
            return Err(format!("{path}: enum must be a non-empty array"));
        };
        if items.is_empty() {
            return Err(format!("{path}: enum must be a non-empty array"));
        }
        let mut probe = schema.clone();
        probe.remove("enum");
        for (i, value) in items.iter().enumerate() {
            if let Some(problem) = mismatch(&probe, value, "$") {
                let detail = problem
                    .split_once(": ")
                    .map(|(_, rest)| rest)
                    .unwrap_or(&problem);
                return Err(format!(
                    "{path}.enum[{i}]: does not match the declared type: {detail}"
                ));
            }
        }
    }
    Ok(())
}

fn check_object(schema: &Map<String, Value>, path: &str) -> Result<(), String> {
    let empty = Map::new();
    let properties = match schema.get("properties") {
        None => &empty,
        Some(Value::Object(map)) => map,
        Some(_) => return Err(format!("{path}: properties must be an object")),
    };
    for (name, sub) in properties {
        check(sub, &format!("{path}.properties.{name}"))?;
    }
    let Some(required) = schema.get("required") else {
        return Ok(());
    };
    let Value::Array(names) = required else {
        return Err(format!("{path}: required must be an array of strings"));
    };
    for (i, name) in names.iter().enumerate() {
        let Some(name) = name.as_str() else {
            return Err(format!("{path}.required[{i}]: must be a string"));
        };
        if !properties.contains_key(name) {
            return Err(format!(
                "{path}.required[{i}]: \"{name}\" is not declared in properties"
            ));
        }
    }
    Ok(())
}

/// Why the host would refuse `schema`, or `None` when it would take it.
pub fn output_schema_error(schema: &Value) -> Option<String> {
    check(schema, "$").err()
}

pub fn schema_kind(schema: &Value) -> &str {
    schema
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("string")
}

/// A schema of `kind`. Switching kind keeps only the description.
pub fn of_kind(kind: &str, description: Option<&str>) -> Value {
    let mut schema = Map::new();
    schema.insert("type".into(), Value::String(kind.into()));
    if kind == "object" {
        schema.insert("properties".into(), Value::Object(Map::new()));
    }
    if let Some(description) = description {
        schema.insert("description".into(), Value::String(description.into()));
    }
    Value::Object(schema)
}

#[derive(Clone, Debug, PartialEq)]
pub struct SchemaField {
    pub name: String,
    pub schema: Value,
    pub required: bool,
}

pub fn schema_fields(schema: &Value) -> Vec<SchemaField> {
    let required = schema
        .get("required")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    schema
        .get("properties")
        .and_then(Value::as_object)
        .map(|props| {
            props
                .iter()
                .map(|(name, sub)| SchemaField {
                    required: required.iter().any(|item| item == name),
                    name: name.clone(),
                    schema: sub.clone(),
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn fresh_field_name(fields: &[SchemaField]) -> String {
    if fields.iter().all(|field| field.name != "field") {
        return "field".into();
    }
    let mut n = 2;
    loop {
        let name = format!("field_{n}");
        if fields.iter().all(|field| field.name != name) {
            return name;
        }
        n += 1;
    }
}

#[cfg(test)]
#[path = "output_schema_tests.rs"]
mod tests;
