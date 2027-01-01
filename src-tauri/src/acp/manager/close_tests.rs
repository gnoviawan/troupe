#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A close or a delete against an agent in this process that answers late, or
//! never. The clock is paused, so no test waits for real.

use std::sync::Arc;
use std::time::Duration;

use agent_client_protocol::v1::schema::{
    DeleteSessionRequest, ListSessionsResponse, LoadSessionRequest,
};
use agent_client_protocol::{
    Agent, Builder, Channel, Client, ConnectionTo, Responder, UntypedMessage,
};
use parking_lot::Mutex;
use serde_json::{json, Value};
use tokio::sync::mpsc;
use tokio::time::Instant;

use super::*;
use crate::acp::host_mcp::parent::HostPlanServer;
use crate::acp::session::ReopenRefused;
use crate::web::sink::AcpEvent;

const CHAT: &str = "sess-1";

/// The requests the agent got and has not answered.
type Asked = mpsc::UnboundedReceiver<Responder<Value>>;

fn chat_id() -> SessionId {
    SessionId(CHAT.to_string())
}

#[derive(Default)]
struct Closed(Mutex<usize>);

impl EventSink for Closed {
    fn emit(&self, event: &AcpEvent) {
        if event.type_ == events::EVENT_SESSION_CLOSED {
            *self.0.lock() += 1;
        }
    }
}

struct Chat {
    state: Arc<Mutex<DriverState>>,
    plan_server: Arc<HostPlanServer>,
    closed: Arc<Closed>,
}

impl Chat {
    fn open() -> Self {
        let state = Arc::new(Mutex::new(DriverState::new()));
        state.lock().set_session_root(CHAT.to_string(), "/".into());
        Self {
            state,
            plan_server: HostPlanServer::start(vec![], None),
            closed: Arc::default(),
        }
    }

    fn ending(&self) -> EndingSession {
        EndingSession {
            state: self.state.clone(),
            persistence: None,
            plan_server: self.plan_server.clone(),
            sinks: vec![self.closed.clone()],
            agent_id: AgentId("agent-1".to_string()),
            session_id: chat_id(),
            left_copy: None,
            _reserved: ClosingReservation::new(self.state.clone(), CHAT.to_string()),
        }
    }

    async fn close(&self, cx: &ConnectionTo<Agent>) -> Result<(), String> {
        let waiter = self.state.lock().wait_turn_idle(CHAT);
        let request = async {
            let request = CloseSessionRequest::new(&chat_id());
            cx.send_request(request).block_task().await
        };
        self.ending().close(waiter, request).await
    }

    async fn delete(&self, cx: &ConnectionTo<Agent>) -> Result<(), String> {
        let request = cx.send_request(DeleteSessionRequest::new(&chat_id()));
        self.ending().delete(request.block_task()).await
    }

    fn begin_reopen(&self) -> ReopenReservation {
        ReopenReservation::try_new(self.state.clone(), CHAT.to_string()).expect("no turn runs")
    }

    /// `session/load`, with the steps of the command loop that a close can
    /// overtake.
    async fn load(&self, cx: &ConnectionTo<Agent>) -> Result<SessionReopenOutcome, String> {
        let reopen = self.begin_reopen();
        let request = ReopenRequest {
            op: "session/load",
            session_id: CHAT,
            cwd: "/",
            additional_directories: &[],
            supports_session_list: false,
        };
        let result = run_session_reopen_with(
            request,
            &self.state,
            |cwd, _| {
                let request = LoadSessionRequest::new(&chat_id(), cwd);
                reopen.unless_closed(cx.send_request(request).block_task())
            },
            |_| async { Ok(ListSessionsResponse::new(vec![])) },
        )
        .await;
        let request = CloseSessionRequest::new(&chat_id());
        let request = async { cx.send_request(request).block_task().await };
        close_overtaken_reopen(&reopen, &chat_id(), request).await;
        reopen.settle(result)
    }

    fn is_open(&self) -> bool {
        self.state.lock().session_root(CHAT).is_some()
    }

    fn closed_events(&self) -> usize {
        *self.closed.0.lock()
    }

    fn starts_a_turn(&self) -> bool {
        self.state.lock().try_begin_turn(CHAT).is_some()
    }
}

/// More than any test here takes. A test that waits for a request that never
/// comes fails with this at once, because the clock is paused.
const HANGS: Duration = Duration::from_secs(600);

/// Run `test` on a connection to an agent that hands every request over
/// instead of answering it.
async fn with_agent(test: impl AsyncFnOnce(&ConnectionTo<Agent>, Asked)) {
    let (asked_tx, asked) = mpsc::unbounded_channel();
    let (agent_channel, client_channel) = Channel::duplex();
    let agent = Builder::new(Agent).on_receive_request(
        async move |_request: UntypedMessage,
                    responder: Responder<Value>,
                    _cx: ConnectionTo<Client>| {
            let _ = asked_tx.send(responder);
            Ok(())
        },
        agent_client_protocol::on_receive_request!(),
    );
    let run = async {
        let agent = tokio::task::spawn_local(async move {
            let _ = agent.connect_to(agent_channel).await;
        });
        let ran = Builder::new(Client)
            .connect_with(client_channel, async |cx: ConnectionTo<Agent>| {
                test(&cx, asked).await;
                Ok(())
            })
            .await;
        agent.abort();
        ran.expect("the connection holds");
    };
    let ran = tokio::task::LocalSet::new();
    let ran = tokio::time::timeout(HANGS, ran.run_until(run)).await;
    ran.expect("the test waits for something that does not come");
}

/// Answer what the agent still owes, and let the answer arrive.
async fn answer_late(asked: &mut Asked) {
    let owed = asked.try_recv().expect("the agent was asked");
    let _ = owed.respond(json!({}));
    tokio::time::sleep(Duration::from_secs(1)).await;
}

#[tokio::test(start_paused = true)]
async fn a_close_without_an_answer_drops_the_chat_after_30_seconds() {
    with_agent(async |cx, mut asked| {
        let chat = Chat::open();
        let began = Instant::now();
        let error = chat.close(cx).await.expect_err("not a clean close");
        assert_eq!(error, "the agent did not answer session/close within 30s");
        assert_eq!(began.elapsed().as_secs(), 30);
        assert!(!chat.is_open());
        assert_eq!(chat.closed_events(), 1);

        // The chat is open again, and works, when the old answer comes.
        chat.state
            .lock()
            .set_session_root(CHAT.to_string(), "/".into());
        assert!(chat.starts_a_turn(), "the chat is free again");
        answer_late(&mut asked).await;
        assert!(chat.is_open());
        assert!(chat.state.lock().is_turn_active(CHAT));
        assert_eq!(chat.closed_events(), 1);
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn a_delete_without_an_answer_fails_after_30_seconds_and_keeps_the_chat() {
    with_agent(async |cx, mut asked| {
        let chat = Chat::open();
        let began = Instant::now();
        let error = chat.delete(cx).await.expect_err("not deleted");
        assert_eq!(error, "the agent did not answer session/delete within 30s");
        assert_eq!(began.elapsed().as_secs(), 30);
        assert!(chat.is_open());
        assert!(chat.starts_a_turn(), "the chat is free again");
        answer_late(&mut asked).await;
        assert!(chat.is_open());
        assert!(chat.state.lock().is_turn_active(CHAT));
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn an_answer_just_before_the_limit_counts() {
    with_agent(async |cx, mut asked| {
        let answers = tokio::task::spawn_local(async move {
            for _ in 0..2 {
                let owed = asked.recv().await.expect("the agent was asked");
                tokio::time::sleep(Duration::from_secs(29)).await;
                let _ = owed.respond(json!({}));
            }
        });
        let chat = Chat::open();
        assert_eq!(chat.close(cx).await, Ok(()));
        assert!(!chat.is_open());
        assert_eq!(chat.closed_events(), 1);

        let chat = Chat::open();
        assert_eq!(chat.delete(cx).await, Ok(()));
        assert!(!chat.is_open());
        answers.await.expect("both answered");
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn a_close_the_agent_refuses_keeps_the_chat() {
    with_agent(async |cx, mut asked| {
        tokio::task::spawn_local(async move {
            let owed = asked.recv().await.expect("the agent was asked");
            let _ = owed.respond_with_internal_error("busy");
        });
        let chat = Chat::open();
        assert!(chat.close(cx).await.is_err());
        assert!(chat.is_open());
        assert_eq!(chat.closed_events(), 0);
        assert!(chat.starts_a_turn(), "the chat is free again");
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn a_close_whose_turn_does_not_end_drops_the_chat_without_asking_the_agent() {
    with_agent(async |cx, mut asked| {
        let chat = Chat::open();
        assert!(chat.starts_a_turn());
        assert!(chat.close(cx).await.is_err());
        assert!(!chat.is_open());
        assert!(!chat.state.lock().is_turn_active(CHAT));
        assert_eq!(chat.closed_events(), 1);
        assert!(asked.try_recv().is_err());
    })
    .await;
}

/// The agent takes one request at a time: it answers the load after 45
/// seconds, and only then sees the close and the one after it.
#[tokio::test(start_paused = true)]
async fn a_reopen_answered_after_the_close_gave_up_does_not_bring_the_chat_back() {
    // The load has a limit that other tests change.
    let _serial = super::super::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    with_agent(async |cx, mut asked| {
        let chat = Chat::open();
        chat.state.lock().remove_session_root(CHAT);
        let closes = async {
            tokio::time::sleep(Duration::from_secs(1)).await;
            chat.close(cx).await.expect_err("the agent is busy");
            assert_eq!(chat.closed_events(), 1);
        };
        let answers = async {
            let load = asked.recv().await.expect("the load");
            tokio::time::sleep(Duration::from_secs(45)).await;
            let _ = load.respond(json!({}));
            for _ in 0..2 {
                let close = asked.recv().await.expect("a close");
                let _ = close.respond(json!({}));
            }
        };
        let (reopened, (), ()) = tokio::join!(chat.load(cx), closes, answers);
        assert_eq!(reopened, Err(ReopenRefused::Closing.message(CHAT)));
        assert!(!chat.is_open());
        assert_eq!(chat.closed_events(), 1);

        // Another reopen brings it back.
        let answers = async {
            let load = asked.recv().await.expect("the load");
            let _ = load.respond(json!({}));
        };
        let (reopened, ()) = tokio::join!(chat.load(cx), answers);
        assert!(reopened.is_ok());
        assert!(chat.is_open());
    })
    .await;
}

/// The agent works on both at once: it answers the close, and then it has
/// opened the chat. It would keep the chat's process until it stops.
#[tokio::test(start_paused = true)]
async fn a_chat_the_agent_opens_after_its_close_is_closed_again() {
    // The load has a limit that other tests change.
    let _serial = super::super::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    with_agent(async |cx, mut asked| {
        let chat = Chat::open();
        chat.state.lock().remove_session_root(CHAT);
        let answers = async {
            let load = asked.recv().await.expect("the load");
            let close = asked.recv().await.expect("the close");
            let _ = close.respond(json!({}));
            tokio::time::sleep(Duration::from_secs(1)).await;
            let _ = load.respond(json!({}));
            let again = asked.recv().await.expect("another close");
            assert_eq!(again.method(), "session/close");
            let reopen = ReopenReservation::try_new(chat.state.clone(), CHAT.to_string());
            assert_eq!(reopen.err(), Some(ReopenRefused::Closing));
            let _ = again.respond(json!({}));
        };
        let (reopened, closed, ()) = tokio::join!(chat.load(cx), chat.close(cx), answers);
        assert_eq!(closed, Ok(()));
        assert_eq!(reopened, Err(ReopenRefused::Closing.message(CHAT)));
        assert!(!chat.is_open());
        assert_eq!(chat.closed_events(), 1);
        drop(chat.begin_reopen());
    })
    .await;
}

/// Only the later one may say what happens to the chat and its writer.
#[tokio::test]
async fn a_close_ends_the_reopen_before_it_and_not_the_one_after() {
    let chat = Chat::open();
    chat.state.lock().remove_session_root(CHAT);
    let first = chat.begin_reopen();
    assert_eq!(first.settle(Ok(())), Ok(()));

    let _ = chat.state.lock().begin_close_session(CHAT);
    assert!(first.close_again().is_none(), "the agent did not take it");
    let closed = Err(ReopenRefused::Closing.message(CHAT));
    assert_eq!(first.settle(Ok(())), closed);
    assert!(!first.is_replaced(), "nobody else has the chat");
    let mut asked = false;
    let ask = async {
        asked = true;
        Ok(())
    };
    assert!(first.unless_closed(ask).await.is_err());
    assert!(!asked, "the agent would open the chat again");

    let accepted = chat.begin_reopen();
    assert!(accepted.unless_closed(async { Ok(()) }).await.is_ok());
    assert!(accepted.close_again().is_none(), "nobody closed it");
    drop(first);
    let first = accepted;
    let _ = chat.state.lock().begin_close_session(CHAT);
    assert!(first.close_again().is_some());

    let second = chat.begin_reopen();
    assert!(first.close_again().is_none(), "the second one may have it");
    assert_eq!(first.settle(Ok(())), closed);
    assert!(first.is_replaced());
    assert_eq!(second.settle(Ok(())), Ok(()));
    assert!(!second.is_replaced());
}
