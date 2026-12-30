//! The Automations panel's "Suggested" section (`SuggestedAutomations.tsx`): the host's list
//! of repeated asks, read with `parseSuggestionList`, and which of them the panel offers.

use serde_json::Value;

use crate::automation_suggestion::{Snoozes, Suggestion};

/// `parseSuggestionList`: every element must have a suggestion's shape. The first that does
/// not fails the whole reply, as `arr` does, naming the path.
pub fn parse_list(reply: &Value) -> Result<Vec<Suggestion>, String> {
    let items = reply.as_array().ok_or("suggestions: expected an array")?;
    items
        .iter()
        .enumerate()
        .map(|(i, item)| {
            if item.is_null() {
                return Err(format!("suggestions[{i}]: expected an object"));
            }
            match crate::automation_suggestion::parse_match(item) {
                Ok(Some(suggestion)) => Ok(suggestion),
                Ok(None) => Err(format!("suggestions[{i}]: expected an object")),
                Err(field) => Err(format!("suggestions[{i}].{}: missing or of the wrong type", field.strip_prefix("match.").unwrap_or(field))),
            }
        })
        .collect()
}

/// The suggestions the panel offers: those of `project_id` this device has not snoozed
/// (`!isSnoozed`).
#[must_use]
pub fn open<'a>(list: &'a [Suggestion], project_id: &str, snoozes: &Snoozes, now: f64) -> Vec<&'a Suggestion> {
    list.iter().filter(|s| !snoozes.is_snoozed(project_id, &s.fingerprint, now)).collect()
}

#[cfg(test)]
#[path = "suggestions_tests.rs"]
mod tests;
