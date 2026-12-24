//! For which turn of a crew member's chat a sub-agent works. Its approvals
//! follow what that turn is for.

use std::sync::Arc;

use super::profiles::SubagentProfile;
use super::run::{RunId, SendRequest};
use super::send::send_tests::{
    harness, harness_with_modes, start_req, wait_settled, SendHarness, CHAT,
};
use crate::acp::AcpManager;
use crate::crew::rooms::store::{RoomStore, DB_FILE_NAME};
use crate::crew::rooms::{test_install, RoomsEngine, RoomsSink};
use crate::crew::{test_member, CrewStore, MemberId};
use crate::web::prompt_turn::TurnOrigin;
use crate::web::{EventSink, WsRelaySink};

/// The rooms of a crew with one member, whose chat is `chat`.
pub(super) fn rooms(dir: &std::path::Path, chat: &str) -> (Arc<RoomsEngine>, Arc<RoomsSink>) {
    rooms_of(&Arc::new(CrewStore::open(dir)), dir, chat)
}

/// The same for `crew`, which gets that member: `ana`.
pub(super) fn rooms_of(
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
        let profile = serde_json::json!({
            "id": "mock-sub", "agentId": "mock-sub", "enabled": true, "mode": mode
        });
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
        let request = SendRequest {
            subagent_id: run.0.clone(),
            message: message.to_string(),
            interrupt: false,
        };
        let sent = self.engine.send(self.caller.clone(), request);
        sent.await.expect("message sent");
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

    // One that still works does both, so it asks as soon as one of them asks.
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
