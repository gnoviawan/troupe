//! What a teammate thinks with: the AI, its model, and the values of the AI's options (how long it
//! thinks). The picker changes it as one thing, so a teammate never has the model of one AI on
//! another.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::crew::{CrewMemberView, member_json};
use crate::crew_asks::option_asks;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Brain {
    /// The id of the AI. Empty while none is picked.
    pub agent: String,
    /// Empty: the one the AI usually takes.
    pub model: String,
    pub options: BTreeMap<String, String>,
}

/// Whether an option decides when the AI asks the person. Those are "Before acting", not how
/// somebody thinks.
#[must_use]
pub fn decides_asking(option: &str) -> bool {
    option_asks(option, "").is_some()
}

impl Brain {
    #[must_use]
    pub fn of(member: &CrewMemberView) -> Self {
        let brain = member.rest.get("brain");
        let words = |key: &str| brain.and_then(|brain| brain.get(key)).and_then(Value::as_str).unwrap_or_default().to_owned();
        let options = brain.and_then(|brain| brain.get("configOptions")).and_then(Value::as_object);
        let options = options.into_iter().flatten().filter_map(|(id, value)| Some((id.clone(), value.as_str()?.to_owned())));
        Self { agent: words("agentId"), model: words("model"), options: options.collect() }
    }

    /// `model` of `agent`, with the option values that come with the pick. What was set stays on
    /// the same AI. Another one knows nothing of it.
    #[must_use]
    pub fn picked(&self, agent: &str, model: &str, values: BTreeMap<String, String>) -> Self {
        let mut options = if agent == self.agent { self.options.clone() } else { BTreeMap::new() };
        options.extend(values.into_iter().filter(|(id, _)| !decides_asking(id)));
        Self { agent: agent.to_owned(), model: model.to_owned(), options }
    }

    #[must_use]
    pub fn with_option(&self, option: &str, value: &str) -> Self {
        let mut next = self.clone();
        next.options.insert(option.to_owned(), value.to_owned());
        next
    }

    /// `member` with this in its record, and everything else as it was. The mode belongs to the AI
    /// and goes with it.
    #[must_use]
    pub fn on(&self, member: &CrewMemberView) -> Value {
        let mut record = member_json(member);
        let mut brain = record.get("brain").filter(|brain| brain.is_object()).cloned().unwrap_or_else(|| json!({}));
        if brain.get("agentId").and_then(Value::as_str) != Some(self.agent.as_str()) {
            brain["mode"] = Value::Null;
        }
        brain["agentId"] = json!(self.agent);
        brain["model"] = if self.model.is_empty() { Value::Null } else { json!(self.model) };
        brain["configOptions"] = json!(self.options);
        record["brain"] = brain;
        record
    }
}

#[cfg(test)]
#[path = "crew_brain_tests.rs"]
mod tests;
