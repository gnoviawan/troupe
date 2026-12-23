//! What a group's turn takes from the member's chat: whether the member asks
//! first, the question it waits on, and its steps.

use super::*;
use crate::acp::orchestrator::SubagentApprovals;
use crate::acp::session::DriverState;
use crate::crew::rooms::test_install;
use crate::web::permissions::QuestionRendezvous;
use crate::web::sink::{AcpEvent, EventSink};

impl Host {
    fn set_group_approvals(&self, approvals: SubagentApprovals) {
        let mut group = group(&["ana"], Some("ana"));
        group.approvals = approvals;
        self.crew.upsert_group(group).unwrap();
    }

    /// An event of `ana`'s chat.
    fn chat_event(&self, type_: &'static str, payload: Value) {
        self.relay.emit(&AcpEvent {
            sid: Some(chat_of("ana")),
            type_,
            payload,
        });
    }

    /// A helper of `ana`, on an agent of its own, asks `id`.
    fn raise_question(&self, id: &str) {
        self.chat_event(
            events::EVENT_QUESTION_REQUEST,
            json!({
                "agentId": "helper", "sessionId": chat_of("ana"), "questionId": id,
                "question": "Which plan?", "allowFreeText": true, "multiSelect": false,
                "options": [
                    { "value": "Basic", "label": "Basic", "description": "Cheap" },
                    { "value": "pro-1", "label": "Pro" }
                ]
            }),
        );
    }

    fn waits_on(&self, turn: &str) -> Option<Value> {
        self.turn(turn)
            .question
            .map(|question| question["questionId"].clone())
    }
}

#[tokio::test]
async fn a_turn_asks_first_when_its_group_does_or_cannot_be_read() {
    let host = host(&["ana"], Some("ana"));
    host.agent("ana", vec![]);
    let turn = host.send("Go", &[]).remove(0);
    let in_group = chat_turn_id(&turn.id);
    let target = target(&host.crew.state(), "ana").unwrap();
    let alone = NewTurn {
        group_id: None,
        ..NewTurn::on_message(GROUP, "a-request", target)
    };
    let alone = chat_turn_id(&host.engine.store.queue(&alone, now()).unwrap().id);
    let unknown = chat_turn_id(&uuid::Uuid::new_v4().to_string());
    // Without the transcripts nobody knows what the group says.
    assert!(asks_first(&in_group));

    let _installed = test_install::install(Arc::clone(&host.engine));
    host.set_group_approvals(SubagentApprovals::Ask);
    assert!(asks_first(&in_group));
    host.set_group_approvals(SubagentApprovals::AllowAll);
    assert!(!asks_first(&in_group));
    assert!(!asks_first(&alone));
    assert!(asks_first(&unknown));
    for own in [
        "8b0c1c44-7a52-4a4e-9c55-0d8b9a1f2e63",
        "crew-edit-perm-1",
        "",
    ] {
        assert!(!asks_first(own), "{own}");
    }

    let db = rusqlite::Connection::open(host.dir.path().join(DB_FILE_NAME)).unwrap();
    db.execute_batch("ALTER TABLE entry RENAME TO gone")
        .unwrap();
    assert!(asks_first(&in_group));
}

#[tokio::test]
async fn a_helper_a_member_started_follows_the_turn_of_its_chat() {
    let host = host(&["ana"], Some("ana"));
    let _installed = test_install::install(Arc::clone(&host.engine));
    host.set_group_approvals(SubagentApprovals::Ask);
    let (held, release, runs) = hold();
    host.agent("ana", vec![held]);
    let turn = host.send("Go", &[]).remove(0);
    runs.await.unwrap();

    // The helper runs on a connection that never saw its chat's turn.
    let mut state = DriverState::new();
    let origin = crate::acp::manager::ChildOrigin {
        root_session_id: chat_of("ana"),
        parent_session_id: chat_of("ana"),
        parent_dispatch_id: None,
        dispatch_id: "termul-subagent:run".into(),
        depth: 1,
        auto_approve: true,
    };
    state.seed_child_route(&origin, "helper-session");
    let chat = state.chat_session_for("helper-session");
    assert_eq!(state.active_turn_id(&chat), None);
    let chat_turn = chat_turn_of(&chat).unwrap();
    assert_eq!(chat_turn, chat_turn_id(&turn.id));
    assert!(asks_first(&chat_turn));

    release.send(()).unwrap();
    host.ended(&turn.id).await;
    assert_eq!(chat_turn_of(&chat), None);
}

#[tokio::test]
async fn a_turn_shows_the_question_it_waits_on_until_that_is_over() {
    let host = host(&["ana"], Some("ana"));
    let _installed = test_install::install(Arc::clone(&host.engine));
    host.relay
        .set_question_rendezvous(Arc::new(QuestionRendezvous::new(Arc::clone(&host.acp))));
    let (held, release, runs) = hold();
    host.agent("ana", vec![held]);
    let turn = host.send("Go", &[]).remove(0);
    runs.await.unwrap();
    let running = host.until(&turn.id, |turn| turn.chat_id.is_some()).await;
    assert_eq!(running.question, None);

    host.raise_question("q-1");
    let asking = host.turn(&turn.id);
    assert_eq!(
        asking.question,
        Some(json!({
            "questionId": "q-1", "agentId": "helper", "text": "Which plan?",
            "options": [
                { "label": "Basic", "description": "Cheap" },
                { "label": "Pro", "value": "pro-1" }
            ],
            "multiSelect": false, "allowFreeText": true
        }))
    );
    assert!(asking.rev > running.rev);
    // The oldest stays until it is withdrawn, then the next one shows.
    host.raise_question("q-2");
    assert_eq!(host.turn(&turn.id).rev, asking.rev);
    let withdrawn =
        json!({ "agentId": "helper", "sessionId": chat_of("ana"), "questionId": "q-1" });
    host.chat_event(events::EVENT_QUESTION_CANCELLED, withdrawn);
    assert_eq!(host.waits_on(&turn.id), Some(json!("q-2")));

    // The turn ends first.
    release.send(()).unwrap();
    let done = host.ended(&turn.id).await;
    assert_eq!(done.question, None);
    host.raise_question("q-3");
    assert_eq!(host.waits_on(&turn.id), None);
}

#[tokio::test]
async fn a_question_outside_a_groups_turn_changes_no_turn() {
    let host = host(&["ana"], Some("ana"));
    let _installed = test_install::install(Arc::clone(&host.engine));
    host.relay
        .set_question_rendezvous(Arc::new(QuestionRendezvous::new(Arc::clone(&host.acp))));
    let (held, release, runs) = hold();
    host.agent("ana", vec![held]);
    let own = host.own_turn("ana");
    runs.await.unwrap();
    let waiting = host.send("Go", &[]).remove(0);
    host.raise_question("q-1");
    assert_eq!(host.waits_on(&waiting.id), None);
    release.send(()).unwrap();
    assert!(own.await.unwrap());
}

#[tokio::test]
async fn a_turns_steps_are_its_own_and_hold_no_arguments() {
    let dir = tempfile::tempdir().unwrap();
    let persistence = SessionPersistence::open(dir.path().join("sessions"))
        .await
        .unwrap();
    persistence
        .register_session(SessionRegistration {
            session_id: chat_of("ana"),
            cwd: dir.path().to_path_buf(),
            ..Default::default()
        })
        .await
        .unwrap();
    let crew = crew(dir.path(), &["ana"], Some("ana"));
    let host = start(dir, crew, Some(Arc::clone(&persistence)));
    let (first, release_first, first_runs) = hold();
    let (second, release_second, second_runs) = hold();
    host.agent("ana", vec![first, second]);
    let tool = |id: &str, title: &str| {
        let call = json!({
            "toolCallId": id, "kind": "execute", "title": title, "status": "in_progress",
            "rawInput": { "command": "deploy --key hunter2" }
        });
        let payload =
            json!({ "agentId": "ana-agent", "sessionId": chat_of("ana"), "toolCall": call });
        host.chat_event(events::EVENT_TOOL_CALL, payload);
    };
    let ids = |steps: &[crate::crew::rooms::steps::Step]| {
        steps.iter().map(|step| step.id.clone()).collect::<Vec<_>>()
    };

    let one = host.send("One", &[]).remove(0);
    first_runs.await.unwrap();
    host.until(&one.id, |turn| turn.chat_id.is_some()).await;
    assert_eq!(host.engine.turn_steps(&one.id).await.unwrap(), vec![]);
    tool("call-1", "deploy --key hunter2");
    let so_far = host.engine.turn_steps(&one.id).await.unwrap();
    assert_eq!(ids(&so_far), ["call-1"]);
    assert_eq!(so_far[0].status, "in_progress");
    let whole = serde_json::to_string(&so_far).unwrap();
    assert!(
        !whole.contains("hunter2") && !whole.contains("--key"),
        "{whole}"
    );
    release_first.send(()).unwrap();
    host.ended(&one.id).await;

    let two = host.send("Two", &[]).remove(0);
    second_runs.await.unwrap();
    host.until(&two.id, |turn| turn.chat_id.is_some()).await;
    tool("call-2", "ls");
    release_second.send(()).unwrap();
    host.ended(&two.id).await;
    assert_eq!(
        ids(&host.engine.turn_steps(&one.id).await.unwrap()),
        ["call-1"]
    );
    assert_eq!(
        ids(&host.engine.turn_steps(&two.id).await.unwrap()),
        ["call-2"]
    );

    persistence.delete_session(&chat_of("ana")).await.unwrap();
    assert_eq!(host.engine.turn_steps(&one.id).await.unwrap(), vec![]);
    let unknown = host.engine.turn_steps("nothing").await.unwrap_err();
    assert_eq!(unknown.code(), "not_found");
}
