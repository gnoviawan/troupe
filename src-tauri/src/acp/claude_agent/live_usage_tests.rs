use std::path::Path;
use std::sync::Arc;

use serde_json::json;

use super::super::{ClaudeUsageProbe, SystemClaudeUsageProbe};
use super::*;
use crate::acp::claude_accounts::usage::parse_probe_output;

const GOOD: &str = r#"{"subscription_type":"pro","rate_limits_available":true,"rate_limits":{"five_hour":{"utilization":10,"resets_at":"2099-01-01T00:00:00Z"},"seven_day":{"utilization":30,"resets_at":"2099-01-05T00:00:00Z"}}}"#;
const UNREAD: &str =
    r#"{"subscription_type":"pro","rate_limits_available":true,"rate_limits":null}"#;

struct Probe {
    answer: parking_lot::Mutex<&'static str>,
    gate: tokio::sync::Semaphore,
}

#[async_trait::async_trait]
impl ClaudeUsageProbe for Probe {
    async fn probe(&self, _: Option<&Path>) -> Result<String, String> {
        self.gate.acquire().await.unwrap().forget();
        Ok((*self.answer.lock()).to_string())
    }
}

fn host(permits: usize) -> (tempfile::TempDir, ClaudeAgentService, Arc<Probe>) {
    let dir = tempfile::tempdir().unwrap();
    let mut service = ClaudeAgentService::with_logins_for_test(dir.path(), &[]);
    let probe = Arc::new(Probe {
        answer: parking_lot::Mutex::new(GOOD),
        gate: tokio::sync::Semaphore::new(permits),
    });
    service.set_usage_probe_for_test(probe.clone());
    (dir, service, probe)
}

fn session(percent: f64) -> Vec<ClaudeUsageWindow> {
    vec![ClaudeUsageWindow {
        kind: "session".into(),
        group: Some("session".into()),
        scope: None,
        percent,
        resets_at: Some("2099-01-01T00:00:00Z".into()),
        severity: None,
    }]
}

fn signed_in(kind: LiveAuthKind) -> LiveAuth {
    LiveAuth::SignedIn {
        kind,
        plan: Some("max"),
    }
}

fn age(service: &ClaudeAgentService, minutes: i64) {
    let mut entries = service.usage.entries.lock();
    let read = entries.get_mut("default").unwrap().last.as_mut().unwrap();
    read.attempted_at -= minutes * 60_000;
    read.probed_at -= minutes * 60_000;
    read.usage.checked_at -= minutes * 60_000;
}

#[tokio::test]
async fn limits_that_were_not_read_keep_the_last_good_read() {
    let (_dir, service, probe) = host(10);
    service.accounts_usage(false).await.unwrap();
    age(&service, 6);
    *probe.answer.lock() = UNREAD;
    let usage = service.accounts_usage(false).await.unwrap();
    assert_eq!(usage[0].status, ClaudeUsageStatus::Ok);
    assert_eq!(usage[0].windows.len(), 2);
}

#[tokio::test]
async fn a_live_report_does_not_put_off_the_next_probe() {
    let (_dir, service, probe) = host(10);
    let first = service.accounts_usage(false).await.unwrap().remove(0);
    let Some(LiveChange::Usage(live)) = service.take_live_quota("default", session(50.0), None)
    else {
        panic!("the report changed the usage");
    };
    assert!(live.checked_at > first.checked_at);
    assert_eq!(live.subscription_type.as_deref(), Some("pro"));
    assert_eq!(
        service.take_live_quota("default", session(50.0), None),
        None
    );

    age(&service, 6);
    service
        .take_live_quota("default", session(60.0), None)
        .unwrap();
    *probe.answer.lock() = UNREAD;
    let usage = service.accounts_usage(false).await.unwrap();
    assert_eq!(usage[0].windows[0].percent, 60.0, "a failed probe keeps it");
    assert_eq!(probe.gate.available_permits(), 8, "the probe ran again");
}

#[tokio::test]
async fn a_report_before_any_read_is_completed_by_the_next_read() {
    let (_dir, service, _probe) = host(10);
    let auth = Some(signed_in(LiveAuthKind::Account));
    let Some(LiveChange::Usage(live)) = service.take_live_quota("default", session(50.0), auth)
    else {
        panic!("the report is new");
    };
    assert_eq!(live.subscription_type.as_deref(), Some("max"));
    let usage = service.accounts_usage(false).await.unwrap();
    assert_eq!(usage[0].windows.len(), 2);
}

#[tokio::test]
async fn a_report_during_a_probe_outlives_it() {
    let (_dir, service, probe) = host(0);
    let report = async {
        while service.usage.entries.lock().is_empty() {
            tokio::task::yield_now().await;
        }
        service
            .take_live_quota("default", session(50.0), None)
            .unwrap();
        probe.gate.add_permits(1);
    };
    let (usage, ()) = tokio::join!(service.accounts_usage(false), report);
    let usage = usage.unwrap();
    let percents: Vec<f64> = usage[0].windows.iter().map(|w| w.percent).collect();
    assert_eq!(percents, vec![50.0, 30.0]);
}

#[tokio::test]
async fn a_lost_or_changed_login_drops_the_cached_read() {
    let (_dir, service, _probe) = host(10);
    let account = signed_in(LiveAuthKind::Account);
    let dropped = Some(LiveChange::Invalidated("default".into()));
    assert_eq!(
        service.take_live_auth("default", None, LiveAuth::SignedOut),
        None
    );

    service.accounts_usage(false).await.unwrap();
    assert_eq!(service.take_live_auth("default", None, account), None);
    assert_eq!(
        service.take_live_auth("default", Some(account), account),
        None
    );
    assert_eq!(
        service.take_live_auth("default", Some(account), LiveAuth::SignedOut),
        dropped
    );
    assert!(service.usage.read("default").is_none());

    service.accounts_usage(false).await.unwrap();
    let key = signed_in(LiveAuthKind::ApiKey);
    assert_eq!(
        service.take_live_quota("default", session(90.0), Some(key)),
        None
    );
    assert_eq!(
        service.take_live_auth("default", Some(account), key),
        dropped
    );
}

#[tokio::test]
async fn the_probe_passes_model_scoped_windows_on() {
    let root = tempfile::tempdir().unwrap();
    let sdk = root
        .path()
        .join("claude-acp/node_modules/@anthropic-ai/claude-agent-sdk");
    std::fs::create_dir_all(&sdk).unwrap();
    let usage = json!({ "subscription_type": "max", "rate_limits_available": true, "rate_limits": {
        "seven_day": { "utilization": 45, "resets_at": null },
        "model_scoped": [{ "display_name": "Fable", "utilization": 67, "resets_at": null }] } });
    std::fs::write(
        sdk.join("sdk.mjs"),
        format!(
            "export const query = () => ({{ initializationResult: async () => ({{}}), \
             usage_EXPERIMENTAL_MAY_CHANGE_DO_NOT_RELY_ON_THIS_API_YET: async () => ({usage}) }})"
        ),
    )
    .unwrap();
    let probe = SystemClaudeUsageProbe {
        install_root: Some(root.path().to_path_buf()),
    };
    let output = match probe.probe(None).await {
        Err(error) if error == "Node.js is not installed" => return,
        output => output.unwrap(),
    };
    let usage = parse_probe_output("a1", &output, 0);
    assert_eq!(usage.windows.len(), 2, "{output}");
    assert_eq!(usage.windows[1].scope.as_deref(), Some("Fable"));
}
