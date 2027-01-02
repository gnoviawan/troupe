//! Config options, modes and commands, v2 to v1.

use serde_json::{json, Value};

use super::Object;

/// v2 `configOptions` with v1 names. A kind the host cannot draw is dropped.
pub(super) fn options_to_v1(options: &Value) -> Value {
    options
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(option_to_v1)
        .collect()
}

fn option_to_v1(option: &Value) -> Option<Value> {
    let mut option = option.as_object()?.clone();
    if !matches!(option.get("type")?.as_str()?, "select" | "boolean") {
        log::debug!("[acp-v2] config option of an unknown type dropped");
        return None;
    }
    let id = option.remove("configId")?;
    option.insert("id".to_owned(), id);
    if let Some(Value::Array(choices)) = option.get_mut("options") {
        for choice in choices.iter_mut().filter_map(Value::as_object_mut) {
            if let Some(group) = choice.remove("groupId") {
                choice.insert("group".to_owned(), group);
            }
        }
    }
    Some(Value::Object(option))
}

/// The option v1 calls the session mode: its id and its value.
#[derive(Debug, Default, Clone, PartialEq)]
pub(super) struct Mode {
    pub(super) option: String,
    pub(super) current: String,
}

fn mode_option(options: &Value) -> Option<&Value> {
    options
        .as_array()?
        .iter()
        .find(|option| option["category"] == "mode" && option["type"] == "select")
}

/// The mode among v1 `options`.
pub(super) fn mode_of(options: &Value) -> Option<Mode> {
    let option = mode_option(options)?;
    Some(Mode {
        option: option["id"].as_str()?.to_owned(),
        current: option["currentValue"].as_str()?.to_owned(),
    })
}

/// The v1 `modes` of a setup answer, which v2 has only as a config option.
pub(super) fn modes_of(options: &Value) -> Option<Value> {
    let option = mode_option(options)?;
    let choices = option["options"].as_array()?;
    let modes: Vec<Value> = choices
        .iter()
        .flat_map(|choice| match choice["options"].as_array() {
            Some(grouped) => grouped.iter().collect(),
            None => vec![choice],
        })
        .filter_map(|choice| {
            let mut mode = Object::new();
            mode.insert("id".to_owned(), json!(choice["value"].as_str()?));
            mode.insert("name".to_owned(), choice["name"].clone());
            if let Some(description) = choice["description"].as_str() {
                mode.insert("description".to_owned(), json!(description));
            }
            Some(Value::Object(mode))
        })
        .collect();
    Some(json!({ "currentModeId": option["currentValue"], "availableModes": modes }))
}

/// v2 `availableCommands` as v1. Only the `command` type is a slash command.
pub(super) fn commands_to_v1(commands: &Value) -> Value {
    commands
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|command| {
            let mut command = command.as_object()?.clone();
            let kind = command.remove("type");
            if kind.is_some_and(|kind| kind != "command") {
                log::debug!("[acp-v2] command of an unknown type dropped");
                return None;
            }
            match command.remove("input") {
                Some(Value::Object(mut input)) if input.contains_key("hint") => {
                    input.remove("type");
                    command.insert("input".to_owned(), Value::Object(input));
                }
                _ => {}
            }
            Some(Value::Object(command))
        })
        .collect()
}

/// v2 wants a `type` on each initial option of a setup request.
pub(super) fn initial_to_v2(params: &mut Value) {
    let options = params
        .get_mut("configOptions")
        .and_then(Value::as_array_mut);
    for option in options.into_iter().flatten() {
        if option.is_object() && option.get("type").is_none() {
            let kind = if option["value"].is_boolean() {
                "boolean"
            } else {
                "id"
            };
            option["type"] = json!(kind);
        }
    }
}
