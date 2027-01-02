//! `agy acp` failure messages, failed moves and resumes after a host restart,
//! through the real command loop.

use agent_client_protocol::v1::schema::StopReason;

use super::*;
use crate::acp::antigravity_agent::AntigravityLaunchAuth;
use crate::acp::antigravity_limit::ModelGroup;
use crate::acp::claude_limit::schedule::{Schedule, ScheduledResume};
use crate::acp::oneshot::{OneShotError, OneShotRequest, OneShotSession};

const ANCHOR: &str = "        if text == \"ok\":\n";

/// `script:<json>` answers with the given chunks, then `stop`. With
/// `cancel` it waits for `session/cancel` first.
const SCRIPT: &str = r#"        if text.startswith("script:"):
            plan = json.loads(text[len("script:"):])
            sid = msg["params"]["sessionId"]
            for item in plan["chunks"]:
                if item == "<tool>":
                    send({"jsonrpc": "2.0", "method": "session/update", "params": {
                        "sessionId": sid, "update": {"sessionUpdate": "tool_call",
                        "toolCallId": "t1", "status": "completed", "title": "Read", "kind": "read"}}})
                else:
                    chunk(item, sid)
            if plan.get("cancel"):
                held = rid
            else:
                send({"jsonrpc": "2.0", "id": rid,
                      "result": {"stopReason": plan.get("stop", "end_turn")}})
        elif text == "ok":
"#;

const CANCEL: &str = "    elif method == \"session/cancel\":\n";
const HELD_CANCEL: &str = r#"    elif method == "session/cancel" and held is not None:
        send({"jsonrpc": "2.0", "id": held, "result": {"stopReason": "end_turn"}})
        held = None
    elif method == "session/cancel":
"#;

const QUOTA: &str = "\n⚠ You've reached your quota limit. Resets in 2h30m.\n";
const EXPIRED: &str = "\n⚠ Authentication expired. Please log back in.\n";
const BROKEN: &str = "\n⚠ Agent execution terminated due to error.\n";

fn scripted(host: &Host) {
    assert!(MOCK_AGENT.contains(ANCHOR) && MOCK_AGENT.contains(CANCEL));
    let agent = MOCK_AGENT
        .replacen("\nhung = None\n", "\nhung = None\nheld = None\n", 1)
        .replace(ANCHOR, SCRIPT)
        .replace(CANCEL, HELD_CANCEL);
    std::fs::write(host.dir.path().join("mock_agent.py"), agent).unwrap();
}

fn script(plan: Value) -> String {
    format!("script:{plan}")
}

async fn start(
    host: &Host,
    agent: &AgentId,
    chat: &SessionId,
    text: String,
) -> crate::acp::manager::StartedPrompt {
    host.acp
        .start_prompt(
            agent,
            chat.clone(),
            vec![ContentBlock::Text(TextContent::new(text))],
            None,
            Some(Box::new(|| {})),
        )
        .await
        .unwrap()
}

async fn turn(
    host: &Host,
    agent: &AgentId,
    chat: &SessionId,
    plan: Value,
) -> Result<StopReason, String> {
    let started = start(host, agent, chat, script(plan)).await;
    host.acp.wait_prompt(started).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn failure_messages_of_agy_acp_end_the_turn_as_errors() {
    let Some(python) = find_python() else {
        return;
    };
    let Some(host) = Host::start(&["default", "Work"], "Work").await else {
        return;
    };
    host.acp.antigravity_agent().set_auto_switch(false).unwrap();
    scripted(&host);
    let (agent, chat) = host
        .open_chat_with(python, &[("MOCK_MODEL", "gemini-4-neon;gemini-4-neon")])
        .await;

    assert_eq!(
        turn(&host, &agent, &chat, json!({ "chunks": [EXPIRED] })).await,
        Err("Authentication required".to_string())
    );
    assert_eq!(
        turn(
            &host,
            &agent,
            &chat,
            json!({ "chunks": ["Partial.", BROKEN] })
        )
        .await,
        Err("Agent execution terminated due to error.".to_string())
    );
    for plan in [
        json!({ "chunks": [BROKEN, "All good now."] }),
        json!({ "chunks": [QUOTA, "<tool>"] }),
        json!({ "chunks": ["\n⚠ Mind the gap.\n"] }),
    ] {
        assert_eq!(
            turn(&host, &agent, &chat, plan.clone()).await,
            Ok(StopReason::EndTurn),
            "{plan}"
        );
    }
    assert_eq!(
        turn(
            &host,
            &agent,
            &chat,
            json!({ "chunks": [QUOTA], "stop": "cancelled" })
        )
        .await,
        Ok(StopReason::Cancelled)
    );

    // A cancel the agent answers with `end_turn` stays a normal end.
    let started = start(
        &host,
        &agent,
        &chat,
        script(json!({ "chunks": ["held-marker", QUOTA], "cancel": true })),
    )
    .await;
    host.log_until(&chat, |records| {
        texts(records, "message_chunk")
            .iter()
            .any(|text| text.contains("held-marker"))
    })
    .await;
    host.acp.cancel_prompt(&agent, chat.clone()).await.unwrap();
    assert_eq!(host.acp.wait_prompt(started).await, Ok(StopReason::EndTurn));

    let limit = host.acp.antigravity_limit().unwrap();
    assert!(limit.limited_until().is_empty());
    let error = turn(&host, &agent, &chat, json!({ "chunks": [QUOTA] }))
        .await
        .unwrap_err();
    assert_eq!(
        error,
        "ACP_PROVIDER_QUOTA_EXCEEDED: Antigravity reached its usage limit"
    );
    let deadline = tokio::time::Instant::now() + WAIT;
    while limit.limited_until().is_empty() {
        assert!(tokio::time::Instant::now() < deadline, "no limit recorded");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let work = &host.accounts["Work"];
    let until = limit.limited_for(Some(ModelGroup::Gemini))[work];
    let left = until.duration_since(SystemTime::now()).unwrap().as_secs();
    assert!((8_900..=9_000).contains(&left), "{left}");
    assert!(limit.limited_for(Some(ModelGroup::ThirdParty)).is_empty());
    let _ = host.acp.kill(&agent).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_one_shot_turn_with_an_expired_login_needs_a_sign_in() {
    let Some(python) = find_python() else {
        return;
    };
    let Some(host) = Host::start(&["default", "Work"], "Work").await else {
        return;
    };
    scripted(&host);
    let script_path = host.dir.path().join("mock_agent.py");
    let mut session = OneShotSession::start(
        &host.acp,
        OneShotRequest {
            config: AgentConfig {
                config_id: Some(ANTIGRAVITY_CONFIG_ID.to_string()),
                name: "Antigravity".to_string(),
                command: python.to_string(),
                args: vec!["-u".to_string(), script_path.to_string_lossy().to_string()],
                env: HashMap::new(),
                allow_terminal: false,
            },
            cwd: host.dir.path().to_string_lossy().to_string(),
            model: None,
            project_id: Some(PROJECT.to_string()),
            tools: Default::default(),
            mcp_servers: Vec::new(),
            forbid_tools: false,
        },
    )
    .await
    .unwrap();
    let reply = session
        .prompt(&script(json!({ "chunks": [EXPIRED] })), WAIT)
        .await;
    assert!(
        matches!(reply, Err(OneShotError::AuthRequired(_))),
        "{reply:?}"
    );
    session.dispose().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_move_gives_the_chat_its_account_back_and_leaves_no_agent() {
    let Some(python) = find_python() else {
        return;
    };
    let Some(host) = Host::start(&["default", "Work", "Spare"], "Work").await else {
        return;
    };
    let (agent, chat) = host
        .open_chat_with(python, &[("MOCK_RESUME_OK", "0")])
        .await;
    host.prompt_and_leave(&agent, &chat, "antigravitylimit");
    let records = host
        .log_until(&chat, |records| !actions(records).is_empty())
        .await;
    assert_eq!(actions(&records)[0]["action"], "failed");
    let snapshot = host
        .acp
        .antigravity_agent()
        .accounts_snapshot()
        .await
        .unwrap();
    assert!(
        snapshot.chat_profiles.is_empty(),
        "{:?}",
        snapshot.chat_profiles
    );
    assert!(host.acp.list_agents().is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_resume_due_after_a_restart_rebuilds_the_launch() {
    let Some(python) = find_python() else {
        return;
    };
    let Some(host) = Host::start(&["default", "Work"], "Work").await else {
        return;
    };
    let (agent, chat) = host.open_chat(python).await;
    let recipe = host.acp.launch_recipe(&chat).unwrap();
    crate::automation::agents::AgentRegistry::open(
        host.state().join(crate::automation::agents::FILE_NAME),
    )
    .record(&recipe.launch.config);
    host.acp.reap_agent(&agent).await.unwrap();
    host.acp.forget_recipes_without_agent();
    assert!(host.acp.launch_recipe(&chat).is_none());

    let work = host.accounts["Work"].clone();
    let mut schedule = Schedule::open(None, "antigravity-limit");
    schedule.insert(ScheduledResume {
        session_id: chat.0.clone(),
        project_id: PROJECT.to_string(),
        at: now_secs() - 1,
        account_id: Some(work.clone()),
        window: Some("quota_exhausted".to_string()),
        turn_mark: 0,
        retry: None,
    });
    let (_handle, inbox) = AntigravityLimitHandle::channel();
    tokio::spawn(
        Supervisor::new(
            host.acp.clone(),
            host.relay.clone(),
            schedule,
            Duration::ZERO,
            inbox.clock,
            inbox.limited,
        )
        .run(inbox.rx),
    );

    let records = host
        .log_until(&chat, |records| {
            has_home_chunk(records) || actions(records).iter().any(|a| a["action"] == "failed")
        })
        .await;
    assert_eq!(
        actions(&records)[0]["action"],
        "resumed",
        "{:?}",
        actions(&records)
    );
    let rebuilt = host.acp.launch_recipe(&chat).unwrap();
    assert_eq!(
        rebuilt.launch.antigravity,
        AntigravityLaunchAuth::Account(work)
    );
    assert_eq!(rebuilt.launch.project_id.as_deref(), Some(PROJECT));
    let _ = host.acp.kill(&rebuilt.agent_id).await;
}
