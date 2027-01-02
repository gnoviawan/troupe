//! What Codex reports beside the plan windows: whether the plan allowance can
//! be used now, and the credits that can pay for usage past it. Read from
//! `account/rateLimits/read` and from the ACP `quota/status_update`.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::usage::{resets_at_iso, CodexAccountUsage};

/// Whether an allowance can be used now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CodexPoolState {
    Available,
    Exhausted,
    /// Also any state this host does not know, as the ACP quota draft asks.
    Unavailable,
}

/// The credits of an Account, which pay for usage once the plan is spent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexCredits {
    /// `None` when Codex reports only a spend cap.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<CodexPoolState>,
    #[serde(default)]
    pub unlimited: bool,
    /// Credits left.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub balance: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spend_cap: Option<CodexSpendCap>,
}

/// The monthly cap on what one member spends.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexSpendCap {
    /// `credits` or `USD`.
    pub unit: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used: Option<f64>,
    /// `None` for a cap without a limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<String>,
    /// Codex says the cap blocks spending.
    #[serde(default)]
    pub reached: bool,
}

/// The pool state and credits of one read.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct QuotaExtras {
    pub pool_state: Option<CodexPoolState>,
    pub credits: Option<CodexCredits>,
}

impl CodexAccountUsage {
    /// Credits pay for usage past the plan windows.
    #[must_use]
    pub fn credits_cover(&self) -> bool {
        self.credits
            .as_ref()
            .is_some_and(|credits| credits.state == Some(CodexPoolState::Available))
    }
}

fn present<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    value.get(key).filter(|child| !child.is_null())
}

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

fn flag(value: &Value, key: &str) -> bool {
    value.get(key).and_then(Value::as_bool) == Some(true)
}

fn amount(value: &Value, key: &str) -> Option<f64> {
    let amount = value.get(key)?;
    amount
        .as_f64()
        .or_else(|| amount.as_str()?.trim().parse().ok())
        .filter(|amount: &f64| amount.is_finite())
}

fn credits_state(blocked: bool, has_credits: Option<bool>) -> Option<CodexPoolState> {
    if blocked {
        return Some(CodexPoolState::Exhausted);
    }
    has_credits.map(|has| {
        if has {
            CodexPoolState::Available
        } else {
            CodexPoolState::Exhausted
        }
    })
}

/// From an `account/rateLimits/read` result, read the way codex-acp reads it
/// (`src/AccountQuota.ts`). `snapshot` is the bucket the windows come from.
pub(crate) fn extras_from_rate_limits(result: &Value, snapshot: &Value) -> QuotaExtras {
    let direct = present(result, "rateLimits");
    let buckets: Vec<(&str, &Value)> = present(result, "rateLimitsByLimitId")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter(|(_, bucket)| bucket.is_object())
        .map(|(id, bucket)| (text(bucket, "limitId").unwrap_or(id), bucket))
        .collect();
    // The single-bucket view wins over the buckets.
    let all: Vec<&Value> = buckets
        .iter()
        .map(|(_, bucket)| *bucket)
        .chain(direct)
        .collect();
    let merged = |key: &str| all.iter().rev().find_map(|bucket| present(bucket, key));
    let reached = |reasons: [&str; 2]| {
        all.iter()
            .filter_map(|bucket| text(bucket, "rateLimitReachedType"))
            .any(|reason| reasons.contains(&reason))
    };

    let is_main = text(snapshot, "limitId").map_or_else(
        || {
            buckets
                .iter()
                .find(|(_, bucket)| std::ptr::eq(*bucket, snapshot))
                .is_none_or(|(id, _)| *id == "codex")
        },
        |id| id == "codex",
    );
    let allowed = result
        .get("ordinaryUsageAllowed")
        .and_then(Value::as_bool)
        .filter(|_| is_main);
    let pool_state = if text(snapshot, "rateLimitReachedType") == Some("rate_limit_reached") {
        Some(CodexPoolState::Exhausted)
    } else {
        allowed.map(|allowed| {
            if allowed {
                CodexPoolState::Available
            } else {
                CodexPoolState::Exhausted
            }
        })
    };

    let cap_reached = merged("spendControlReached").and_then(Value::as_bool) == Some(true);
    let blocked = cap_reached
        || reached([
            "workspace_owner_credits_depleted",
            "workspace_member_credits_depleted",
        ])
        || reached([
            "workspace_owner_usage_limit_reached",
            "workspace_member_usage_limit_reached",
        ]);
    let credits = merged("credits").filter(|credits| credits.is_object());
    let cap = merged("individualLimit").filter(|cap| cap.is_object());
    if credits.is_none() && cap.is_none() && !blocked {
        return QuotaExtras {
            pool_state,
            credits: None,
        };
    }
    let unlimited = credits.is_some_and(|credits| flag(credits, "unlimited"));
    QuotaExtras {
        pool_state,
        credits: Some(CodexCredits {
            state: credits_state(
                blocked,
                credits.map(|credits| unlimited || flag(credits, "hasCredits")),
            ),
            unlimited,
            balance: credits
                .filter(|_| !unlimited)
                .and_then(|credits| amount(credits, "balance")),
            spend_cap: cap.map(|cap| CodexSpendCap {
                unit: if text(cap, "unit") == Some("usd") {
                    "USD"
                } else {
                    "credits"
                }
                .to_string(),
                used: amount(cap, "used"),
                limit: amount(cap, "limit"),
                resets_at: resets_at_iso(cap.get("resetsAt")),
                reached: cap_reached,
            }),
        }),
    }
}

fn pool<'a>(params: &'a Value, id: &str) -> Option<&'a Value> {
    params
        .get("pools")?
        .as_array()?
        .iter()
        .find(|pool| text(pool, "poolId") == Some(id))
}

fn pool_state(pool: &Value) -> Option<CodexPoolState> {
    Some(match text(pool, "state")? {
        "available" => CodexPoolState::Available,
        "exhausted" => CodexPoolState::Exhausted,
        _ => CodexPoolState::Unavailable,
    })
}

/// From an ACP `quota/status_update`. The adapter leaves the balance out for
/// unlimited credits, so that is not known here.
pub(crate) fn extras_from_quota(params: &Value) -> QuotaExtras {
    let credits = pool(params, "credits").map(|pool| {
        let meter = |id: &str| {
            pool.get("meters")?
                .as_array()?
                .iter()
                .find(|meter| text(meter, "meterId") == Some(id))
        };
        CodexCredits {
            state: pool_state(pool),
            unlimited: false,
            balance: meter("balance").and_then(|meter| amount(meter, "remaining")),
            spend_cap: meter("spend_cap").map(|cap| CodexSpendCap {
                unit: text(cap, "unit").unwrap_or("credits").to_string(),
                used: amount(cap, "used"),
                limit: amount(cap, "limit"),
                resets_at: text(cap, "resetsAt").map(str::to_string),
                reached: text(cap, "status") == Some("exceeded"),
            }),
        }
    });
    QuotaExtras {
        pool_state: pool(params, "codex").and_then(pool_state),
        credits,
    }
}

/// What a running agent's report leaves known. An agent that never read the
/// account reports only what its turns carried, so what it leaves out stays
/// as it was. `same_windows`: the windows did not change, so a pool state
/// read before still holds.
pub(crate) fn merge_live(
    previous: Option<&CodexAccountUsage>,
    live: QuotaExtras,
    same_windows: bool,
) -> QuotaExtras {
    let Some(previous) = previous else {
        return live;
    };
    let credits = match (live.credits, &previous.credits) {
        (Some(mut credits), Some(known)) => {
            credits.unlimited = known.unlimited && credits.balance.is_none();
            Some(credits)
        }
        (live, known) => live.or_else(|| known.clone()),
    };
    QuotaExtras {
        pool_state: live
            .pool_state
            .or(previous.pool_state.filter(|_| same_windows)),
        credits,
    }
}

/// Unix seconds of an ISO-8601 reset time.
#[must_use]
pub fn reset_secs(reset: Option<&str>) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(reset?)
        .ok()
        .map(|at| at.timestamp())
}

#[cfg(test)]
#[path = "quota_tests.rs"]
mod tests;
