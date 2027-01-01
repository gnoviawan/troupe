//! What a group's turn takes from the member's chat: whether the member asks
//! first, the question it waits on, and its steps.

use super::*;
use crate::acp::orchestrator::SubagentApprovals;
use crate::acp::session::DriverState;
use crate::acp::work_turn::WorkTurn;
use crate::crew::rooms::test_install;
use crate::web::permissions::QuestionRendezvous;
use crate::web::sink::{AcpEvent, EventSink};

impl Host {
    pub(super) fn set_group_approvals(&self, approvals: SubagentApprovals) {
        let mut group = group(&["ana"], Some("ana"));
        group.approvals = approvals;
        self.crew.upsert_group(group).unwrap();
    }

    /// An event of the chat its payload names.
    pub(super) fn chat_event(&self, type_: &'static str, payload: Value) {
        self.relay.emit(&AcpEvent {
            sid: payload["sessionId"].as_str().map(str::to_string),
            type_,
            payload,
        });
    }

    /// A helper of `ana`, on an agent of its own, asks `id` in the chat she
    /// works in.
    pub(super) fn raise_question(&self, id: &str) {
        self.raise_question_in(&self.works_in("ana"), id);
    }

    pub(super) fn raise_question_in(&self, chat: &str, id: &str) {
        self.chat_event(
            events::EVENT_QUESTION_REQUEST,
            json!({
                "agentId": "helper", "sessionId": chat, "questionId": id,
                "question": "Which plan?", "allowFreeText": true, "multiSelect": false,
                "options": [
                    { "value": "Basic", "label": "Basic", "description": "Cheap" },
                    { "value": "pro-1", "label": "Pro" }
                ]
            }),
        );
    }

    /// The turn `turn` of `ana`'s chat ends.
    fn chat_ends(&self, turn: &str) {
        let ended = json!({
            "sessionId": chat_of("ana"), "turnId": turn, "stopReason": "end_turn"
        });
        self.engine.sink.emit(&AcpEvent {
            sid: Some(chat_of("ana")),
            type_: events::EVENT_PROMPT_COMPLETE,
            payload: ended,
        });
    }

    pub(super) fn waits_on(&self, turn: &str) -> Option<Value> {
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
    // Without the transcripts nobody knows what the group says, nor what the
    // chat does.
    assert!(asks_first(&in_group));
    let chat = chat_of("ana");
    assert_eq!(open_work_asks_for(&chat), Some(AsksFor::Unknown));

    let _installed = test_install::install(Arc::clone(&host.engine));
    assert_eq!(open_work_asks_for(&chat), None);
    host.set_group_approvals(SubagentApprovals::Ask);
    assert!(asks_first(&in_group));
    host.set_group_approvals(SubagentApprovals::AllowAll);
    assert!(!asks_first(&in_group));
    assert!(!asks_first(&alone));
    assert!(asks_first(&unknown));
    for own in ["8b0c1c44-7a52-4a4e-9c55-0d8b9a1f2e63", ""] {
        assert!(!asks_first(own), "{own}");
    }
    // The first turn of the work is lost.
    for goes_on in [
        "subagent-wake-1",
        "claude-limit-1",
        "codex-limit-1",
        "antigravity-limit-1",
    ] {
        assert!(asks_first(goes_on), "{goes_on}");
    }

    let db = rusqlite::Connection::open(host.dir.path().join(DB_FILE_NAME)).unwrap();
    db.execute_batch("ALTER TABLE entry RENAME TO gone")
        .unwrap();
    assert!(asks_first(&in_group));
}

/// The user edits a draft, and the member works on in a turn of its own.
#[tokio::test]
async fn an_edited_draft_keeps_the_rule_of_the_turn_it_was_made_in() {
    let host = host(&["ana"], Some("ana"));
    let _installed = test_install::install(Arc::clone(&host.engine));
    host.set_group_approvals(SubagentApprovals::Ask);
    let turn = host.send("Go", &[]).remove(0);
    let in_group = chat_turn_id(&turn.id);
    let raised_in = |id: &str, turn: Option<&str>| {
        let entry = json!({
            "requestId": id, "agentId": "ana-agent", "sessionId": chat_of("ana"),
            "turnId": turn, "memberId": "ana", "createdAt": 1, "toolCallId": "call",
            "title": "Send", "options": [], "preview": "", "state": "pending"
        });
        let entry = serde_json::from_value(entry).unwrap();
        host.crew.requests.insert(entry).unwrap();
        format!("crew-edit-{id}")
    };
    let of_group = raised_in("perm-1", Some(&in_group));
    let again = raised_in("perm-2", Some(&of_group));
    let of_own = raised_in("perm-3", Some("own-turn"));
    let of_none = raised_in("perm-4", None);
    assert!(asks_first(&of_group));
    assert!(asks_first(&again));
    assert!(!asks_first(&of_own));
    assert!(!asks_first(&of_none));
    assert!(asks_first("crew-edit-gone"));
    // So does a member that looks again.
    assert!(asks_first(&format!("{of_group}~5")));
    assert!(!asks_first(&format!("{of_own}~5")));
    // The ledger names the turn the group can show.
    let chat = chat_of("ana");
    assert_eq!(work_turn(&chat, Some(of_group)), Some(in_group));
    host.set_group_approvals(SubagentApprovals::AllowAll);
    assert!(!asks_first("crew-edit-perm-1"));
}

/// What a chat does counts for the work it began, also when the host goes on
/// with it under another id and when it is over.
#[tokio::test]
async fn a_chat_works_for_the_turn_that_began_its_newest_work() {
    let host = host(&["ana"], Some("ana"));
    let _installed = test_install::install(Arc::clone(&host.engine));
    let (sink, chat) = (&host.engine.sink, chat_of("ana"));
    let work_in = |turn: &str, origin| {
        sink.note_prompt_accepted(&chat, Some(turn), origin);
        let active = work_turn(&chat, Some(turn.to_string()));
        host.chat_ends(turn);
        assert_eq!(work_turn(&chat, None), active, "after {turn}");
        active.unwrap()
    };
    // The host restarted since the work began.
    assert_eq!(work_turn(&chat, None), None);
    let lost = "subagent-wake-lost";
    assert_eq!(work_in(lost, TurnOrigin::Host), lost);
    assert_eq!(work_in("codex-limit-lost", TurnOrigin::Host), lost);
    assert!(sink.running(&chat).is_none());

    assert_eq!(work_in("crew-1", TurnOrigin::Host), "crew-1");
    for goes_on in [
        "subagent-wake-1",
        "claude-limit-1",
        "codex-limit-1",
        "antigravity-limit-1",
    ] {
        assert_eq!(work_in(goes_on, TurnOrigin::Host), "crew-1", "{goes_on}");
    }
    assert_eq!(work_in("own-1", TurnOrigin::User), "own-1");
    assert_eq!(work_in("subagent-wake-2", TurnOrigin::Host), "own-1");

    // A sub-agent of the group's turn reports after that.
    wakes_for(&chat, "subagent-wake-3", "crew-1".to_string());
    assert_eq!(work_in("subagent-wake-3", TurnOrigin::Host), "crew-1");
    assert_eq!(work_in("own-2", TurnOrigin::User), "own-2");
    // One that never came is for no other turn.
    wakes_for(&chat, "subagent-wake-4", "crew-1".to_string());
    assert_eq!(work_in("subagent-wake-5", TurnOrigin::Host), "own-2");
}

#[tokio::test]
async fn a_helper_works_for_the_turn_that_started_it() {
    let host = host(&["ana"], Some("ana"));
    let _installed = test_install::install(Arc::clone(&host.engine));
    host.set_group_approvals(SubagentApprovals::Ask);
    let turn = host.send("Go", &[]).remove(0);
    let in_group = chat_turn_id(&turn.id);
    let (sink, chat) = (&host.engine.sink, chat_of("ana"));
    let origin = |work: WorkTurn| crate::acp::manager::ChildOrigin {
        root_session_id: chat.clone(),
        parent_session_id: chat.clone(),
        parent_dispatch_id: None,
        dispatch_id: "termul-subagent:run".into(),
        depth: 1,
        auto_approve: true,
        work,
    };
    // On a connection that never sees its chat's turn, and on the chat's own.
    let (mut apart, mut same) = (DriverState::new(), DriverState::new());
    sink.note_prompt_accepted(&chat, Some(&in_group), TurnOrigin::Host);
    apart.seed_child_route(&origin(WorkTurn::of_chat(&chat)), "helper");
    same.register_subagent(&chat, "native").unwrap();
    same.register_subagent("native", "nested").unwrap();
    host.chat_ends(&in_group);
    sink.note_prompt_accepted(&chat, Some("own-1"), TurnOrigin::User);
    for helper in ["of-own", "also-own"] {
        same.register_subagent(&chat, helper).unwrap();
    }

    let group = Some(in_group.clone());
    assert_eq!(apart.subagent_work("helper"), group);
    assert_eq!(same.subagent_work("native"), group);
    assert_eq!(same.subagent_work("nested"), group);
    let own = Some("own-1".to_string());
    assert_eq!(same.subagent_work("of-own"), own);
    assert_eq!(same.subagent_work(&chat), None);

    // The group's turn gives the user's own helpers more to do, whether the
    // group asks or not.
    host.chat_ends("own-1");
    sink.note_prompt_accepted(&chat, Some(&in_group), TurnOrigin::Host);
    for (helper, approvals, for_group) in [
        ("of-own", SubagentApprovals::Ask, 3),
        ("also-own", SubagentApprovals::AllowAll, 4),
    ] {
        host.set_group_approvals(approvals);
        same.end_subagent(helper).unwrap();
        same.resume_subagent(helper).unwrap();
        assert_eq!(same.subagent_work(helper), group, "{helper}");
        // With `native` and `nested`, which still run.
        let mut at_work = sink.helpers_of(&chat);
        at_work.retain(|turn| *turn == in_group);
        assert_eq!(at_work.len(), for_group, "{helper}");
    }

    // Then the group does not ask, but the member's own idea does. Once the
    // helper asks for that, the group's turn does not end it, nor does the
    // user's.
    let alone = Some("idea-1-self".to_string());
    let mut ended = in_group.as_str();
    for (turn, origin) in [
        ("idea-1-self", TurnOrigin::Host),
        (in_group.as_str(), TurnOrigin::Host),
        ("own-2", TurnOrigin::User),
    ] {
        host.chat_ends(ended);
        sink.note_prompt_accepted(&chat, Some(turn), origin);
        same.end_subagent("of-own").unwrap();
        same.resume_subagent("of-own").unwrap();
        assert_eq!(same.subagent_work("of-own"), alone, "{turn}");
        ended = turn;
    }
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
        json!({ "agentId": "helper", "sessionId": group_chat_of("ana"), "questionId": "q-1" });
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
    let (own, end_own, own_runs) = hold();
    let (held, release, runs) = hold();
    host.agent("ana", vec![own, held]);
    let own = host.own_turn("ana");
    own_runs.await.unwrap();
    let turn = host.send("Go", &[]).remove(0);
    runs.await.unwrap();
    host.raise_question_in(&chat_of("ana"), "q-1");
    assert_eq!(host.waits_on(&turn.id), None);
    host.raise_question_in(&group_chat_of("ana"), "q-2");
    assert_eq!(host.waits_on(&turn.id), Some(json!("q-2")));
    release.send(()).unwrap();
    host.ended(&turn.id).await;
    end_own.send(()).unwrap();
    assert!(own.await.unwrap());
}

#[tokio::test]
async fn a_question_left_from_an_earlier_turn_stays_out_of_the_next() {
    let host = host(&["ana"], Some("ana"));
    let _installed = test_install::install(Arc::clone(&host.engine));
    host.relay
        .set_question_rendezvous(Arc::new(QuestionRendezvous::new(Arc::clone(&host.acp))));
    let (first, end_first, first_runs) = hold();
    let (held, release, runs) = hold();
    host.agent("ana", vec![first, held]);
    let first = host.send("Go", &[]).remove(0);
    first_runs.await.unwrap();
    host.raise_question("q-first");
    assert_eq!(host.waits_on(&first.id), Some(json!("q-first")));
    let turn = host.send("And this", &[]).remove(0);
    end_first.send(()).unwrap();
    runs.await.unwrap();
    host.until(&turn.id, |turn| turn.chat_id.is_some()).await;
    assert_eq!(host.waits_on(&turn.id), None);
    host.raise_question("q-second");
    assert_eq!(host.waits_on(&turn.id), Some(json!("q-second")));
    release.send(()).unwrap();
    host.ended(&turn.id).await;
}

#[test]
fn a_long_question_is_cut_to_what_can_still_be_answered() {
    let long = "x".repeat(5000);
    let mut options = vec![
        json!({ "label": "Yes", "description": long }),
        json!({ "label": "No", "value": long }),
    ];
    options.extend((0..30).map(|i| json!({ "label": format!("Option {i}") })));
    let asked = json!({ "questionId": "q", "question": long, "options": options });
    let shown = in_chat::question(&asked);
    assert_eq!(shown["text"].as_str().unwrap().len(), 4096);
    let options = shown["options"].as_array().unwrap();
    assert_eq!(options.len(), 20);
    assert_eq!(options[0]["description"].as_str().unwrap().len(), 256);
    assert_eq!(options[1], json!({ "label": "Option 0" }));
    assert_eq!(shown["truncated"], true);
}

#[tokio::test]
async fn a_turns_steps_are_its_own_and_hold_no_arguments() {
    let dir = tempfile::tempdir().unwrap();
    let persistence = SessionPersistence::open(dir.path().join("sessions"))
        .await
        .unwrap();
    persistence
        .register_session(SessionRegistration {
            session_id: group_chat_of("ana"),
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
            json!({ "agentId": "ana-agent", "sessionId": group_chat_of("ana"), "toolCall": call });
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

    persistence
        .delete_session(&group_chat_of("ana"))
        .await
        .unwrap();
    assert_eq!(host.engine.turn_steps(&one.id).await.unwrap(), vec![]);
    let unknown = host.engine.turn_steps("nothing").await.unwrap_err();
    assert_eq!(unknown.code(), "not_found");
}
