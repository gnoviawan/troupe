//! What the agent step's Agent and Model pickers offer (`AgentPicker` and `ModelPicker` in
//! `canvas/inspector/AgentForm.tsx`, `useKnownAgents` and `useAgentModels` in `sources.ts`):
//! the agents the host can launch, the models an agent's chats last reported, and the copy
//! each picker shows around its select.

use serde_json::Value;

use super::KnownAgent;

/// `listAutomationAgents` as `useKnownAgents` holds it.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum KnownAgents {
    #[default]
    Loading,
    Failed(String),
    Ready(Vec<KnownAgent>),
}

/// One option of a picker: what it stores and what it reads as.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub value: String,
    pub label: String,
}

impl Choice {
    fn new(value: &str, label: &str) -> Choice {
        Choice { value: value.to_owned(), label: label.to_owned() }
    }
}

/// A picker's options and the words around it (`ChoiceField`).
#[derive(Clone, Debug, PartialEq)]
pub struct Picker {
    pub options: Vec<Choice>,
    /// The option the saved value picks; none shows the placeholder.
    pub selected: Option<usize>,
    pub placeholder: &'static str,
    pub disabled: bool,
    pub error: Option<String>,
    pub help: Option<&'static str>,
    /// The agent list failed: offer Retry.
    pub retry: bool,
}

pub const PICK_AGENT: &str = "Pick an agent";
pub const LOADING: &str = "Loading…";
pub const NO_AGENTS: &str = "No agents yet. Start one once in a chat and it shows here.";
pub const NOT_KNOWN: &str = "Not a known agent. Start it once in a chat.";
pub const NO_MODELS: &str = "Run this agent once in a chat to list its models.";
/// The model picker's first option, for `model: null`.
pub const DEFAULT_MODEL: &str = "Default";

/// `AgentPicker`: the listed agents, then a saved value the host does not list so it stays
/// visible, with the error and help React shows for each state of the list.
#[must_use]
pub fn agent_picker(known: &KnownAgents, value: &str) -> Picker {
    let agents: &[KnownAgent] = match known {
        KnownAgents::Ready(agents) => agents,
        _ => &[],
    };
    let listed = agents.iter().any(|agent| agent.agent_id == value);
    let mut options: Vec<Choice> = agents.iter().map(|agent| Choice::new(&agent.agent_id, &agent.name)).collect();
    if !value.is_empty() && !listed {
        options.push(Choice::new(value, value));
    }
    let error = match known {
        KnownAgents::Failed(error) => Some(format!("Could not list the agents: {error}")),
        _ if !agents.is_empty() && !value.is_empty() && !listed => Some(NOT_KNOWN.to_owned()),
        _ => None,
    };
    Picker {
        selected: (!value.is_empty()).then(|| options.iter().position(|c| c.value == value)).flatten(),
        options,
        placeholder: if matches!(known, KnownAgents::Loading) { LOADING } else { PICK_AGENT },
        disabled: matches!(known, KnownAgents::Loading),
        error,
        help: (matches!(known, KnownAgents::Ready(_)) && agents.is_empty()).then_some(NO_AGENTS),
        retry: matches!(known, KnownAgents::Failed(_)),
    }
}

/// `useAgentModels`: the live list of the agent's chats when there is one (even an empty one),
/// else the list saved on this device. A list is the `availableModels` of a `models` state.
#[must_use]
pub fn models_of(live: Option<&Value>, saved: Option<&Value>) -> Vec<Choice> {
    let available = |models: Option<&Value>| models?.get("availableModels")?.as_array().cloned();
    let list = available(live).or_else(|| available(saved)).unwrap_or_default();
    list.iter()
        .filter_map(|model| {
            let id = model.get("modelId")?.as_str()?;
            Some(Choice::new(id, model.get("name").and_then(Value::as_str).unwrap_or(id)))
        })
        .collect()
}

/// `ModelPicker`: Default, the agent's models, then a saved model it does not list.
#[must_use]
pub fn model_picker(agent_id: &str, models: &[Choice], value: Option<&str>) -> Picker {
    let mut options = vec![Choice::new("", DEFAULT_MODEL)];
    options.extend(models.iter().cloned());
    if let Some(value) = value.filter(|v| !models.iter().any(|m| m.value == *v)) {
        options.push(Choice::new(value, value));
    }
    let selected = match value {
        None => Some(0),
        Some(value) => options.iter().skip(1).position(|c| c.value == value).map(|i| i + 1),
    };
    Picker {
        options,
        selected,
        placeholder: "",
        disabled: false,
        error: None,
        help: (!agent_id.is_empty() && models.is_empty()).then_some(NO_MODELS),
        retry: false,
    }
}

/// What picking `index` of the agent picker stores: the agent, or none when it is the value
/// already saved (`next !== value`).
#[must_use]
pub fn picked_agent<'a>(picker: &'a Picker, index: usize, value: &str) -> Option<&'a str> {
    picker.options.get(index).map(|c| c.value.as_str()).filter(|picked| *picked != value)
}

/// What picking `index` of the model picker stores: `Some(None)` for Default, `Some(Some(id))`
/// for a model, `None` when it is what is already saved.
#[must_use]
pub fn picked_model<'a>(picker: &'a Picker, index: usize, value: Option<&str>) -> Option<Option<&'a str>> {
    let picked = (index != 0).then(|| picker.options.get(index).map(|c| c.value.as_str())).flatten();
    if index >= picker.options.len() || picked == value {
        return None;
    }
    Some(picked)
}

#[cfg(test)]
#[path = "agents_tests.rs"]
mod tests;
