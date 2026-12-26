//! What each chat was set to itself: the agent's saved picks when the chat started, and what was
//! picked in the chat since. The agent's record holds the pick made last in any of its chats, so
//! a chat put back to that would take over another chat's model (#3629).

use std::collections::BTreeMap;

use serde_json::Value;

#[derive(Clone, Debug, Default, PartialEq)]
struct Own {
    /// The agent's record when the chat started, once it is known, with the chat's picks.
    record: Option<Value>,
    /// The chat's picks made before that.
    picked: Value,
}

/// By session.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct OwnOptions(BTreeMap<String, Own>);

/// `persistComposerOptions`' merge: a patch field replaces the saved one, except that
/// `configValues` merge by key and `modelValues` merge per model.
pub fn merge_picks(saved: &Value, patch: &Value) -> Value {
    let mut merged = saved.as_object().cloned().unwrap_or_default();
    let Some(patch) = patch.as_object() else { return Value::Object(merged) };
    for (k, v) in patch {
        if v.is_null() {
            continue;
        }
        let deep = match (k.as_str(), merged.get(k).and_then(Value::as_object), v.as_object()) {
            ("configValues", Some(old), Some(new)) => {
                let mut values = old.clone();
                values.extend(new.clone());
                Some(Value::Object(values))
            }
            ("modelValues", Some(old), Some(new)) => {
                let mut models = old.clone();
                for (model, values) in new {
                    let mut entry = models.get(model).and_then(Value::as_object).cloned().unwrap_or_default();
                    entry.extend(values.as_object().cloned().unwrap_or_default());
                    models.insert(model.clone(), Value::Object(entry));
                }
                Some(Value::Object(models))
            }
            _ => None,
        };
        merged.insert(k.clone(), deep.unwrap_or_else(|| v.clone()));
    }
    Value::Object(merged)
}

impl OwnOptions {
    pub(crate) fn record(&self, session_id: &str) -> Option<Value> {
        self.0.get(session_id)?.record.clone()
    }

    /// Something was picked in the chat.
    pub(crate) fn picked(&mut self, session_id: &str, patch: &Value) {
        let own = self.0.entry(session_id.to_owned()).or_default();
        match &mut own.record {
            Some(record) => *record = merge_picks(record, patch),
            None => own.picked = merge_picks(&own.picked, patch),
        }
    }

    /// The agent's record as the chat found it; the first one counts. Returns the chat's own.
    pub(crate) fn read(&mut self, session_id: &str, saved: &Value) -> Value {
        let own = self.0.entry(session_id.to_owned()).or_default();
        own.record.get_or_insert_with(|| merge_picks(saved, &own.picked)).clone()
    }

    /// The chat was sent with `record`: what it read before, as a warm session, no longer counts.
    pub(crate) fn starts_with(&mut self, session_id: &str, record: &Value) {
        let own = Own { record: Some(merge_picks(&Value::Null, record)), picked: Value::Null };
        self.0.insert(session_id.to_owned(), own);
    }

    pub(crate) fn forget(&mut self, session_id: &str) {
        self.0.remove(session_id);
    }
}

#[cfg(test)]
#[path = "own_options_tests.rs"]
mod tests;
