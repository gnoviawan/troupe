//! For which turn of a crew member's chat a sub-agent works. Its approvals
//! follow what that turn is for.

use std::sync::Arc;

use super::run::{RunId, SendRequest};
use super::send::send_tests::{harness, start_req, wait_settled, SendHarness, CHAT};
use crate::acp::AcpManager;
use crate::crew::rooms::store::{RoomStore, DB_FILE_NAME};
use crate::crew::rooms::{test_install, RoomsEngine, RoomsSink};
use crate::crew::{test_member, CrewStore, MemberId};
use crate::web::prompt_turn::TurnOrigin;
use crate::web::{EventSink, WsRelaySink};

/// The rooms of a crew with one member, whose chat is `chat`.
pub(super) fn rooms(dir: &std::path::Path, chat: &str) -> (Arc<RoomsEngine>, Arc<RoomsSink>) {
    let crew = Arc::new(CrewStore::open(dir));
    let view = crew.upsert_member(test_member("ana"), None).unwrap();
    let hire = view.state.member("ana").unwrap().created_at;
    crew.set_member_chat(&MemberId::parse("ana").unwrap(), hire, Some(chat))
        .unwrap();
    let sink = RoomsSink::new();
    let engine = RoomsEngine::new(
        RoomStore::open(&dir.join(DB_FILE_NAME)).unwrap(),
        crew,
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

    async fn sends(&self, run: &RunId) {
        let request = SendRequest {
            subagent_id: run.0.clone(),
            message: "one more thing".to_string(),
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
