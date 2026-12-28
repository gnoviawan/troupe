//! For which turn of a crew member's chat a sub-agent works. Its approvals
//! follow what that turn is for.

use std::sync::Arc;

use super::profiles::SubagentProfile;
use super::run::{RunId, RunState, SendError, SendOutcome, SendRequest};
use super::send::send_tests::{
    harness, harness_with_modes, start_req, wait_settled, SendHarness, CHAT,
};
use crate::acp::AcpManager;
use crate::crew::rooms::model::{chat_turn_id, Entry, Target};
use crate::crew::rooms::store::{RoomStore, DB_FILE_NAME};
use crate::crew::rooms::{test_install, RoomsEngine, RoomsSink};
use crate::crew::{test_member, CrewGroup, CrewStore, MemberId};
use crate::web::prompt_turn::TurnOrigin;
use crate::web::{EventSink, WsRelaySink};

/// The rooms of a crew with one member, whose chat is `chat`.
pub(super) fn rooms(dir: &std::path::Path, chat: &str) -> (Arc<RoomsEngine>, Arc<RoomsSink>) {
    rooms_of(&Arc::new(CrewStore::open(dir)), dir, chat)
}

/// The same for `crew`, which gets that member: `ana`.
pub(crate) fn rooms_of(
    crew: &Arc<CrewStore>,
    dir: &std::path::Path,
    chat: &str,
) -> (Arc<RoomsEngine>, Arc<RoomsSink>) {
    let view = crew.upsert_member(test_member("ana"), None).unwrap();
    let hire = view.state.member("ana").unwrap().created_at;
    crew.set_member_chat(&MemberId::parse("ana").unwrap(), hire, Some(chat))
        .unwrap();
    let sink = RoomsSink::new();
    let engine = RoomsEngine::new(
        RoomStore::open(&dir.join(DB_FILE_NAME)).unwrap(),
        Arc::clone(crew),
        Arc::new(AcpManager::new(vec![])),
        Arc::new(WsRelaySink::new()),
        Arc::clone(&sink),
        Box::new(|_| None),
    );
    (engine, sink)
}

impl SendHarness {
    fn works_for(&self, run: &RunId) -> Option<String> {
        self.engine.ledger.lock().runs[run].work.get()
    }

    async fn starts(&self, task: &str) -> RunId {
        let started = self.engine.start(self.caller.clone(), start_req(task));
        started.await.expect("run starts").run
    }

    /// The runs of this agent start in `mode`.
    fn set_profile_mode(&self, mode: &str) {
        self.set_profile("mode", mode.into());
    }

    /// The runs of this agent start with `value` for `key` of its profile.
    fn set_profile(&self, key: &str, value: serde_json::Value) {
        let mut profile = serde_json::json!({
            "id": "mock-sub", "agentId": "mock-sub", "enabled": true
        });
        profile[key] = value;
        let profile: SubagentProfile = serde_json::from_value(profile).unwrap();
        self.engine
            .update_settings(|settings| settings.profiles = vec![profile])
            .unwrap();
    }

    /// The mode a run says it is in once it settled.
    async fn mode_of(&self, run: &RunId) -> Option<String> {
        wait_settled(&self.engine, &self.caller, run).await.result
    }

    /// Whether a device that may not approve is held back in the session of
    /// `run`.
    fn is_held(&self, run: &RunId) -> bool {
        let session = {
            let ledger = self.engine.ledger.lock();
            ledger.runs[run].session_id.clone().unwrap()
        };
        self.engine.child_asks_first(&session.0)
    }

    async fn sends(&self, run: &RunId) {
        self.says(run, "one more thing").await;
    }

    async fn says(&self, run: &RunId, message: &str) {
        self.tries(run, message).await.expect("message sent");
    }

    async fn tries(&self, run: &RunId, message: &str) -> Result<SendOutcome, SendError> {
        let request = SendRequest {
            subagent_id: run.0.clone(),
            message: message.to_string(),
            interrupt: false,
        };
        self.engine.send(self.caller.clone(), request).await
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_run_works_for_the_turn_that_gave_it_its_work() {
    let Some(test) = harness(true, false) else {
        return;
    };
    let _serial = crate::acp::manager::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    let dir = tempfile::tempdir().unwrap();
    let (engine, sink) = rooms(dir.path(), CHAT);
    let _installed = test_install::install(engine);
    let group = Some("crew-1".to_string());
    let own = Some("own-1".to_string());

    sink.note_prompt_accepted(CHAT, Some("crew-1"), TurnOrigin::Host);
    let run = test.starts("finish").await;
    assert_eq!(test.works_for(&run), group);
    wait_settled(&test.engine, &test.caller, &run).await;
    sink.note_prompt_accepted(CHAT, Some("own-1"), TurnOrigin::User);
    assert_eq!(test.works_for(&run), group);
    // It was done, so what it does now is the user's.
    test.sends(&run).await;
    assert_eq!(test.works_for(&run), own);
    wait_settled(&test.engine, &test.caller, &run).await;

    // One that still works counts for the group as soon as that has more for it.
    let live = test.starts("gated").await;
    assert_eq!(test.works_for(&live), own);
    sink.note_prompt_accepted(CHAT, Some("crew-1"), TurnOrigin::Host);
    test.sends(&live).await;
    assert_eq!(test.works_for(&live), group);
    sink.note_prompt_accepted(CHAT, Some("own-2"), TurnOrigin::User);
    test.sends(&live).await;
    assert_eq!(test.works_for(&live), group);
    test.release();
    wait_settled(&test.engine, &test.caller, &live).await;
}

/// The user's profile may have a sub-agent never ask. In work for a group that
/// asks, or that may, it runs in an asking mode all the same.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_run_for_an_asking_group_runs_in_an_asking_mode_whatever_its_profile_says() {
    let modes = "default;default,acceptEdits,bypassPermissions";
    let Some(test) = harness_with_modes(modes) else {
        return;
    };
    let _serial = crate::acp::manager::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    test.set_profile_mode("bypassPermissions");
    let dir = tempfile::tempdir().unwrap();
    let (engine, sink) = rooms(dir.path(), CHAT);
    let _installed = test_install::install(engine);
    let mode = |id: &str| Some(format!("mode={id}"));

    sink.note_prompt_accepted(CHAT, Some("crew-1"), TurnOrigin::Host);
    let run = test.starts("mode").await;
    assert_eq!(test.mode_of(&run).await, mode("default"));
    test.says(&run, "mode").await;
    assert_eq!(test.mode_of(&run).await, mode("default"));
    assert!(test.is_held(&run));
    assert!(!test.engine.child_asks_first("another"));

    // Done, it gets more to do from the user.
    sink.note_prompt_accepted(CHAT, Some("own-1"), TurnOrigin::User);
    test.says(&run, "mode").await;
    assert_eq!(test.mode_of(&run).await, mode("bypassPermissions"));
    assert!(!test.is_held(&run));
    let own = test.starts("mode").await;
    assert_eq!(test.mode_of(&own).await, mode("bypassPermissions"));

    // The group gives a run more to do that still works for the user.
    let live = test.starts("gated").await;
    sink.note_prompt_accepted(CHAT, Some("crew-1"), TurnOrigin::Host);
    test.says(&live, "mode").await;
    test.release();
    assert_eq!(test.mode_of(&live).await, mode("default"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_run_for_an_asking_group_on_an_agent_that_never_asks_does_not_start() {
    let Some(test) = harness_with_modes("yolo;yolo,bypassPermissions") else {
        return;
    };
    let _serial = crate::acp::manager::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    let dir = tempfile::tempdir().unwrap();
    let (engine, sink) = rooms(dir.path(), CHAT);
    let _installed = test_install::install(engine);
    sink.note_prompt_accepted(CHAT, Some("own-1"), TurnOrigin::User);
    let run = test.starts("mode").await;
    assert_eq!(test.mode_of(&run).await, Some("mode=yolo".to_string()));

    sink.note_prompt_accepted(CHAT, Some("crew-1"), TurnOrigin::Host);
    let refused = test.engine.start(test.caller.clone(), start_req("mode"));
    let refused = refused.await.unwrap_err().to_string();
    assert!(refused.contains("has to ask first"), "{refused}");
    assert!(refused.contains("use another agent"), "{refused}");
}

/// The host does not know this agent, so the name of its mode is not enough for
/// work the member began by itself: not at the start, not for a run that is done
/// and not for one that still works.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_run_on_an_unknown_agent_gets_no_work_a_member_began_by_itself() {
    let Some(test) = harness_with_modes("default;default") else {
        return;
    };
    let _serial = crate::acp::manager::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    let dir = tempfile::tempdir().unwrap();
    let (engine, sink) = rooms(dir.path(), CHAT);
    let _installed = test_install::install(engine);
    let why = "does not know a mode of this agent";

    sink.note_prompt_accepted(CHAT, Some("crew-1"), TurnOrigin::Host);
    let run = test.starts("mode").await;
    assert_eq!(test.mode_of(&run).await, Some("mode=default".to_string()));

    sink.note_prompt_accepted(CHAT, Some("idea-1-self"), TurnOrigin::Host);
    let started = test.engine.start(test.caller.clone(), start_req("mode"));
    let refused = started.await.unwrap_err().to_string();
    assert!(refused.contains(why), "{refused}");
    let refused = test.tries(&run, "mode").await.unwrap_err().to_string();
    assert!(refused.contains(why), "{refused}");

    // After the others: all sessions of this agent have the same id.
    sink.note_prompt_accepted(CHAT, Some("own-1"), TurnOrigin::User);
    let live = test.starts("gated").await;
    sink.note_prompt_accepted(CHAT, Some("idea-2-self"), TurnOrigin::Host);
    test.says(&live, "mode").await;
    test.release();
    let settled = wait_settled(&test.engine, &test.caller, &live).await;
    assert_eq!(settled.state, RunState::Failed);
    let error = settled.error.expect("an error");
    assert!(error.contains(why), "{error}");
}

/// A turn of `group`, as the chat of `ana` names it.
pub(crate) fn turn_of(crew: &CrewStore, rooms: &RoomsEngine, group: &str) -> String {
    let hire = crew.state().member("ana").unwrap().created_at;
    let target = Target {
        member_id: "ana".to_string(),
        name: "Ana".to_string(),
        hire: i64::try_from(hire).unwrap(),
    };
    let posted = rooms.store().post(group, "Go", &[], vec![target], None, 1);
    let turn = posted.unwrap().into_iter().find_map(|entry| match entry {
        Entry::Turn(turn) => Some(chat_turn_id(&turn.id)),
        Entry::Message(_) => None,
    });
    turn.unwrap()
}

/// What a run does counts for one turn. So one that still works for a group, or
/// in work begun alone, takes no work for someone else: its earlier work would
/// count for that too. One that works for no one of them takes it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_run_that_still_works_for_someone_takes_no_work_for_someone_else() {
    let _serial = crate::acp::manager::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    let dir = tempfile::tempdir().unwrap();
    let crew = Arc::new(CrewStore::open(dir.path()));
    let (engine, sink) = rooms_of(&crew, dir.path(), CHAT);
    let _installed = test_install::install(Arc::clone(&engine));
    for (id, approvals) in [("one", "ask"), ("two", "ask"), ("free", "allowAll")] {
        let group = serde_json::json!({
            "id": id, "name": id, "members": ["ana"], "approvals": approvals
        });
        let group: CrewGroup = serde_json::from_value(group).unwrap();
        crew.upsert_group(group).unwrap();
    }
    let of_one = turn_of(&crew, &engine, "one");
    let more_of_one = turn_of(&crew, &engine, "one");
    let of_two = turn_of(&crew, &engine, "two");
    let of_free = turn_of(&crew, &engine, "free");
    let more_of_free = turn_of(&crew, &engine, "free");
    let takes = |turn: &str| {
        let is_own = turn.starts_with("own-");
        let origin = if is_own {
            TurnOrigin::User
        } else {
            TurnOrigin::Host
        };
        sink.note_prompt_accepted(CHAT, Some(turn), origin);
    };
    let (alone, more_alone) = ("idea-1-self", "idea-2-self");

    // The turn the run starts in, and each that has more for it, with the turn
    // it works for then, or `None` when it does not take it.
    let of_a_group = [
        (more_of_one.as_str(), Some(more_of_one.as_str())),
        ("own-2", Some(more_of_one.as_str())),
        (of_two.as_str(), None),
        (of_free.as_str(), None),
        (alone, None),
    ];
    let begun_alone = [
        (alone, Some(alone)),
        (more_alone, Some(more_alone)),
        ("own-2", Some(more_alone)),
        (of_one.as_str(), None),
        (of_free.as_str(), None),
    ];
    // "Just do it": nobody asks, and it is a group's work all the same.
    let of_a_free_group = [
        (of_free.as_str(), Some(of_free.as_str())),
        (more_of_free.as_str(), Some(more_of_free.as_str())),
        ("own-2", Some(more_of_free.as_str())),
        (of_one.as_str(), None),
        (alone, None),
    ];
    // The host does not know this agent, so work begun alone ends in an error.
    for (began, more, end) in [
        (of_one.as_str(), of_a_group, RunState::Completed),
        ("own-1", begun_alone, RunState::Failed),
        ("own-1", of_a_free_group, RunState::Completed),
        (of_free.as_str(), of_a_free_group, RunState::Completed),
    ] {
        let Some(test) = harness_with_modes("default;default") else {
            return;
        };
        // The chat heard how the run before ended. That counts up to the end of the next turn.
        takes("own-before-1");
        takes("own-before-2");
        takes(began);
        let run = test.starts("gated").await;
        let mut works_for = began;
        for (turn, then) in more {
            takes(turn);
            let sent = test.tries(&run, "finish").await;
            match then {
                Some(then) => works_for = then,
                None => {
                    let refused = sent.as_ref().unwrap_err();
                    assert!(matches!(refused, SendError::Busy(_)), "{refused}");
                    let why = refused.to_string();
                    assert!(why.contains("still does other work"), "{why}");
                }
            }
            assert_eq!(sent.is_ok(), then.is_some(), "{began}, then {turn}");
            assert_eq!(test.works_for(&run).as_deref(), Some(works_for), "{turn}");
        }
        test.release();
        let settled = wait_settled(&test.engine, &test.caller, &run).await;
        assert_eq!(settled.state, end, "{began}");
        if end == RunState::Completed {
            // Done, it takes the work of the other group.
            takes(&of_two);
            test.says(&run, "finish").await;
            assert_eq!(test.works_for(&run).as_ref(), Some(&of_two));
            wait_settled(&test.engine, &test.caller, &run).await;
        }
    }
}

/// The agent says yes to the switch, stays where it was and says that too.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_run_that_stays_in_a_mode_that_never_asks_does_not_get_the_groups_work() {
    let _serial = crate::acp::manager::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    for says in ["mode", "option"] {
        let modes = format!("bypassPermissions;default,bypassPermissions;{says}");
        let Some(test) = harness_with_modes(&modes) else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let (engine, sink) = rooms(dir.path(), CHAT);
        let _installed = test_install::install(engine);
        sink.note_prompt_accepted(CHAT, Some("own-1"), TurnOrigin::User);
        let run = test.starts("mode").await;
        let own = Some("mode=bypassPermissions".to_string());
        assert_eq!(test.mode_of(&run).await, own, "{says}");

        sink.note_prompt_accepted(CHAT, Some("crew-1"), TurnOrigin::Host);
        let started = test.engine.start(test.caller.clone(), start_req("mode"));
        let refused = started.await.unwrap_err().to_string();
        assert!(refused.contains("did not switch"), "{says}: {refused}");
        let request = SendRequest {
            subagent_id: run.0.clone(),
            message: "mode".to_string(),
            interrupt: false,
        };
        let sent = test.engine.send(test.caller.clone(), request).await;
        let refused = sent.unwrap_err().to_string();
        assert!(refused.contains("did not switch"), "{says}: {refused}");
    }
}

/// An option can turn every question off in any mode. What counts is the value
/// the agent has, not the one the profile asked for.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_run_for_an_asking_group_goes_by_the_options_its_agent_has() {
    let _serial = crate::acp::manager::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    // The agent's own value, with "!" when it refuses another or "+" when a
    // switch of the mode turns it on, the profile's, and whether the agent
    // still asks.
    for (own, profile, asks) in [
        ("false", None, true),
        ("true", None, false),
        ("true", Some("false"), true),
        ("true!", Some("false"), false),
        ("false", Some("true"), false),
        ("false!", Some("true"), true),
        ("false+", None, false),
    ] {
        let modes = format!("default;default,bypassPermissions;;{own}");
        let Some(test) = harness_with_modes(&modes) else {
            return;
        };
        if let Some(value) = profile {
            let options = serde_json::json!({ "auto_approve": value });
            test.set_profile("configOptions", options);
        }
        let dir = tempfile::tempdir().unwrap();
        let (engine, sink) = rooms(dir.path(), CHAT);
        let _installed = test_install::install(engine);
        // The user's own work, which it does either way.
        sink.note_prompt_accepted(CHAT, Some("own-1"), TurnOrigin::User);
        let run = test.starts("mode").await;
        let mode = Some("mode=default".to_string());
        assert_eq!(test.mode_of(&run).await, mode, "{own} {profile:?}");

        sink.note_prompt_accepted(CHAT, Some("crew-1"), TurnOrigin::Host);
        let request = SendRequest {
            subagent_id: run.0.clone(),
            message: "mode".to_string(),
            interrupt: false,
        };
        let sent = test.engine.send(test.caller.clone(), request).await;
        let started = test.engine.start(test.caller.clone(), start_req("mode"));
        let started = started.await;
        if asks {
            sent.expect("message sent");
            assert_eq!(test.mode_of(&run).await, mode, "{own} {profile:?}");
            let started = started.expect("run starts").run;
            assert_eq!(test.mode_of(&started).await, mode, "{own} {profile:?}");
            continue;
        }
        for refused in [
            sent.unwrap_err().to_string(),
            started.unwrap_err().to_string(),
        ] {
            let why = "the option auto_approve turns every question off";
            assert!(refused.contains(why), "{own} {profile:?}: {refused}");
        }
    }
}

/// The option changes while the run works, before it gets the group's work.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_queued_follow_up_goes_by_the_options_the_agent_has_by_then() {
    let _serial = crate::acp::manager::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    for (before, by_then) in [("false", "true"), ("true", "false")] {
        let modes = format!("default;default,bypassPermissions;;{before}");
        let Some(test) = harness_with_modes(&modes) else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let (engine, sink) = rooms(dir.path(), CHAT);
        let _installed = test_install::install(engine);
        sink.note_prompt_accepted(CHAT, Some("own-1"), TurnOrigin::User);
        let run = test.starts(&format!("gated {by_then}")).await;
        sink.note_prompt_accepted(CHAT, Some("crew-1"), TurnOrigin::Host);
        test.says(&run, "mode").await;
        test.release();
        let settled = wait_settled(&test.engine, &test.caller, &run).await;
        if by_then == "false" {
            assert_eq!(settled.result.as_deref(), Some("mode=default"));
            continue;
        }
        assert_eq!(settled.state, RunState::Failed);
        let error = settled.error.expect("an error");
        assert!(error.contains("the option auto_approve"), "{error}");
    }
}

/// Its profile names a mode, which such an agent refuses.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_run_whose_session_names_no_modes_works_for_an_asking_group() {
    let Some(test) = harness_with_modes("") else {
        return;
    };
    let _serial = crate::acp::manager::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    test.set_profile_mode("default");
    let dir = tempfile::tempdir().unwrap();
    let (engine, sink) = rooms(dir.path(), CHAT);
    let _installed = test_install::install(engine);
    sink.note_prompt_accepted(CHAT, Some("crew-1"), TurnOrigin::Host);
    let run = test.starts("finish").await;
    assert_eq!(test.mode_of(&run).await, Some("turn1-done".to_string()));
    test.says(&run, "finish").await;
    assert_eq!(test.mode_of(&run).await, Some("turn1-done".to_string()));
}
