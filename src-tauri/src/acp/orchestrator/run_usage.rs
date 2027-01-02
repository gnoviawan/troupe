//! The tokens a run's turns used, summed over its follow-ups.

use serde_json::Value;

use super::{RunCapture, SubagentUsage};
use crate::acp::opencode_turn::TurnUsage;

impl RunCapture {
    /// Add the tokens a `prompt_complete` of the child reports.
    pub(crate) fn note_turn_end(&self, payload: &Value) {
        let Some(turn) = TurnUsage::of_event(payload) else {
            return;
        };
        let mut capture = self.inner.lock();
        capture.usage = Some(capture.usage.unwrap_or_default().plus(turn));
    }

    /// Reasoning counts as output. The total holds the cached input too.
    pub(super) fn tokens(&self) -> SubagentUsage {
        let Some(usage) = self.inner.lock().usage else {
            return SubagentUsage::default();
        };
        SubagentUsage {
            input_tokens: Some(usage.input),
            output_tokens: Some(usage.output.saturating_add(usage.reasoning)),
            total_tokens: Some(usage.total),
            ..SubagentUsage::default()
        }
    }
}

#[cfg(test)]
#[path = "run_usage_tests.rs"]
mod tests;
