//! Whether a chat that opens again goes back to the mode it was saved in. It
//! does only where that mode surely lets the agent do less unasked than the
//! one the agent reports.

use serde_json::{json, Map, Value};

use super::{is_listed, listed_modes, normalized, rating, registry_id, ASKS, SELF_REVIEW};

/// How far a mode lets the agent act: at least `least`, at most `most`. Both
/// are the same for a mode whose reach is known. A read-only mode stands half
/// a step below one of the same reach that acts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Span {
    least: u8,
    most: u8,
}

impl Span {
    /// Whether this mode surely asks more than `now`.
    fn stricter_than(self, now: Span) -> bool {
        self.most < now.least
    }
}

/// The span of `mode` of `agent`; `None` for a mode the host cannot judge.
fn span(agent: &str, mode: &str) -> Option<Span> {
    // An unlisted Codex mode counts as one that never asks, as a precaution.
    // That says nothing sure about it.
    if matches!(registry_id(agent), "codex-acp" | "pi-acp")
        && super::listed(agent, mode).is_some_and(|(at, _)| at == listed_modes(agent).len())
    {
        return None;
    }
    if let Some(rating) = rating(agent, mode) {
        // Only its name says that it plans.
        if rating.read_only && !is_listed(agent) {
            return None;
        }
        let at = rating.reach * 2 + u8::from(!rating.read_only);
        return Some(Span {
            least: at,
            most: at,
        });
    }
    // Claude's `plan` changes no files, but may judge commands itself
    // (`useAutoModeDuringPlan`). It stands below `auto` and above nothing
    // for sure.
    (registry_id(agent) == "claude-acp" && normalized(mode) == "plan").then_some(Span {
        least: ASKS * 2,
        most: SELF_REVIEW * 2,
    })
}

/// Whether `agent` surely asks more in the mode `saved` than in `now`.
pub(crate) fn mode_surely_stricter(agent: &str, saved: &str, now: &str) -> bool {
    match (span(agent, saved), span(agent, now)) {
        (Some(saved), Some(now)) => saved.stricter_than(now),
        _ => false,
    }
}

/// The spans of the modes `agent` is known to have, for a client that judges
/// them the same way: `{ mode: [least, most] }`. `None` for an agent without
/// a list.
pub(crate) fn mode_spans(agent: &str) -> Option<Value> {
    let modes = listed_modes(agent);
    if modes.is_empty() {
        return None;
    }
    let names = modes.iter().map(|(mode, _)| *mode).chain(["plan"]);
    let spans: Map<String, Value> = names
        .filter_map(|mode| {
            let span = span(agent, mode)?;
            Some((mode.to_string(), json!([span.least, span.most])))
        })
        .collect();
    Some(Value::Object(spans))
}

#[cfg(test)]
#[path = "stricter_tests.rs"]
mod tests;
