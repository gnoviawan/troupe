//! The context usage and the plan a history payload carries (`usage` and `plan`, from the
//! host's `session_payload/progress.rs`), and the cost a usage report leaves standing.

use serde_json::Value;

use super::types::{PlanEntry, Usage, UsageCost};
use super::{Effect, State, js};

const SOURCE: &str = "acp.historyProgress";

/// The cost after a report that carried `cost`. Claude sends its cost with some reports only,
/// so one that omits it keeps `prev`. A cost that is there and is no positive amount clears it.
pub(crate) fn cost_after(cost: Option<&Value>, prev: Option<&Usage>) -> Option<UsageCost> {
    let Some(cost) = cost.filter(|cost| !cost.is_null()) else {
        return prev.and_then(|prev| prev.cost.clone());
    };
    let amount = js::finite(cost.get("amount")).filter(|amount| *amount > 0.0)?;
    let currency = cost.get("currency")?.as_str().filter(|c| !c.is_empty())?;
    Some(UsageCost { amount, currency: currency.to_owned() })
}

fn seq(value: &Value) -> String {
    value.get("seq").map_or_else(|| "unknown".to_owned(), |seq| js::string_of(Some(seq)))
}

impl State {
    /// Install the payload's usage, and its plan unless the chat holds one or `fenced` says
    /// the transcript gave one.
    pub(crate) fn install_progress(&mut self, session_id: &str, payload: &Value, fenced: bool, turn_live: bool, fx: &mut Vec<Effect>) {
        self.install_goal(session_id, payload, fx);
        if let Some(usage) = payload.get("usage").filter(|usage| !usage.is_null()) {
            self.install_usage(session_id, usage, fx);
        }
        if let Some(plan) = payload.get("plan").filter(|plan| !plan.is_null())
            && !fenced
            && !self.plans.contains_key(session_id)
        {
            self.install_plan(session_id, plan, turn_live, fx);
        }
    }

    /// A history open runs only for a chat that is not live, so the host's newest count is at
    /// least as new as one this client still holds. The payload has no rate limit.
    fn install_usage(&mut self, session_id: &str, usage: &Value, fx: &mut Vec<Effect>) {
        let count = |key: &str| js::finite(usage.get(key)).filter(|n| *n > 0.0);
        let (Some(used), Some(size)) = (count("used"), count("size")) else {
            fx.push(Effect::warn(SOURCE, format!("Ignored unreadable usage in the history of session {session_id}")));
            return;
        };
        let prev = self.session_usage.get(session_id);
        let set = |key: &str| usage.get(key) == Some(&Value::Bool(true));
        let next = Usage {
            used,
            size,
            baseline_used: if set("perTurn") { 0.0 } else { prev.filter(|prev| prev.used > 0.0).map_or(used, |prev| prev.baseline_used) },
            cost: cost_after(usage.get("cost"), prev),
            rate_limit: prev.and_then(|prev| prev.rate_limit.clone()),
            updated_at: prev.and_then(|prev| prev.updated_at),
            source: "reported".into(),
            per_turn: set("perTurn"),
            stale: set("stale"),
        };
        self.session_usage.insert(session_id.to_owned(), next);
        fx.push(Effect::info(SOURCE, format!("Restored context usage for session {session_id} (seq {})", seq(usage))));
    }

    fn install_plan(&mut self, session_id: &str, plan: &Value, turn_live: bool, fx: &mut Vec<Effect>) {
        let entries = plan.get("entries").cloned().and_then(|entries| serde_json::from_value::<Vec<PlanEntry>>(entries).ok());
        let Some(entries) = entries else {
            fx.push(Effect::warn(SOURCE, format!("Ignored an unreadable plan in the history of session {session_id}")));
            return;
        };
        // Empty entries: the agent cleared its plan.
        if entries.is_empty() {
            return;
        }
        let entries = if turn_live { entries } else { super::turn::settle_running_plan(&entries).unwrap_or(entries) };
        fx.push(Effect::info(SOURCE, format!("Restored the plan for session {session_id} (seq {}, {} entries)", seq(plan), entries.len())));
        self.plans.insert(session_id.to_owned(), entries);
    }
}
