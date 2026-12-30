#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The press "Ask Mia to tidy up", as an app sends it.

use tokio_util::sync::CancellationToken;

use super::*;
use crate::acp::AgentId;
use crate::crew::turns::AdmittedTurn;
use crate::crew::MemberId;
use crate::web::capabilities::{ws_requirement, Requirement};
use crate::web::sink::StreamItem;
use crate::web::ws::tests::{test_env, test_outbound};

const TIDY: &str = "crew_member_memory_tidy";

/// A member with the chat `<id>-chat`.
fn a_member(id: &str) -> (Arc<CrewStore>, AdmittedTurn) {
    let crew = crate::crew::installed_for_test();
    let view = crew
        .upsert_member(crate::crew::test_member(id), None)
        .unwrap();
    let hire = view.state.member(id).unwrap().created_at;
    let member = MemberId::parse(id).unwrap();
    let chat = format!("{id}-chat");
    crew.set_member_chat(&member, hire, Some(&chat)).unwrap();
    let turn = AdmittedTurn { chat, member, hire };
    (crew, turn)
}

async fn press(env: &HandlerEnv, command: &str, member: &str) -> WsReply {
    let wire = json!({
        "id": "r", "type": TIDY, "payload": { "memberId": member }, "command_id": command,
    });
    let request = serde_json::from_value(wire).unwrap();
    Box::pin(super::super::commands::execute_request(request, env)).await
}

#[tokio::test]
async fn a_press_asks_the_member_in_its_own_chat_and_not_while_it_works() {
    let (crew, admitted) = a_member("ws-tidy");
    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![relay.clone()]));
    let (tx, _out) = test_outbound();
    let registry = Arc::new(ProjectRegistry::new());
    let env = test_env(&acp, &relay, &registry, &tx, &Arc::default());
    let prompts = acp.install_approval_test_agent(AgentId("ws-tidy-agent".into()), "ws-tidy-chat");

    // It answers in a group.
    let elsewhere = crew.remembers(admitted, Some("crew-1".into()), None).await;
    let busy = press(&env, "press-1", "ws-tidy").await.err.unwrap();
    assert_eq!(busy.code, "CREW_MEMBER_BUSY");
    assert!(prompts.lock().is_empty());
    elsewhere.unwrap().end().await;

    // The same press on a line that broke, twice at the host.
    for _ in 0..2 {
        let asked = press(&env, "press-2", "ws-tidy").await;
        assert_eq!(asked.payload.unwrap()["chatId"], "ws-tidy-chat");
    }
    assert_eq!(prompts.lock().len(), 1);
    let sent = prompts.lock()[0].to_string();
    assert!(sent.contains("crew_note_change") && sent.contains("Tidy up your notes."));
    // The chat is known once it has the message.
    let closing = CancellationToken::new();
    let (_, mut seen, _, _) = relay
        .subscribe("ws-tidy-chat", Some(0), None, &closing)
        .await;
    let message = loop {
        let Some(StreamItem::Event(event)) = seen.recv().await else {
            panic!("the message is in the chat");
        };
        if event.type_ == "user_prompt" {
            break event.payload.to_string();
        }
    };
    assert!(message.contains("Tidy up your notes."), "{message}");
    assert!(message.contains("\"notes-tidy-"), "{message}");
    assert!(!message.contains("crew_note_change"), "{message}");
}

#[tokio::test]
async fn it_needs_write_access_and_a_member() {
    assert!(matches!(ws_requirement(TIDY), Requirement::Write));
    crate::crew::installed_for_test();
    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![relay.clone()]));
    let (tx, _out) = test_outbound();
    let registry = Arc::new(ProjectRegistry::new());
    let env = test_env(&acp, &relay, &registry, &tx, &Arc::default());
    let nobody = press(&env, "press-3", "ws-tidy-nobody").await;
    assert_eq!(nobody.err.unwrap().code, "not_found");
}
