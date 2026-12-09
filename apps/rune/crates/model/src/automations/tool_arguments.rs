//! An MCP tool's arguments read from its `inputSchema` (`tool-arguments.ts`).

use serde_json::Value;

use super::types::NamedTemplate;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ArgumentKind {
    String,
    Number,
    Integer,
    Boolean,
    Enum,
    Json,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArgumentField {
    pub name: String,
    pub kind: ArgumentKind,
    pub required: bool,
    pub types: Vec<String>,
    pub description: Option<String>,
    pub options: Option<Vec<String>>,
}

fn is_object(value: &Value) -> bool {
    value.is_object()
}

fn types_of(schema: &serde_json::Map<String, Value>) -> Vec<String> {
    match schema.get("type") {
        Some(Value::String(one)) => vec![one.clone()],
        Some(Value::Array(list)) => list
            .iter()
            .filter_map(|t| t.as_str().map(str::to_owned))
            .collect(),
        _ => Vec::new(),
    }
}

fn kind_of(schema: &serde_json::Map<String, Value>, types: &[String]) -> ArgumentKind {
    let scalar = |value: &Value| value.is_string() || value.is_number() || value.is_boolean();
    if let Some(Value::Array(items)) = schema.get("enum")
        && !items.is_empty()
        && items.iter().all(scalar)
    {
        return ArgumentKind::Enum;
    }
    let declared: Vec<&str> = types
        .iter()
        .map(String::as_str)
        .filter(|t| *t != "null")
        .collect();
    match declared.as_slice() {
        [] => ArgumentKind::String,
        ["string"] => ArgumentKind::String,
        ["number"] => ArgumentKind::Number,
        ["integer"] => ArgumentKind::Integer,
        ["boolean"] => ArgumentKind::Boolean,
        _ => ArgumentKind::Json,
    }
}

/// The fields of an object `inputSchema`, or `None` when it declares none.
pub fn argument_fields(input_schema: &Value) -> Option<Vec<ArgumentField>> {
    let schema = input_schema.as_object()?;
    let properties = schema.get("properties")?.as_object()?;
    let required: Vec<&str> = schema
        .get("required")
        .and_then(Value::as_array)
        .map(|list| list.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    if properties.is_empty() {
        return None;
    }
    Some(
        properties
            .iter()
            .map(|(name, raw)| {
                let object = raw.as_object();
                let types = object.map(types_of).unwrap_or_default();
                let kind = object
                    .map(|map| kind_of(map, &types))
                    .unwrap_or(ArgumentKind::Json);
                let options = (kind == ArgumentKind::Enum).then(|| {
                    raw.get("enum")
                        .and_then(Value::as_array)
                        .map(|items| {
                            items
                                .iter()
                                .map(|v| v.to_string().trim_matches('"').to_owned())
                                .collect()
                        })
                        .unwrap_or_default()
                });
                ArgumentField {
                    name: name.clone(),
                    kind,
                    required: required.contains(&name.as_str()),
                    types,
                    description: raw
                        .get("description")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                    options,
                }
            })
            .collect(),
    )
}

pub fn takes_other_arguments(input_schema: &Value) -> bool {
    !is_object(input_schema)
        || input_schema.get("additionalProperties") != Some(&Value::Bool(false))
}

/// `args` with `name` set to `value`. An empty value removes it.
pub fn set_argument(args: &[NamedTemplate], name: &str, value: &str) -> Vec<NamedTemplate> {
    let at = args.iter().position(|arg| arg.name == name);
    match (at, value.is_empty()) {
        (None, true) => args.to_vec(),
        (None, false) => {
            let mut next = args.to_vec();
            next.push(NamedTemplate {
                name: name.into(),
                value: value.into(),
            });
            next
        }
        (Some(index), true) => args
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != index)
            .map(|(_, a)| a.clone())
            .collect(),
        (Some(index), false) => args
            .iter()
            .enumerate()
            .map(|(i, arg)| {
                if i == index {
                    NamedTemplate {
                        name: name.into(),
                        value: value.into(),
                    }
                } else {
                    arg.clone()
                }
            })
            .collect(),
    }
}

/// A single `{{ }}` keeps its type. A literal must fit one declared type.
pub fn argument_error(field: &ArgumentField, value: &str) -> Option<&'static str> {
    if value.contains("{{") {
        return None;
    }
    if field.kind == ArgumentKind::Enum {
        let options = field.options.as_deref().unwrap_or(&[]);
        return (!options.is_empty() && !options.iter().any(|o| o == value))
            .then_some("Not one of the tool's options");
    }
    None
}

#[cfg(test)]
#[path = "tool_arguments_tests.rs"]
mod tests;
