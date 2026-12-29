#![allow(clippy::unwrap_used, clippy::expect_used)]
use agent_client_protocol::schema::v1::InitializeRequest;
use agent_client_protocol::schema::ProtocolVersion;

use super::super::command_loop::initialize_message;
use super::*;
use crate::acp::client::client_capabilities;
use crate::acp::session_persistence::{PersistedEventRecord, SESSION_SCHEMA_VERSION};

/// What the CI job "Claude asks first" gives the real adapter.
const PINNED: &str = include_str!("ask_rules_options.json");

fn profile(config_id: &str) -> AgentRuntimeProfile {
    AgentRuntimeProfile::resolve(&AgentConfig {
        config_id: Some(config_id.to_string()),
        name: "agent".to_string(),
        command: "agent".to_string(),
        args: Vec::new(),
        env: HashMap::new(),
        allow_terminal: false,
    })
}

fn meta_text(profile: &AgentRuntimeProfile, rules: AskRules) -> Option<String> {
    session_meta(profile, rules, None).map(|meta| serde_json::to_string(&meta).unwrap())
}

#[test]
fn the_options_are_the_ones_the_adapter_job_uses() {
    let pinned: Value = serde_json::from_str(PINNED).unwrap();
    let claude = profile("acp-registry:claude-acp");
    for (name, rules) in [
        ("noTimers", AskRules::NoTimers),
        ("all", AskRules::All),
        ("allButEdits", AskRules::AllButEdits),
    ] {
        let meta = session_meta(&claude, rules, None).unwrap();
        let options = &meta["claudeCode"]["options"];
        assert_eq!(options["settings"], pinned[name]["settings"], "{name}");
        assert_eq!(options["thinking"]["display"], "summarized", "{name}");
        assert_eq!(options.as_object().unwrap().len(), 2, "{name}");
    }
}

/// What the adapter does may depend on it: this one opens a session for each
/// native sub-agent, for example.
#[test]
fn the_adapter_job_declares_the_capabilities_of_the_host() {
    let pinned = include_str!("ask_rules_capabilities.json");
    let pinned: Value = serde_json::from_str(pinned).unwrap();
    let request =
        InitializeRequest::new(ProtocolVersion::V1).client_capabilities(client_capabilities(false));
    let message = initialize_message(&request, true).unwrap();
    let params = serde_json::to_value(&message.params).unwrap();
    assert_eq!(params["clientCapabilities"], pinned);
}

/// A chat that is no member's is opened as before there were rules, to the byte.
#[test]
fn an_ordinary_chat_is_opened_as_before() {
    // Through `Value`, whose key order follows a feature of `serde_json`.
    let before: Value = serde_json::from_str(
        r#"{"claudeCode":{"options":{"thinking":{"type":"adaptive","display":"summarized"}}}}"#,
    )
    .unwrap();
    let claude = profile("acp-registry:claude-acp");
    assert_eq!(meta_text(&claude, AskRules::None), Some(before.to_string()));
    for rules in [AskRules::None, AskRules::NoTimers, AskRules::All] {
        assert_eq!(meta_text(&profile("acp-registry:codex-acp"), rules), None);
    }
}

/// A headless session loads none of the user's settings, so it needs no rules.
#[test]
fn a_headless_session_keeps_its_own_options() {
    let claude = profile("acp-registry:claude-acp");
    let allowlist = ToolAllowlist::default();
    let expected = with_headless_options(summarized_thinking_meta(), &allowlist);
    assert_eq!(
        session_meta(&claude, AskRules::All, Some(&allowlist)),
        Some(expected)
    );
}

/// Claude asks about what an ask rule names in every mode, also in `auto`,
/// where it judges the rest itself.
#[test]
fn every_mode_asks_and_two_leave_edits_alone() {
    let rules = |mode| AskRules::for_mode("claude-acp", mode);
    for mode in [
        None,
        Some("default"),
        Some("dontAsk"),
        Some("plan"),
        Some("bypassPermissions"),
        Some("new-one"),
    ] {
        assert_eq!(rules(mode), AskRules::All, "{mode:?}");
    }
    assert_eq!(rules(Some("acceptEdits")), AskRules::AllButEdits);
    assert_eq!(rules(Some("auto")), AskRules::AllButEdits);
}

#[test]
fn the_log_gets_no_name_of_what_runs() {
    let work = BackgroundWork {
        commands: vec!["secret-name".to_string()],
        ..BackgroundWork::default()
    };
    let logged = format!("{:?}", NoAskRules::Working(work));
    assert!(logged.contains("commands: 1"), "{logged}");
    assert!(!logged.contains("secret"), "{logged}");
}

/// From the moment the host's own reopen is admitted, before the agent hears of
/// it. Someone who only opens the chat changes nothing.
#[test]
fn nobody_knows_the_rules_while_the_host_reopens_a_session() {
    let state = Arc::new(Mutex::new(DriverState::new()));
    state
        .lock()
        .set_session_root("chat".to_string(), "/".into());
    let opened = OpenedWith {
        rules: AskRules::All,
        directories: vec!["/work".into()],
    };
    state.lock().set_opened_with("chat", opened.clone());
    let opens = ReopenReservation::try_new(state.clone(), "chat".to_string()).unwrap();
    assert_eq!(state.lock().opened_with("chat"), opened);

    let reopen = || HeldReopen::try_new(state.clone(), "chat".to_string()).unwrap();
    let (first, second) = (reopen(), reopen());
    drop((opens, second));
    assert_eq!(state.lock().opened_with("chat"), OpenedWith::default());
    // One that never reached the agent changed nothing.
    drop(first);
    assert_eq!(state.lock().opened_with("chat"), opened);
}

#[test]
fn a_session_that_is_closing_did_not_refuse_the_rules() {
    let why = |error: &str| NoAskRules::from(error.to_string());
    let closing = "ACP_SESSION_CLOSING: this chat is being closed or deleted.";
    assert_eq!(why(closing), NoAskRules::Reopening);
    assert_eq!(
        why("ACP_REOPEN_TURN_ACTIVE: session s"),
        NoAskRules::Reopening
    );
    assert_eq!(why("ACP_CHAT_MOVING: session s"), NoAskRules::Reopening);
    let failed = "the agent did not answer";
    assert_eq!(why(failed), NoAskRules::NotReopened(failed.to_string()));
}

/// The turn may be stopped before the agent answers the reopen, and then this
/// is all that brings the pick back.
#[tokio::test]
async fn what_a_reopen_brings_back_is_the_latest_pick_not_the_record() {
    let root = tempfile::tempdir().unwrap();
    let store = SessionPersistence::open(root.path().join("sessions"));
    let store = store.await.unwrap();
    let registration = SessionRegistration {
        session_id: "chat".to_string(),
        cwd: root.path().to_path_buf(),
        ..Default::default()
    };
    store.register_session(registration).await.unwrap();
    let option = |id: &str, value: &str| {
        let offered = json!([{"value": value, "name": value}]);
        json!({"id": id, "name": id, "type": "select", "currentValue": value, "options": offered})
    };
    let options = json!([option("effort", "low"), option("fast", "off")]);
    let record = PersistedEventRecord {
        schema_version: SESSION_SCHEMA_VERSION,
        session_id: "chat".to_string(),
        seq: 1,
        type_: "config_options_update".to_string(),
        recorded_at: 1,
        payload: json!({"agentId": "a", "sessionId": "chat", "configOptions": options}),
    };
    store.enqueue_event(record).unwrap();
    store.flush_session("chat").await.unwrap();

    let acp = AcpManager::with_persistence(vec![], store);
    let (agent, chat) = (AgentId("a".to_string()), SessionId("chat".to_string()));
    let mark = acp.begin_in_place(&agent, &chat).unwrap();
    assert!(acp
        .reopen_gates
        .note_pick(&agent, &chat, "effort", &json!("high")));
    acp.note_lost(&chat, &mark.picks).await.unwrap();
    let kept = acp.controls_of(&chat).await.unwrap().unwrap();
    let kept = kept.config_options.unwrap();
    let values = [&kept[0]["currentValue"], &kept[1]["currentValue"]];
    assert_eq!(values, [&json!("high"), &json!("off")]);
}
