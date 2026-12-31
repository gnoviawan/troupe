use agent_client_protocol::JsonRpcMessage as _;
use serde_json::json;

use super::*;
use crate::acp::codex_agent::CodexLaunchAuth;
use crate::web::sink::AcpEvent;

#[derive(Default)]
struct Recorder(parking_lot::Mutex<Vec<(Option<String>, String, Value)>>);

impl EventSink for Recorder {
    fn emit(&self, event: &AcpEvent) {
        self.0.lock().push((
            event.sid.clone(),
            event.type_.to_string(),
            event.payload.clone(),
        ));
    }
}

#[test]
fn a_quota_report_reaches_the_clients_once_per_change() {
    let codex = CodexAgentService::without_host_state();
    let agent = AgentId::new();
    codex.note_live_agent(&agent, &CodexLaunchAuth::Account("ab12".into()));
    let recorder = Arc::new(Recorder::default());
    let sinks: Vec<Arc<dyn EventSink>> = vec![recorder.clone()];
    let params = json!({ "pools": [{ "poolId": "codex", "meters": [
        { "meterId": "primary", "usedPercent": 84, "window": "PT5H" }
    ] }] });
    assert!(QuotaStatusUpdate::matches_method("quota/status_update"));
    let update = QuotaStatusUpdate::parse_message("quota/status_update", &params).unwrap();
    deliver_quota(&codex, &sinks, &agent, &update);
    deliver_quota(&codex, &sinks, &agent, &update);

    let events = recorder.0.lock();
    assert_eq!(events.len(), 1);
    let (sid, kind, payload) = &events[0];
    assert_eq!((sid, kind.as_str()), (&None, "acp:codex_usage_update"));
    assert_eq!(payload["usage"]["accountId"], "ab12");
    assert_eq!(payload["usage"]["windows"][0]["percent"], 84.0);
}
