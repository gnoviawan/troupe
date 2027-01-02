use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use serde_json::json;

use super::*;
use crate::acp::codex_accounts::quota::CodexPoolState;
use crate::acp::codex_accounts::usage::{usage_from_rate_limits, ProbeVerdict};
use crate::acp::codex_agent::{CodexLaunchAuth, CodexUsageProbe};

const READ_AT: i64 = 1_800_000_000;

fn kept(primary: serde_json::Value, secondary: serde_json::Value) -> CodexAccountUsage {
    usage_from_rate_limits(
        "a",
        &json!({ "rateLimits": { "primary": primary, "secondary": secondary } }),
        READ_AT * 1000,
    )
}

fn failed_after(secs: i64) -> CodexAccountUsage {
    CodexAccountUsage::status_only("a", CodexUsageStatus::Error, "x", (READ_AT + secs) * 1000)
}

#[test]
fn a_read_is_kept_while_one_of_its_windows_is_open() {
    let usage = kept(
        json!({ "usedPercent": 100, "resetsAt": READ_AT + 600 }),
        json!({ "usedPercent": 50, "resetsAt": READ_AT + 1200 }),
    );
    assert!(still_good(&usage, &failed_after(900)));
    assert!(!still_good(&usage, &failed_after(1200)));
}

#[test]
fn a_window_without_a_reset_is_kept_for_its_length() {
    let usage = kept(
        json!({ "usedPercent": 100, "windowDurationMins": 60 }),
        serde_json::Value::Null,
    );
    assert!(still_good(&usage, &failed_after(3000)));
    assert!(!still_good(&usage, &failed_after(3600)));
}

#[test]
fn a_login_without_plan_limits_replaces_the_read() {
    let usage = kept(json!({ "usedPercent": 10 }), serde_json::Value::Null);
    let none = usage_from_verdict("a", ProbeVerdict::NoPlanLimits, READ_AT * 1000 + 1);
    assert!(!still_good(&usage, &none));
}

struct Rising(AtomicU32);

#[async_trait::async_trait]
impl CodexUsageProbe for Rising {
    async fn probe(&self, _home: &Path) -> ProbeVerdict {
        let percent = 50 + 50 * self.0.fetch_add(1, Ordering::SeqCst).min(1);
        ProbeVerdict::Limits(json!({ "rateLimits": { "primary": { "usedPercent": percent } } }))
    }
}

#[tokio::test]
async fn a_fresh_read_passes_the_probe_interval() {
    let dir = tempfile::tempdir().unwrap();
    let mut service = CodexAgentService::with_logins_for_test(dir.path(), &[]);
    service.set_usage_probe_for_test(Arc::new(Rising(AtomicU32::new(0))));
    let id = service.insert_profile("Work").unwrap().id;
    assert!(service.cached_usage(&id).is_none());
    service.accounts_usage(true).await.unwrap();
    let before = service.cached_usage(&id).unwrap();
    let fresh = service.fresh_usage(&id).await.unwrap();
    assert_eq!(fresh.windows[0].percent, 100.0);
    assert!(fresh.checked_at > before.checked_at);
    assert_eq!(service.cached_usage(&id), Some(fresh));
}

#[test]
fn a_live_report_carries_credits_and_the_pool_state() {
    let service = CodexAgentService::without_host_state();
    let agent = crate::acp::AgentId::new();
    service.note_live_agent(&agent, &CodexLaunchAuth::Account("a".into()));
    let credits = |state: &str| json!({ "poolId": "credits", "state": state, "meters": [] });
    assert!(service
        .take_live_quota(&agent, &json!({ "pools": [credits("available")] }))
        .is_none());
    let plan = json!({ "poolId": "codex", "state": "exhausted", "meters": [
        { "meterId": "primary", "usedPercent": 100, "window": "PT5H", "resetsAt": "2099-01-01T00:00:00Z" }
    ] });
    let report = json!({ "pools": [plan, credits("available")] });
    let usage = service.take_live_quota(&agent, &report).unwrap();
    assert_eq!(usage.pool_state, Some(CodexPoolState::Exhausted));
    assert!(usage.credits_cover());
    assert!(service.take_live_quota(&agent, &report).is_none());

    // Only the credits changed.
    let spent = service
        .take_live_quota(&agent, &json!({ "pools": [plan, credits("exhausted")] }))
        .unwrap();
    assert!(!spent.credits_cover());
    let alone = service
        .take_live_quota(&agent, &json!({ "pools": [credits("available")] }))
        .unwrap();
    assert_eq!(alone.windows, spent.windows);
    assert_eq!(alone.pool_state, Some(CodexPoolState::Exhausted));
}
