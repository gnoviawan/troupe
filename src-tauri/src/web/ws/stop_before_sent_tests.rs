#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A Stop that comes on the connection the prompt came on, while the host
//! still gets the chat ready. Requests for one chat run one after the other,
//! so the Stop has to overtake the prompt it is meant for.

use std::time::Duration;

use agent_client_protocol::schema::v1::{SessionMode, SessionModeId};
use tokio_util::sync::CancellationToken;

use super::tests::{test_access, test_env, test_outbound};
use super::*;
use crate::acp::events::{fan_out, ModeUpdateEvent, EVENT_MODE_UPDATE};
use crate::acp::{AgentId, SessionId, SessionPersistence, SessionRegistration};
use crate::web::prompt_turn::{accept_prompt_turn, PromptTurnError, PromptTurnRequest, TurnOrigin};

const MEMBER: &str = "stop-overtakes";
const CHAT: &str = "stop-overtakes-chat";
const AGENT: &str = "stop-overtakes-agent";

/// The home chat of a member that asks, in a mode that never does.
async fn chat_of_an_asking_member(dir: &std::path::Path) -> (Arc<AcpManager>, Arc<WsRelaySink>) {
    let store = crate::crew::installed_for_test();
    let view = store.upsert_member(crate::crew::test_member(MEMBER), None);
    let hire = view.unwrap().state.member(MEMBER).unwrap().created_at;
    let member = crate::crew::MemberId::parse(MEMBER).unwrap();
    store.set_member_chat(&member, hire, Some(CHAT)).unwrap();

    let history = SessionPersistence::open(dir.join("sessions"))
        .await
        .unwrap();
    let chat = SessionRegistration {
        session_id: CHAT.into(),
        runtime_agent_id: Some(AGENT.into()),
        cwd: dir.to_path_buf(),
        ..Default::default()
    };
    history.register_session(chat).await.unwrap();
    let relay = Arc::new(WsRelaySink::with_persistence(8, history.clone()));
    let acp = Arc::new(AcpManager::with_persistence(vec![relay.clone()], history));
    let modes = ["default", "bypassPermissions"];
    let event = ModeUpdateEvent {
        agent_id: AgentId(AGENT.into()),
        session_id: SessionId(CHAT.into()),
        current_mode_id: SessionModeId::new("bypassPermissions"),
        available_modes: modes.map(|id| SessionMode::new(id, id)).to_vec(),
    };
    fan_out(acp.sinks(), Some(CHAT), EVENT_MODE_UPDATE, &event);
    (acp, relay)
}

#[tokio::test]
async fn a_stop_on_the_same_connection_overtakes_the_prompt() {
    let dir = tempfile::tempdir().unwrap();
    let (acp, relay) = chat_of_an_asking_member(dir.path()).await;
    let (mut asked, prompts) = acp.install_agent_that_never_switches(AgentId(AGENT.into()), CHAT);
    let registry = Arc::new(ProjectRegistry::new());
    let (tx, mut rx) = test_outbound();
    let mut conn = ConnState::authenticated(test_access());
    let subscriptions = Arc::new(Subscriptions::default());
    conn.subscriptions = Arc::clone(&subscriptions);
    let env = test_env(&acp, &relay, &registry, &tx, &subscriptions);
    let exec = KeyedExecutor::new(CancellationToken::new());

    let ids = json!({ "agentId": AGENT, "sessionId": CHAT, "text": "Go", "turnId": "turn-1" });
    let frame =
        |id: &str, kind: &str| json!({ "id": id, "type": kind, "payload": ids }).to_string();
    assert!(
        dispatch_connection_text(&frame("prompt", "send_prompt"), &mut conn, &env, &exec).await
    );
    let wait = Duration::from_secs(5);
    let mode = tokio::time::timeout(wait, asked.recv()).await;
    assert_eq!(
        mode.expect("the host sets the mode").as_deref(),
        Some("default")
    );

    // Well before the host gives up on the agent by itself.
    assert!(
        dispatch_connection_text(&frame("stop", "cancel_prompt"), &mut conn, &env, &exec).await
    );
    // The same turn once more, from a client that missed the answer.
    assert!(
        dispatch_connection_text(&frame("resend", "send_prompt"), &mut conn, &env, &exec).await
    );
    for id in ["prompt", "stop", "resend"] {
        let reply = match tokio::time::timeout(wait, rx.recv()).await {
            Ok(Some(Outbound::Reply(reply))) => reply,
            _ => panic!("no reply to {id}"),
        };
        assert_eq!(reply.id, id);
        let code = reply.err.map(|error| error.code);
        let stopped = (id != "stop").then(|| PromptTurnError::STOPPED_CODE.to_string());
        assert_eq!(code, stopped, "{id}");
    }
    assert_eq!(*prompts.lock(), 0);
    assert!(asked.try_recv().is_err(), "the resend asked for nothing");

    // The host sends updates that still wait again, under the id they had.
    let update = PromptTurnRequest {
        agent_id: AgentId(AGENT.into()),
        session_id: SessionId(CHAT.into()),
        content: Vec::new(),
        record_content: Vec::new(),
        turn_id: Some("turn-1".into()),
        origin: TurnOrigin::Host,
    };
    let by_host = tokio::spawn(async move { accept_prompt_turn(&acp, &relay, update).await });
    let mode = tokio::time::timeout(wait, asked.recv()).await;
    assert_eq!(mode.expect("the turn is tried").as_deref(), Some("default"));
    by_host.abort();
}

/// A late Stop for a turn that is over must not take back the prompt that is
/// being made ready now.
#[tokio::test]
async fn a_stop_takes_back_only_the_prompt_it_names() {
    let dir = tempfile::tempdir().unwrap();
    let (acp, relay) = chat_of_an_asking_member(dir.path()).await;
    let (mut asked, prompts) = acp.install_agent_that_never_switches(AgentId(AGENT.into()), CHAT);
    let registry = Arc::new(ProjectRegistry::new());
    let (tx, mut rx) = test_outbound();
    let mut conn = ConnState::authenticated(test_access());
    let subscriptions = Arc::new(Subscriptions::default());
    conn.subscriptions = Arc::clone(&subscriptions);
    let env = test_env(&acp, &relay, &registry, &tx, &subscriptions);
    let exec = KeyedExecutor::new(CancellationToken::new());

    let frame = |id: &str, kind: &str, turn: &str| {
        let payload = json!({ "agentId": AGENT, "sessionId": CHAT, "text": "Go", "turnId": turn });
        json!({ "id": id, "type": kind, "payload": payload }).to_string()
    };
    let prompt = frame("prompt", "send_prompt", "turn-2");
    assert!(dispatch_connection_text(&prompt, &mut conn, &env, &exec).await);
    let wait = Duration::from_secs(5);
    let mode = tokio::time::timeout(wait, asked.recv()).await;
    assert_eq!(
        mode.expect("the host sets the mode").as_deref(),
        Some("default")
    );

    let late = frame("late", "cancel_prompt", "turn-1");
    assert!(dispatch_connection_text(&late, &mut conn, &env, &exec).await);
    let answer = tokio::time::timeout(Duration::from_millis(300), rx.recv()).await;
    assert!(answer.is_err(), "the prompt is still being made ready");

    let stop = frame("stop", "cancel_prompt", "turn-2");
    assert!(dispatch_connection_text(&stop, &mut conn, &env, &exec).await);
    for id in ["prompt", "late", "stop"] {
        let reply = match tokio::time::timeout(wait, rx.recv()).await {
            Ok(Some(Outbound::Reply(reply))) => reply,
            _ => panic!("no reply to {id}"),
        };
        assert_eq!(reply.id, id);
        let code = reply.err.map(|error| error.code);
        let stopped = (id == "prompt").then(|| PromptTurnError::STOPPED_CODE.to_string());
        assert_eq!(code, stopped, "{id}");
    }
    assert_eq!(*prompts.lock(), 0);
}
