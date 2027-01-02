//! The host's half of `codex_contract.json`. The CI job "Codex contract"
//! (`scripts/ci/codex-contract`) holds the real adapter to the same values.

use agent_client_protocol::v1::schema::{EnvVariable, McpServer, McpServerStdio};
use agent_client_protocol::Error;
use serde_json::{json, Value};

use super::*;
use crate::acp::approval_reach::{mode_reach_on, ASKS, NEVER_ASKS};
use crate::acp::codex_agent::CODEX_ACP_CONFIG_ID;
use crate::acp::vendor::{Adapter, Setup};

fn contract() -> Value {
    serde_json::from_str(include_str!("codex_contract.json")).unwrap()
}

fn word(key: &str) -> String {
    contract()[key].as_str().unwrap().to_string()
}

fn code(key: &str) -> i32 {
    contract()[key].as_i64().unwrap() as i32
}

fn config() -> AgentConfig {
    AgentConfig {
        config_id: Some(CODEX_ACP_CONFIG_ID.to_string()),
        name: "Codex".to_string(),
        command: "npx".to_string(),
        args: Vec::new(),
        env: HashMap::new(),
        allow_terminal: false,
    }
}

fn adapter(home: &std::path::Path) -> (Adapter, Value) {
    let mut server = McpServer::Stdio(McpServerStdio::new("codex", "npx").env(vec![
        EnvVariable::new("CODEX_HOME", home.to_string_lossy()),
        EnvVariable::new("CODEX_CONFIG", "{}"),
    ]));
    let adapter = Setup::of(&config(), false, false)
        .unwrap()
        .start(&mut server);
    let McpServer::Stdio(stdio) = server else {
        unreachable!()
    };
    let merged = stdio.env.iter().find(|v| v.name == "CODEX_CONFIG").unwrap();
    (adapter, serde_json::from_str(&merged.value).unwrap())
}

fn call(method: &str, params: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params })
}

fn from_agent(adapter: &mut Adapter, frame: Value) -> Value {
    adapter.agent_sent(frame).host.remove(0)["params"].take()
}

#[test]
fn the_host_reads_the_errors_of_the_contract() {
    let spent = codex_quota_error::prompt_error(Error::new(code("quotaExceeded"), "spent"), true);
    assert_eq!(spent.data.unwrap()["errorKind"], "quota_exhausted");

    let lost = session_ext::reopen_error(Error::new(code("sessionNotFound"), "gone"));
    assert!(lost.starts_with(ACP_RESOURCE_NOT_FOUND_PREFIX), "{lost}");

    for key in ["activeWriter", "providerMismatch"] {
        let error = Error::new(-32600, "refused").data(json!({ "reason": word(key) }));
        let tagged = session_ext::reopen_error(error);
        assert!(tagged_reopen_error(&tagged).is_some(), "{key}: {tagged}");
    }
}

#[test]
fn the_host_rates_each_mode_and_reads_the_quota_pool() {
    let reaches: Vec<u8> = contract()["modes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|mode| mode_reach_on(CODEX_ACP_CONFIG_ID, mode.as_str().unwrap()))
        .collect();
    // The contract lists them from the strictest to the widest.
    assert_eq!(reaches.first(), Some(&ASKS));
    assert_eq!(reaches.last(), Some(&NEVER_ASKS));
    assert!(reaches.windows(2).all(|pair| pair[0] < pair[1]));

    let quota = json!({ "pools": [{ "poolId": word("quotaPool"),
        "meters": [{ "meterId": "primary", "usedPercent": 100, "window": "PT5H" }] }] });
    let windows = crate::acp::codex_accounts::usage::windows_from_quota(&quota, None);
    assert_eq!(windows.len(), 1);
}

#[test]
fn the_host_asks_for_a_helper_session_as_the_contract_says() {
    let state = Mutex::new(DriverState::new());
    session_ext::prepare(&state, &config());
    let offered = json!({ "agentCapabilities": { "sessionCapabilities": {
        "_meta": { "ephemeral": {} } } } });
    session_ext::negotiate(&state, &mut AgentCapabilities::default(), &offered);
    let meta = session_ext::new_session_meta(None, &state, true).unwrap();
    assert_eq!(Value::Object(meta), contract()["ephemeralMeta"]);
}

#[test]
fn the_wire_adapter_speaks_the_contract() {
    let home = tempfile::tempdir().unwrap();
    let (mut adapter, merged) = adapter(home.path());
    assert_eq!(merged, contract()["config"]);

    let steer = call(
        "_session/steering",
        json!({ "sessionId": "s", "prompt": [] }),
    );
    let steer = adapter.host_sent(steer).agent.remove(0);
    assert_eq!(steer["params"]["_meta"], contract()["steerMeta"]);

    let update = json!({ "sessionUpdate": "tool_call", "toolCallId": "c", "kind": "execute",
        "title": "notes: save", "_meta": { word("mcpCallMeta"): true } });
    let frame = json!({ "jsonrpc": "2.0", "method": "session/update",
        "params": { "sessionId": "s", "update": update } });
    assert_eq!(from_agent(&mut adapter, frame)["update"]["kind"], "other");

    let asked = call(
        "session/request_permission",
        json!({ "sessionId": "s", "options": [],
            "toolCall": { "toolCallId": "unseen", "kind": "execute" },
            "_meta": { word("mcpApprovalMeta"): true } }),
    );
    assert_eq!(from_agent(&mut adapter, asked)["toolCall"]["kind"], "other");

    let form = call(
        "elicitation/create",
        json!({ "sessionId": "s", "mode": "form", "message": "Which?",
            "_meta": { "codex": { "delivery": word("asyncDelivery") } },
            "requestedSchema": { "type": "object", "properties": {
                "q": { "type": "string", "title": "Which?",
                    "_meta": { "codex": { "isOther": true, "isSecret": false } },
                    "oneOf": [{ "const": "Left", "title": "Left" }] },
                "q_note": { "type": "string", "title": "Note",
                    "_meta": { "codex": { "questionId": "q", "role": word("noteRole") } } } } } }),
    );
    let form = from_agent(&mut adapter, form);
    assert!(form["requestedSchema"]["properties"]["q_custom"].is_object());
    assert!(outliving::is_async(form["_meta"].as_object()));
}
