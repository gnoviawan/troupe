//! Config-option partitioning, Fast mode / Context option detection, effort
//! grids, and flyout/sheet section builders (`chat-input-bar-config.ts`,
//! `selector-model.ts`, `SelectorFooter.tsx`, `session-option-sections.tsx`,
//! `MobileSheetOptions.tsx`).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const THOUGHT_LEVEL_CATEGORY: &str = "thought_level";
pub const MODEL_CATEGORY: &str = "model";
pub const MODE_CATEGORY: &str = "mode";
pub const MODEL_CONFIG_CATEGORY: &str = "model_config";

/// One flattened selectable value of a `SessionConfigOption`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlatConfigValue {
    pub value: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
}

/// `flattenConfigOptionValues`: expand grouped select values into a flat list.
#[must_use]
pub fn flatten_config_option_values(option: &Value) -> Vec<FlatConfigValue> {
    let entries = option
        .get("options")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let mut flat = Vec::new();
    for entry in entries {
        let group = entry
            .get("group")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty());
        if let (Some(group_id), Some(children)) = (
            group,
            entry.get("options").and_then(Value::as_array),
        ) {
            let group_label = entry
                .get("name")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .unwrap_or(group_id);
            for child in children {
                let Some(value) = child.get("value").and_then(Value::as_str) else {
                    continue;
                };
                flat.push(FlatConfigValue {
                    value: value.to_owned(),
                    name: child
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                    description: child
                        .get("description")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                    group: Some(group_label.to_owned()),
                });
            }
        } else if entry.get("options").and_then(Value::as_array).is_none()
            && let Some(value) = entry.get("value").and_then(Value::as_str)
        {
            flat.push(FlatConfigValue {
                value: value.to_owned(),
                name: entry
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                description: entry
                    .get("description")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                group: None,
            });
        }
    }
    flat
}

/// `isUsableConfigOption`: boolean option, or select with at least one entry.
#[must_use]
pub fn is_usable_config_option(option: &Value) -> bool {
    option.get("type").and_then(Value::as_str) == Some("boolean")
        || option
            .get("options")
            .and_then(Value::as_array)
            .is_some_and(|list| !list.is_empty())
}

/// `storedConfigValue`: booleans become `"true"` / `"false"`, strings stay non-empty.
#[must_use]
pub fn stored_config_value(option: &Value) -> Option<String> {
    if option.get("type").and_then(Value::as_str) == Some("boolean") {
        return match option.get("currentValue") {
            Some(Value::Bool(true)) => Some("true".to_owned()),
            Some(Value::Bool(false)) => Some("false".to_owned()),
            _ => None,
        };
    }
    option
        .get("currentValue")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

/// `wireConfigValue`: restore a stored value to the JSON type the agent expects.
#[must_use]
pub fn wire_config_value(option: &Value, stored: &str) -> Option<Value> {
    if option.get("type").and_then(Value::as_str) == Some("boolean") {
        return match stored {
            "true" => Some(Value::Bool(true)),
            "false" => Some(Value::Bool(false)),
            _ => None,
        };
    }
    Some(Value::String(stored.to_owned()))
}

/// `liveOptionValues`: scoped option values by id (`composer-options.ts`).
#[must_use]
pub fn live_option_values(options: &[Value]) -> BTreeMap<String, String> {
    let mut values = BTreeMap::new();
    for option in options {
        let cat = option.get("category").and_then(Value::as_str);
        if matches!(cat, Some(MODEL_CATEGORY | MODE_CATEGORY)) {
            continue;
        }
        if let (Some(id), Some(stored)) = (
            option.get("id").and_then(Value::as_str),
            stored_config_value(option),
        ) {
            values.insert(id.to_owned(), stored);
        }
    }
    values
}

/// `dropDuplicateSingletonConfigOptions`: first-wins dedupe for `model` and `thought_level`.
#[must_use]
pub fn drop_duplicate_singleton_config_options(options: &[Value]) -> Vec<Value> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for opt in options {
        if let Some(cat) = opt.get("category").and_then(Value::as_str)
            && matches!(cat, MODEL_CATEGORY | THOUGHT_LEVEL_CATEGORY)
            && !seen.insert(cat)
        {
            continue;
        }
        out.push(opt.clone());
    }
    out
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PartitionedConfigOptions {
    pub model: Option<Value>,
    pub thought_level: Option<Value>,
    pub model_config: Vec<Value>,
    pub rest: Vec<Value>,
}

/// `partitionConfigOptions`.
#[must_use]
pub fn partition_config_options(options: &[Value]) -> PartitionedConfigOptions {
    let mut out = PartitionedConfigOptions::default();
    for option in options {
        match option.get("category").and_then(Value::as_str) {
            Some(MODEL_CATEGORY) => {
                if out.model.is_none() {
                    out.model = Some(option.clone());
                }
            }
            Some(THOUGHT_LEVEL_CATEGORY) => {
                if out.thought_level.is_none() {
                    out.thought_level = Some(option.clone());
                }
            }
            Some(MODEL_CONFIG_CATEGORY) => out.model_config.push(option.clone()),
            _ => out.rest.push(option.clone()),
        }
    }
    out
}

/// `resolveModelOption`: prefer a `model` config option; else synthesize one from `models`.
#[must_use]
pub fn resolve_model_option(
    config_model: Option<Value>,
    models: Option<&Value>,
) -> (Option<Value>, Option<super::catalog::CatalogSource>) {
    if let Some(opt) = config_model {
        return (Some(opt), Some(super::catalog::CatalogSource::Config));
    }
    let Some(models) = models.filter(|m| !m.is_null()) else {
        return (None, None);
    };
    let Some(available) = models.get("availableModels").and_then(Value::as_array) else {
        return (None, None);
    };
    if available.is_empty() {
        return (None, None);
    }
    let options: Vec<Value> = available
        .iter()
        .map(|m| {
            let mut obj = serde_json::Map::new();
            obj.insert(
                "value".into(),
                m.get("modelId").cloned().unwrap_or(Value::Null),
            );
            obj.insert("name".into(), m.get("name").cloned().unwrap_or(Value::Null));
            if let Some(desc) = m.get("description").and_then(Value::as_str) {
                obj.insert("description".into(), json!(desc));
            }
            Value::Object(obj)
        })
        .collect();
    let option = json!({
        "id": MODEL_CATEGORY,
        "name": "Model",
        "category": MODEL_CATEGORY,
        "type": "select",
        "currentValue": models.get("currentModelId").cloned().unwrap_or(Value::Null),
        "options": options,
    });
    (Some(option), Some(super::catalog::CatalogSource::Models))
}

/// `filterDuplicateModeConfigOptions`.
#[must_use]
pub fn filter_duplicate_mode_config_options(options: Vec<Value>, modes: Option<&Value>) -> Vec<Value> {
    let has_native = modes
        .and_then(|m| m.get("availableModes"))
        .and_then(Value::as_array)
        .is_some_and(|list| !list.is_empty());
    if !has_native {
        return options;
    }
    options
        .into_iter()
        .filter(|opt| opt.get("category").and_then(Value::as_str) != Some(MODE_CATEGORY))
        .collect()
}

fn is_on_token(v: &str) -> bool {
    matches!(v.to_ascii_lowercase().as_str(), "on" | "true" | "enabled" | "1")
}

fn is_off_token(v: &str) -> bool {
    matches!(v.to_ascii_lowercase().as_str(), "off" | "false" | "disabled" | "0")
}

fn is_on_off_token(v: &str) -> bool {
    is_on_token(v) || is_off_token(v)
}

/// `isBinaryOnOffOption`.
#[must_use]
pub fn is_binary_on_off_option(option: &Value) -> bool {
    if option.get("type").and_then(Value::as_str) == Some("boolean") {
        return true;
    }
    let values = flatten_config_option_values(option);
    values.len() == 2
        && values
            .iter()
            .all(|entry| is_on_off_token(&entry.value) || is_on_off_token(&entry.name))
}

/// `isFastModeOption`.
#[must_use]
pub fn is_fast_mode_option(option: &Value) -> bool {
    let id = option.get("id").and_then(Value::as_str).unwrap_or_default();
    let name = option.get("name").and_then(Value::as_str).unwrap_or_default();
    let cat = option.get("category").and_then(Value::as_str).unwrap_or_default();
    let haystack = format!("{id} {name} {cat}").to_ascii_lowercase();
    haystack.contains("fast") && is_binary_on_off_option(option)
}

/// `isFastModeEnabled`.
#[must_use]
pub fn is_fast_mode_enabled(option: &Value, current_value: Option<&str>) -> bool {
    let owned;
    let current = match current_value {
        Some(v) => v,
        None => {
            owned = stored_config_value(option).unwrap_or_default();
            &owned
        }
    };
    if option.get("type").and_then(Value::as_str) == Some("boolean") {
        return current == "true";
    }
    flatten_config_option_values(option)
        .into_iter()
        .find(|entry| entry.value == current)
        .is_some_and(|entry| is_on_token(&entry.value) || is_on_token(&entry.name))
}

/// `oppositeFastModeValue`.
#[must_use]
pub fn opposite_fast_mode_value(option: &Value, current_value: Option<&str>) -> Option<String> {
    let owned;
    let current = match current_value {
        Some(v) => v,
        None => {
            owned = stored_config_value(option).unwrap_or_default();
            &owned
        }
    };
    if option.get("type").and_then(Value::as_str) == Some("boolean") {
        return Some(if current == "true" { "false" } else { "true" }.to_owned());
    }
    flatten_config_option_values(option)
        .into_iter()
        .find(|entry| entry.value != current)
        .map(|entry| entry.value)
}

/// `extractFastModeOption`.
#[must_use]
pub fn extract_fast_mode_option(options: Vec<Value>) -> (Option<Value>, Vec<Value>) {
    match options.iter().position(is_fast_mode_option) {
        None => (None, options),
        Some(idx) => {
            let mut rest = options;
            let fast = rest.remove(idx);
            (Some(fast), rest)
        }
    }
}

/// `splitFastModeOption`.
#[must_use]
pub fn split_fast_mode_option(
    model_config: Vec<Value>,
    generic: Vec<Value>,
) -> (Option<Value>, Vec<Value>, Vec<Value>) {
    let (fast, rest) = extract_fast_mode_option(generic);
    if fast.is_some() {
        return (fast, model_config, rest);
    }
    let (fast, mc) = extract_fast_mode_option(model_config);
    (fast, mc, rest)
}

/// `ComposerOptionControls`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComposerOptionControls {
    pub model_option: Option<Value>,
    pub model_source: Option<super::catalog::CatalogSource>,
    pub thought_level: Option<Value>,
    pub fast_mode: Option<Value>,
    pub model_config: Vec<Value>,
    pub generic_options: Vec<Value>,
}

/// `composerOptionControls`.
#[must_use]
pub fn composer_option_controls(
    models: Option<&Value>,
    modes: Option<&Value>,
    config_options: &[Value],
) -> ComposerOptionControls {
    let usable: Vec<Value> = config_options
        .iter()
        .filter(|o| is_usable_config_option(o))
        .cloned()
        .collect();
    let partitioned = partition_config_options(&usable);
    let (model_option, model_source) = resolve_model_option(partitioned.model, models);
    let rest = filter_duplicate_mode_config_options(partitioned.rest, modes);
    let (fast_mode, model_config, generic_options) =
        split_fast_mode_option(partitioned.model_config, rest);
    ComposerOptionControls {
        model_option,
        model_source,
        thought_level: partitioned.thought_level,
        fast_mode,
        model_config,
        generic_options,
    }
}

fn is_context_option_id(id: &str) -> bool {
    let lower = id.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "context"
            | "contextwindow"
            | "context_window"
            | "context-window"
            | "contextsize"
            | "context_size"
            | "context-size"
    )
}

/// `isContextOption` in `selector-model.ts`.
#[must_use]
pub fn is_context_option(option: &Value) -> bool {
    if option.get("type").and_then(Value::as_str) != Some("select") {
        return false;
    }
    if let Some(cat) = option.get("category").and_then(Value::as_str)
        && !matches!(cat, "model_config" | "other")
    {
        return false;
    }
    let Some(id) = option.get("id").and_then(Value::as_str) else {
        return false;
    };
    if !is_context_option_id(id) {
        return false;
    }
    !flatten_config_option_values(option).is_empty()
}

/// `splitContextOption` in `selector-model.ts`.
#[must_use]
pub fn split_context_option(options: &[Value]) -> (Option<Value>, Vec<Value>) {
    match options.iter().position(is_context_option) {
        None => (None, options.to_vec()),
        Some(idx) => {
            let context = options[idx].clone();
            let rest = options
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != idx)
                .map(|(_, o)| o.clone())
                .collect();
            (Some(context), rest)
        }
    }
}

fn gcd(a: usize, b: usize) -> usize {
    if b == 0 { a } else { gcd(b, a % b) }
}

/// `effortGrid` in `SelectorFooter.tsx`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EffortGrid {
    pub columns: usize,
    pub spans: Vec<usize>,
}

#[must_use]
pub fn effort_grid(count: usize) -> EffortGrid {
    if count <= 4 {
        return EffortGrid {
            columns: count,
            spans: vec![1; count],
        };
    }
    let first = count.div_ceil(2);
    let second = count - first;
    let columns = (first * second) / gcd(first, second);
    let spans = (0..count)
        .map(|i| if i < first { columns / first } else { columns / second })
        .collect();
    EffortGrid { columns, spans }
}

/// One selectable choice inside a flyout or phone option sub-view (`OptionChoice`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OptionChoice {
    pub value: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default)]
    pub unavailable: bool,
}

/// One section of the Edit flyout, footer, or phone options card (`ChoiceSection`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ChoiceSection {
    Radio {
        id: String,
        /// The underlying ACP config option id (e.g. `thought_level`'s id, or `mode`).
        option_id: String,
        label: String,
        value: Option<String>,
        choices: Vec<OptionChoice>,
    },
    Toggle {
        id: String,
        option_id: String,
        label: String,
        checked: bool,
    },
}

impl ChoiceSection {
    #[must_use]
    pub fn id(&self) -> &str {
        match self {
            Self::Radio { id, .. } | Self::Toggle { id, .. } => id,
        }
    }

    #[must_use]
    pub fn label(&self) -> &str {
        match self {
            Self::Radio { label, .. } | Self::Toggle { label, .. } => label,
        }
    }
}

/// `sectionsLabel`: `"Thinking, Context and Fast mode"`.
#[must_use]
pub fn sections_label(sections: &[ChoiceSection]) -> String {
    let mut labels: Vec<&str> = sections.iter().map(ChoiceSection::label).collect();
    let Some(last) = labels.pop() else {
        return String::new();
    };
    if labels.is_empty() {
        last.to_owned()
    } else {
        format!("{} and {last}", labels.join(", "))
    }
}

/// `thinkingLabel`: current Thinking level name from the Edit sections, if any.
#[must_use]
pub fn thinking_label(sections: &[ChoiceSection]) -> Option<String> {
    let ChoiceSection::Radio { value, choices, .. } =
        sections.iter().find(|s| s.id() == "thinking")?
    else {
        return None;
    };
    let current = value.as_deref()?;
    choices
        .iter()
        .find(|c| c.value == current)
        .map(|c| c.name.clone())
}

fn option_choices(
    option: &Value,
    is_rejected: &dyn Fn(&str, &str) -> bool,
) -> Vec<OptionChoice> {
    let opt_id = option.get("id").and_then(Value::as_str).unwrap_or_default();
    let current = option.get("currentValue").and_then(Value::as_str);
    flatten_config_option_values(option)
        .into_iter()
        .filter_map(|entry| {
            let unavailable = is_rejected(opt_id, &entry.value);
            if unavailable && current != Some(entry.value.as_str()) {
                return None;
            }
            Some(OptionChoice {
                value: entry.value,
                name: entry.name,
                description: entry.description,
                unavailable,
            })
        })
        .collect()
}

/// `editSections` (`session-option-sections.tsx`): Thinking, Context, and Fast mode.
#[must_use]
pub fn edit_sections(
    thought_level: Option<&Value>,
    effort_value: Option<&str>,
    context: Option<&Value>,
    fast_mode: Option<&Value>,
    fast_on: bool,
    has_fast_toggle: bool,
    is_rejected: &dyn Fn(&str, &str) -> bool,
) -> Vec<ChoiceSection> {
    let mut sections = Vec::new();
    if let Some(tl) = thought_level {
        let choices = option_choices(tl, &|_, _| false);
        if !choices.is_empty() {
            sections.push(ChoiceSection::Radio {
                id: "thinking".to_owned(),
                option_id: tl
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or("thought_level")
                    .to_owned(),
                label: "Thinking".to_owned(),
                value: effort_value.map(str::to_owned),
                choices,
            });
        }
    }
    if let Some(ctx) = context {
        let choices = option_choices(ctx, is_rejected);
        if !choices.is_empty() {
            sections.push(ChoiceSection::Radio {
                id: "context".to_owned(),
                option_id: ctx
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or("context")
                    .to_owned(),
                label: "Context".to_owned(),
                value: ctx
                    .get("currentValue")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                choices,
            });
        }
    }
    if let Some(fm) = fast_mode
        && has_fast_toggle
    {
        sections.push(ChoiceSection::Toggle {
            id: "fast".to_owned(),
            option_id: fm
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("fast")
                .to_owned(),
            label: "Fast mode".to_owned(),
            checked: fast_on,
        });
    }
    sections
}

/// `restSections` (`session-option-sections.tsx`): generic session options in footer.
#[must_use]
pub fn rest_sections(
    rest: &[Value],
    is_rejected: &dyn Fn(&str, &str) -> bool,
) -> Vec<ChoiceSection> {
    let mut out = Vec::new();
    for option in rest {
        let id = option
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let label = option
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or(&id)
            .to_owned();
        if option.get("type").and_then(Value::as_str) == Some("boolean") {
            out.push(ChoiceSection::Toggle {
                id: id.clone(),
                option_id: id,
                label,
                checked: option.get("currentValue") == Some(&Value::Bool(true)),
            });
            continue;
        }
        let choices = option_choices(option, is_rejected);
        if choices.is_empty() {
            continue;
        }
        out.push(ChoiceSection::Radio {
            id: id.clone(),
            option_id: id,
            label,
            value: option
                .get("currentValue")
                .and_then(Value::as_str)
                .map(str::to_owned),
            choices,
        });
    }
    out
}

/// The option and the value one step of effort away from the one in use, if there is one: a
/// refused level is stepped over. With no level picked yet, a step takes the first.
#[must_use]
pub fn step_effort(edit: &[ChoiceSection], more: bool) -> Option<(&str, &OptionChoice)> {
    let ChoiceSection::Radio { option_id, value, choices, .. } = edit.iter().find(|s| s.id() == "thinking")? else {
        return None;
    };
    let at = choices.iter().position(|c| value.as_deref() == Some(c.value.as_str()));
    let next = match (at, more) {
        (None, _) => choices.iter().find(|c| !c.unavailable),
        (Some(at), true) => choices[at + 1..].iter().find(|c| !c.unavailable),
        (Some(at), false) => choices[..at].iter().rfind(|c| !c.unavailable),
    }?;
    Some((option_id, next))
}

/// `sheetOptions` (`MobileSheetOptions.tsx`): Effort, Mode, Fast, Context window, then rest.
#[must_use]
pub fn sheet_options(
    edit: &[ChoiceSection],
    rest: &[ChoiceSection],
    mode: Option<ChoiceSection>,
) -> Vec<ChoiceSection> {
    let find = |id: &str| edit.iter().find(|s| s.id() == id).cloned();
    let mut out = Vec::new();
    for item in [
        find("thinking"),
        mode,
        find("fast"),
        find("context"),
    ]
    .into_iter()
    .flatten()
    .chain(rest.iter().cloned())
    {
        let renamed = match item {
            ChoiceSection::Radio {
                id,
                option_id,
                label,
                value,
                choices,
            } => {
                let label = match id.as_str() {
                    "thinking" => "Effort".to_owned(),
                    "context" => "Context window".to_owned(),
                    _ => label,
                };
                ChoiceSection::Radio {
                    id,
                    option_id,
                    label,
                    value,
                    choices,
                }
            }
            ChoiceSection::Toggle {
                id,
                option_id,
                label,
                checked,
            } => {
                let label = match id.as_str() {
                    "fast" => "Fast".to_owned(),
                    _ => label,
                };
                ChoiceSection::Toggle {
                    id,
                    option_id,
                    label,
                    checked,
                }
            }
        };
        out.push(renamed);
    }
    out
}
