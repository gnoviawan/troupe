use std::sync::Arc;
use std::time::Duration;

use agent_client_protocol::schema::v1::{ContentBlock, TextContent};
use serde_json::{json, Value};
use tokio::sync::{mpsc, oneshot};
use tokio::time::{timeout, Instant};

use super::{recorded_options, value_to_set, with_approval_of, Recorded};
use crate::acp::claude_limit::real_loop_tests::{
    actions, eventually, has_config_dir_chunk, texts, Host, OpenChat,
};
use crate::acp::config::{AgentId, SessionId};
use crate::acp::manager::{
    AcpCommand, AcpManager, AgentEntry, ConfigOptionValue, OptionSet, SessionReopenOutcome,
};
use crate::acp::session_persistence::{
    PersistedEventRecord, SessionPersistence, SessionRegistration, WriterGate,
    SESSION_SCHEMA_VERSION,
};
use crate::web::prompt_turn::{run_prompt_turn, PromptTurnError, PromptTurnRequest, TurnOrigin};
use crate::web::WsRelaySink;

const EFFORT: (&str, &str) = ("MOCK_EFFORT", "medium;low,medium,high");

async fn set_effort(host: &Host, agent: &AgentId, chat: &SessionId, value: &str) {
    let value = ConfigOptionValue::Text(value.to_string());
    host.acp
        .set_config_option(agent, chat.clone(), "effort".to_string(), value)
        .await
        .expect("the agent takes the effort");
}

/// What the agent runs with, asked of the agent itself.
async fn effort_in_use(host: &Host, agent: &AgentId, chat: &SessionId) -> String {
    let count = |records: &[(String, Value)]| {
        let chunks = texts(records, "message_chunk");
        chunks
            .iter()
            .filter(|text| text.starts_with("effort="))
            .count()
    };
    let before = count(&host.log_until(chat, |_| true).await);
    host.prompt(agent, chat, "effort").await;
    let records = host
        .log_until(chat, |records| count(records) > before)
        .await;
    texts(&records, "message_chunk")
        .into_iter()
        .rfind(|text| text.starts_with("effort="))
        .unwrap()
        .to_string()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_chat_reopened_on_a_new_agent_keeps_its_effort() {
    let Some(host) = Host::start(&[("default", 0.0)], "default").await else {
        return;
    };
    let OpenChat {
        agent_id: old,
        session_id: chat,
    } = host.open_chat_with(&[EFFORT]).await;
    set_effort(&host, &old, &chat, "high").await;
    assert_eq!(effort_in_use(&host, &old, &chat).await, "effort=high");
    host.acp.reap_agent(&old).await.unwrap();

    let new = host.spawn_agent(&[EFFORT]).await;
    let outcome = host
        .acp
        .resume_session(&new, chat.clone(), host.cwd(), Vec::new(), None)
        .await
        .expect("the chat reopens");
    let options = json!(outcome.config_options);
    assert_eq!(options[0]["currentValue"], "high", "the client is told so");
    assert_eq!(effort_in_use(&host, &new, &chat).await, "effort=high");
    let _ = host.acp.kill(&new).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_reopen_reports_the_effort_the_agent_kept_when_it_refuses_the_saved_one() {
    let Some(host) = Host::start(&[("default", 0.0)], "default").await else {
        return;
    };
    let OpenChat {
        agent_id: old,
        session_id: chat,
    } = host.open_chat_with(&[EFFORT]).await;
    set_effort(&host, &old, &chat, "high").await;
    host.log_until(&chat, |records| {
        records
            .iter()
            .any(|(kind, _)| kind == "config_options_update")
    })
    .await;
    host.acp.reap_agent(&old).await.unwrap();

    let new = host.spawn_agent(&[EFFORT, ("MOCK_EFFORT_FAIL", "1")]).await;
    let outcome = host
        .acp
        .resume_session(&new, chat.clone(), host.cwd(), Vec::new(), None)
        .await
        .expect("the chat reopens all the same");
    assert_eq!(json!(outcome.config_options)[0]["currentValue"], "medium");
    let _ = host.acp.kill(&new).await;
}

/// The host continues the chat itself: no client could restore it in time.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_chat_the_host_moves_to_another_account_continues_at_its_effort() {
    let usage = [("default", 90.0), ("Work", 100.0), ("Spare", 10.0)];
    let Some(host) = Host::start(&usage, "Work").await else {
        return;
    };
    let OpenChat {
        agent_id: old,
        session_id: chat,
    } = host.open_chat_with(&[EFFORT]).await;
    set_effort(&host, &old, &chat, "high").await;
    host.prompt_and_leave(&old, &chat, "limit:4102444800");

    let records = host.log_until(&chat, has_config_dir_chunk).await;
    assert_eq!(actions(&records)[0]["action"], "switched");
    let notice = records
        .iter()
        .rposition(|(kind, _)| kind == "user_prompt")
        .unwrap();
    let new = host.acp.list_agents()[0].clone();
    assert_ne!(new, old);
    let last_options = records[..notice]
        .iter()
        .rfind(|(kind, payload)| {
            kind == "config_options_update" && payload["agentId"] == json!(new.0)
        })
        .map(|(_, payload)| payload["configOptions"][0]["currentValue"].clone());
    assert_eq!(last_options, Some(json!("high")), "set before the notice");
    assert_eq!(effort_in_use(&host, &new, &chat).await, "effort=high");
    let _ = host.acp.kill(&new).await;
}

/// A prompt right after the agent opened the chat, while it still takes the
/// saved effort, must not run before that.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_prompt_during_the_restore_waits_for_it() {
    let Some(host) = Host::start(&[("default", 0.0)], "default").await else {
        return;
    };
    let OpenChat {
        agent_id: old,
        session_id: chat,
    } = host.open_chat_with(&[EFFORT]).await;
    set_effort(&host, &old, &chat, "high").await;
    host.acp.reap_agent(&old).await.unwrap();
    let new = host
        .spawn_agent(&[EFFORT, ("MOCK_EFFORT_DELAY", "2")])
        .await;

    let (acp, agent, session, cwd) = (host.acp.clone(), new.clone(), chat.clone(), host.cwd());
    let reopen = tokio::spawn(async move {
        acp.resume_session(&agent, session, cwd, Vec::new(), None)
            .await
    });
    eventually("the agent has the chat", || async {
        (host.acp.owns_session(&new, chat.clone()).await == Ok(true)).then_some(())
    })
    .await;
    let started = eventually("the prompt is accepted", || async {
        let text = TextContent::new("ok");
        let content = vec![ContentBlock::Text(text)];
        let prompt = host
            .acp
            .start_prompt(&new, chat.clone(), content, None, None);
        match prompt.await {
            Ok(started) => Some(started),
            Err(error) => {
                assert!(error.contains("ACP_TURN_IN_PROGRESS"), "{error}");
                None
            }
        }
    })
    .await;
    let records = host.log_until(&chat, |_| true).await;
    let restored = records.iter().any(|(kind, payload)| {
        kind == "config_options_update"
            && payload["agentId"] == json!(new.0)
            && payload["configOptions"][0]["currentValue"] == "high"
    });
    assert!(restored, "accepted only once the effort is back");
    host.acp.wait_prompt(started).await.unwrap();
    reopen.await.unwrap().unwrap();
    let _ = host.acp.kill(&new).await;
}

/// A turn still waits for the options of its chat when the chat goes to another
/// agent. The host closes it on the old one, which must not get the turn.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_turn_that_gets_ready_while_its_chat_moves_learns_that() {
    let Some(host) = Host::start(&[("default", 0.0)], "default").await else {
        return;
    };
    let OpenChat {
        agent_id: old,
        session_id: chat,
    } = host.open_chat().await;
    let new = host.spawn_agent(&[]).await;
    let restoring = host.acp.begin_restoring(&old, &chat);
    restoring.opened();

    let content = vec![ContentBlock::Text(TextContent::new("ok"))];
    let request = PromptTurnRequest {
        agent_id: old.clone(),
        session_id: chat.clone(),
        content: content.clone(),
        record_content: content,
        turn_id: Some("turn-1".to_string()),
        origin: TurnOrigin::User,
    };
    // Polled first, so the old agent still says that it has the chat.
    let turn = run_prompt_turn(&host.acp, &host.relay, request);
    let moves = async {
        let (acp, chat) = (&host.acp, chat.clone());
        let opens = acp.resume_session(&new, chat, host.cwd(), Vec::new(), None);
        opens.await.expect("the chat reopens");
        drop(restoring);
    };
    let (ran, ()) = tokio::join!(turn, moves);
    let refused = ran.expect_err("the old agent gets no turn");
    assert!(matches!(refused, PromptTurnError::NotOwned), "{refused:?}");
    let _ = host.acp.kill(&old).await;
    let _ = host.acp.kill(&new).await;
}

/// An agent whose commands the test answers.
fn agent_of(acp: &AcpManager) -> (AgentId, mpsc::UnboundedReceiver<AcpCommand>) {
    let agent = AgentId("agent-of-test".to_string());
    let (command_tx, commands) = mpsc::unbounded_channel();
    let entry = AgentEntry {
        command_tx,
        capabilities: Default::default(),
        stable_namespace: None,
        name: "test-agent".to_string(),
        config_id: None,
        join_handle: None,
        exit: Default::default(),
        stamp: Default::default(),
    };
    acp.agents.lock().insert(agent.clone(), entry);
    (agent, commands)
}

/// The options after a reopen, those the agent was asked to set, and how long
/// that took.
struct Restored {
    options: Value,
    asked: Vec<String>,
    took: Duration,
}

/// Reopen a chat with the `saved` options on an agent that never answers a
/// switch of one in `hangs`. After its answer for `late` the time is up.
async fn restore_with(
    hangs: &'static [&'static str],
    late: &'static str,
    saved: Value,
    now: Value,
) -> Restored {
    let acp = AcpManager::new(Vec::new());
    let (agent, mut commands) = agent_of(&acp);
    let answers = tokio::spawn(async move {
        let mut unanswered = Vec::new();
        let mut asked = Vec::new();
        while let Some(command) = commands.recv().await {
            let AcpCommand::SetConfigOption {
                config_id, reply, ..
            } = command
            else {
                continue;
            };
            asked.push(config_id.clone());
            if hangs.contains(&config_id.as_str()) {
                unanswered.push(reply);
                continue;
            }
            let _ = reply.send(Ok(OptionSet {
                options: None,
                reported: Vec::new(),
                during_reopen: false,
            }));
            if config_id == late {
                tokio::time::advance(super::RESTORE_WAIT).await;
            }
        }
        asked
    });
    let mut outcome = SessionReopenOutcome {
        modes: None,
        models: None,
        config_options: Some(serde_json::from_value(now).unwrap()),
        answered_by_host: false,
        recovered_cwd: None,
    };
    let start = Instant::now();
    let chat = SessionId("chat".to_string());
    acp.restore_options(&agent, &chat, saved.as_array().unwrap(), &mut outcome)
        .await;
    let took = start.elapsed();
    // The agent is gone then, and the task ends.
    acp.agents.lock().clear();
    Restored {
        options: json!(outcome.config_options),
        asked: answers.await.unwrap(),
        took,
    }
}

fn select(id: &str, value: &str) -> Value {
    let offered = ["true", "false"].map(|value| json!({"value": value, "name": value}));
    json!({"id": id, "name": id, "type": "select", "currentValue": value, "options": offered})
}

#[tokio::test(start_paused = true)]
async fn an_option_that_takes_too_long_does_not_keep_the_others_back() {
    let saved = json!([select("auto_approve", "false"), select("fast", "true")]);
    let now = json!([select("auto_approve", "true"), select("fast", "false")]);
    let restored = restore_with(&["auto_approve"], "", saved, now).await;
    let options = restored.options;
    let has = |at: usize| {
        (
            options[at]["id"].clone(),
            options[at]["currentValue"].clone(),
        )
    };
    assert_eq!(has(0), (json!("auto_approve"), json!("true")));
    assert_eq!(has(1), (json!("fast"), json!("true")));
    assert_eq!(restored.took.as_secs(), 10);
}

/// The caller waits for the reopen, so an agent that takes none is not asked for
/// all of them, and one that takes some gets half a minute.
#[tokio::test(start_paused = true)]
async fn a_restore_ends_when_the_agent_leaves_too_many_options_unanswered() {
    let all = |value| json!(["a", "b", "c", "d", "e", "f"].map(|id| select(id, value)));
    let set = |restored: &Restored| -> Vec<Value> {
        let options = restored.options.as_array().unwrap().iter();
        let options = options.filter(|option| option["currentValue"] == "true");
        options.map(|option| option["id"].clone()).collect()
    };

    let restored = restore_with(&["b", "c"], "", all("true"), all("false")).await;
    assert_eq!(restored.asked, ["a", "b", "c"], "two in a row");
    assert_eq!(set(&restored), ["a"]);
    assert_eq!(restored.took.as_secs(), 20);

    let restored = restore_with(&["a", "c", "e"], "", all("true"), all("false")).await;
    assert_eq!(restored.asked, ["a", "b", "c", "d", "e"], "not in a row");
    assert_eq!(set(&restored), ["b", "d"]);
    assert_eq!(restored.took.as_secs(), 30);

    let restored = restore_with(&[], "b", all("true"), all("false")).await;
    assert_eq!(restored.asked, ["a", "b"], "no switch once the time is up");
    assert_eq!(set(&restored), ["a", "b"], "an answer in time counts");
}

/// The agent may be busy and not say whether it has the chat. A Stop ends the
/// turn all the same.
#[tokio::test(start_paused = true)]
async fn a_stop_does_not_wait_for_an_agent_that_does_not_say_whether_it_has_the_chat() {
    let acp = Arc::new(AcpManager::new(Vec::new()));
    let relay = Arc::new(WsRelaySink::new());
    let (agent, mut commands) = agent_of(&acp);
    let content = vec![ContentBlock::Text(TextContent::new("ok"))];
    let request = PromptTurnRequest {
        agent_id: agent,
        session_id: SessionId("chat".to_string()),
        content: content.clone(),
        record_content: content,
        turn_id: Some("turn-1".to_string()),
        origin: TurnOrigin::User,
    };
    let stops = async {
        let mut asked = 0;
        loop {
            match commands.recv().await.expect("the turn asks the agent") {
                AcpCommand::OwnsSession { reply, .. } if asked == 0 => {
                    asked += 1;
                    let _ = reply.send(Ok(true));
                }
                AcpCommand::OwnsSession { reply, .. } => {
                    assert!(acp.starting_turns().stop("chat", Some("turn-1")));
                    // Kept, so that the question stays open.
                    return reply;
                }
                AcpCommand::IsEphemeralSession { reply, .. } => {
                    let _ = reply.send(Ok(true));
                }
                _ => {}
            }
        }
    };
    let turn = async { tokio::join!(run_prompt_turn(&acp, &relay, request), stops) };
    let (ran, _open) = timeout(Duration::from_secs(60), turn)
        .await
        .expect("the turn ends");
    let refused = ran.expect_err("the agent gets no turn");
    assert!(matches!(refused, PromptTurnError::Stopped), "{refused:?}");
}

/// It goes by what the disk has, not by the agent's own options.
#[tokio::test]
async fn a_reopen_goes_on_with_the_last_record_when_the_disk_hangs() {
    let root = tempfile::tempdir().unwrap();
    let cwd = root.path().join("cwd");
    std::fs::create_dir_all(&cwd).unwrap();
    let store = SessionPersistence::open(root.path().join("sessions"));
    let store = store.await.unwrap();
    let registration = SessionRegistration {
        session_id: "chat".to_string(),
        cwd,
        ..Default::default()
    };
    store.register_session(registration).await.unwrap();
    let options = json!([select("fast", "true")]);
    let record = PersistedEventRecord {
        schema_version: SESSION_SCHEMA_VERSION,
        session_id: "chat".to_string(),
        seq: 1,
        type_: "config_options_update".to_string(),
        recorded_at: 1,
        payload: json!({"agentId": "a", "sessionId": "chat", "configOptions": options}),
    };
    store.enqueue_event(record).unwrap();
    let has = Recorded::Options;
    let recorded = recorded_options(Some(&store), "chat").await;
    assert_eq!(recorded, has(Some(options.clone())));
    let unknown = recorded_options(Some(&store), "another").await;
    assert_eq!(unknown, has(None), "nothing to lose");

    let (entered, _) = oneshot::channel();
    let gate = WriterGate::new(entered);
    store.set_writer_gate(Arc::clone(&gate));
    tokio::time::pause();
    let start = Instant::now();
    let read = timeout(
        Duration::from_secs(60),
        recorded_options(Some(&store), "chat"),
    )
    .await;
    let took = start.elapsed();
    gate.release();
    assert_eq!(read.expect("the reopen goes on"), has(Some(options)));
    assert_eq!(took.as_secs(), 5);
}

#[test]
fn only_an_offered_value_that_does_not_loosen_when_the_agent_asks_is_set() {
    let option = |id: &str, category: &str, value: Value| {
        json!({"id": id, "category": category, "currentValue": value, "options": [
            {"value": "a"}, {"name": "More", "options": [{"value": "b"}]},
        ]})
    };
    let set = |saved: Value, now: Value| value_to_set(&saved, &json!([now])).map(|(_, v)| v);
    let effort = |value: &str| option("effort", "thought_level", json!(value));

    assert_eq!(set(effort("b"), effort("a")), Some(json!("b")));
    assert_eq!(set(effort("a"), effort("a")), None);
    assert_eq!(set(effort("gone"), effort("a")), None);
    assert_eq!(set(effort("b"), option("other", "", json!("a"))), None);
    let mode = |value: &str| option("mode", "mode", json!(value));
    assert_eq!(set(mode("b"), mode("a")), None);
    for id in ["mode", "Mode"] {
        let bare = |value: &str| option(id, "", json!(value));
        assert_eq!(set(bare("b"), bare("a")), None, "{id} with no category");
    }
    let approve = |value: bool| option("auto_approve", "", json!(value));
    assert_eq!(set(approve(true), approve(false)), None);
    assert_eq!(set(approve(false), approve(true)), Some(json!(false)));
    let policy = |value: &str, now: &str| {
        let offered = json!([{"value": value}, {"value": now}]);
        let option = |value: &str| json!({"id": "approval_policy", "currentValue": value, "options": offered});
        set(option(value), option(now)).is_some()
    };
    assert!(policy("untrusted", "never") && policy("on-failure", "never"));
    assert!(policy("untrusted", "new-one"), "nothing asks more");
    assert!(!policy("never", "untrusted") && !policy("new-one", "never"));
    assert!(!policy("on-failure", "new-one"), "which may ask more");
    let fast = |value: bool| option("fast", "", json!(value));
    assert_eq!(set(fast(true), fast(false)), Some(json!(true)));
}

/// Only a difference there is news. The rest stays as recorded, also the mode,
/// which the agent starts anew in one of its own.
#[test]
fn a_reopened_agent_is_recorded_with_its_own_approval_options() {
    let options = |mode: &str, effort: &str, approve: Option<bool>| {
        let mut options = vec![
            json!({"id": "mode", "category": "mode", "currentValue": mode}),
            json!({"id": "effort", "currentValue": effort}),
        ];
        options.extend(approve.map(|on| json!({"id": "auto_approve", "currentValue": on})));
        json!(options)
    };
    let recorded = |approve| Recorded::Options(Some(options("plan", "high", approve)));
    let with_approval_of = |reported: &Value, recorded| with_approval_of(reported, recorded, &[]);
    let reported = |approve| options("act", "low", approve);
    let kept = |approve| Some(options("plan", "high", Some(approve)));
    assert_eq!(with_approval_of(&reported(None), recorded(None)), None);
    assert_eq!(
        with_approval_of(&reported(Some(true)), recorded(Some(true))),
        None
    );
    for was in [Some(false), None] {
        assert_eq!(
            with_approval_of(&reported(Some(true)), recorded(was)),
            kept(true)
        );
    }
    assert_eq!(
        with_approval_of(&reported(Some(false)), recorded(Some(true))),
        kept(false)
    );
    let all = reported(Some(true));
    let none = || Recorded::Options(None);
    assert_eq!(with_approval_of(&all, none()), Some(all.clone()));
    assert_eq!(with_approval_of(&reported(None), none()), None);
    // The user may have picked another mode and effort.
    let approval = json!([{"id": "auto_approve", "currentValue": true}]);
    assert_eq!(with_approval_of(&all, Recorded::Unread), Some(approval));
    assert_eq!(with_approval_of(&reported(None), Recorded::Unread), None);
}

/// What the user set while the agent reopened the chat is newer than the
/// record. Whether the agent asks is what the agent says.
#[test]
fn a_reopened_agent_is_recorded_with_what_was_set_meanwhile() {
    let options = |effort: &str, approve: bool| {
        json!([
            {"id": "effort", "currentValue": effort},
            {"id": "auto_approve", "currentValue": approve},
        ])
    };
    let effort = ("effort".to_string(), json!("high"));
    let approve = ("auto_approve".to_string(), json!(true));
    let merged = |reported: bool, picks: &[(String, Value)]| {
        let recorded = Recorded::Options(Some(options("low", false)));
        with_approval_of(&options("medium", reported), recorded, picks)
    };
    let picks = [effort, approve];
    assert_eq!(merged(true, &picks[..1]), Some(options("high", true)));
    assert_eq!(merged(false, &picks), Some(options("high", false)));
    assert_eq!(
        merged(true, &picks),
        None,
        "each was recorded when it was set"
    );
}
