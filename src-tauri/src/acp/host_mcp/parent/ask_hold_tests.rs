use std::sync::Arc;

use serde_json::Value;

use super::*;
use crate::acp::events::{EVENT_QUESTION_CANCELLED, EVENT_QUESTION_REQUEST};

#[derive(Default)]
struct Cards(Mutex<Vec<String>>);

impl crate::web::EventSink for Cards {
    fn emit(&self, event: &crate::web::sink::AcpEvent) {
        self.0.lock().push(event.type_.to_string());
    }
}

struct Rig {
    server: Arc<HostPlanServer>,
    cards: Arc<Cards>,
}

fn input(question: &str, options: &[&str]) -> TermulAskUserInput {
    let options: Vec<Value> = options.iter().map(|o| json!({ "label": o })).collect();
    serde_json::from_value(json!({ "question": question, "options": options })).unwrap()
}

impl Rig {
    fn new() -> Self {
        let cards = Arc::new(Cards::default());
        let server = HostPlanServer::start(vec![cards.clone()], None);
        server.set_ask_limit_for_tests("codex", Duration::from_millis(20));
        Self { server, cards }
    }

    fn count(&self, kind: &str) -> usize {
        self.cards.0.lock().iter().filter(|k| *k == kind).count()
    }

    fn call(
        &self,
        agent: &'static str,
        session: &'static str,
        input: TermulAskUserInput,
    ) -> tokio::task::JoinHandle<Value> {
        let server = self.server.clone();
        tokio::spawn(async move {
            let reply = server
                .ask_or_resume(agent, session, session, input, std::future::pending())
                .await;
            reply.result.unwrap()
        })
    }

    async fn ask(&self, question: &str) -> Value {
        self.call("codex", "s", input(question, &["Yes", "No"]))
            .await
            .unwrap()
    }

    async fn held(&self) -> String {
        assert_eq!(self.ask("Ship it?").await["status"], "still_waiting");
        self.server.open_ask_ids().remove(0)
    }
}

async fn until(done: impl Fn() -> bool) {
    for _ in 0..500 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("timed out");
}

#[test]
fn only_codex_has_a_limit() {
    let server = HostPlanServer::start(vec![], None);
    let config = |id: &str| AgentConfig {
        config_id: Some(id.into()),
        name: "a".into(),
        command: "a".into(),
        args: vec![],
        env: HashMap::new(),
        allow_terminal: false,
    };
    server.limit_asks_of("c", &config("acp-registry:codex-acp"));
    server.limit_asks_of("g", &config("acp-registry:gemini"));
    assert_eq!(
        server.ask_limit_for_tests("c"),
        Some(Duration::from_secs(240))
    );
    assert_eq!(server.ask_limit_for_tests("g"), None);
}

#[tokio::test]
async fn the_question_stays_open_and_the_next_call_gets_the_answer() {
    let rig = Rig::new();
    let first = rig.ask("Ship it?").await;
    assert_eq!(first["status"], "still_waiting");
    assert!(first.get("answers").is_none() && first.get("cancelled").is_none());
    assert!(rig.server.waits_for_user("codex", "s"));

    assert_eq!(rig.ask("  ship  IT? ").await["status"], "still_waiting");
    rig.server
        .set_ask_limit_for_tests("codex", Duration::from_secs(30));
    let call = rig.call("codex", "s", input("Ship it?", &["Yes", "No"]));
    until(|| rig.server.held_asks.held.lock().is_empty()).await;
    let id = rig.server.open_ask_ids().remove(0);
    assert!(rig.server.answer_ask(&id, Some(vec!["Yes".into()])));
    assert_eq!(
        call.await.unwrap(),
        json!({ "answers": ["Yes"], "free_text": null, "cancelled": false })
    );
    assert_eq!(rig.count(EVENT_QUESTION_REQUEST), 1);
    assert_eq!(rig.count(EVENT_QUESTION_CANCELLED), 0);
}

#[tokio::test]
async fn an_outcome_between_calls_is_kept() {
    let rig = Rig::new();
    let id = rig.held().await;
    assert!(rig.server.answer_ask(&id, Some(vec!["later".into()])));
    assert!(!rig.server.waits_for_user("codex", "s"));
    assert_eq!(rig.ask("Ship it?").await["free_text"], "later");

    let id = rig.held().await;
    assert!(rig.server.answer_ask(&id, None));
    assert_eq!(rig.ask("Ship it?").await["cancelled"], true);

    let id = rig.held().await;
    assert!(rig
        .server
        .answer_ask_for_session("s", &id, vec!["No".into()])
        .is_some());
    // Reworded, with the same choices.
    assert_eq!(rig.ask("Shall we ship?").await["answers"], json!(["No"]));
    assert_eq!(rig.count(EVENT_QUESTION_REQUEST), 3);
}

#[tokio::test]
async fn other_questions_and_sessions_get_their_own() {
    let rig = Rig::new();
    rig.held().await;
    rig.call("codex", "s", input("Which color?", &["Red"]))
        .await
        .unwrap();
    rig.call("codex", "t", input("Ship it?", &["Yes", "No"]))
        .await
        .unwrap();
    rig.server
        .set_ask_limit_for_tests("other", Duration::from_millis(20));
    rig.call("other", "s", input("Ship it?", &["Yes", "No"]))
        .await
        .unwrap();
    assert_eq!(rig.count(EVENT_QUESTION_REQUEST), 4);
}

#[tokio::test]
async fn the_end_of_a_turn_session_or_agent_clears_held_questions() {
    let rig = Rig::new();
    let empty =
        || rig.server.held_asks.held.lock().is_empty() && rig.server.open_ask_ids().is_empty();

    rig.held().await;
    rig.server.cancel_asks_for_session("s");
    assert!(empty());

    let id = rig.held().await;
    rig.server.answer_ask(&id, Some(vec!["Yes".into()]));
    rig.server.cancel_agent_asks("codex", "s");
    assert!(empty());

    let (_, token, _) = rig.server.register_session("codex");
    rig.server.bind_session(&token, "s");
    rig.held().await;
    rig.server.unregister_session("codex", "s");
    assert!(empty());

    rig.server.begin_unprompted_work("codex", "s");
    rig.held().await;
    rig.server.end_unprompted_work("codex", "s");
    assert!(empty());

    rig.held().await;
    rig.server.forget_ask_limit("codex");
    assert!(empty());
    assert_eq!(rig.count(EVENT_QUESTION_CANCELLED), 3);
}

#[tokio::test]
async fn an_answer_at_the_limit_is_delivered() {
    let rig = Rig::new();
    rig.held().await;
    let open = rig.server.held_asks.held.lock().remove(0);
    rig.server
        .answer_ask(&open.question_id, Some(vec!["No".into()]));
    let reply = rig.server.hold_ask(open).await;
    assert_eq!(reply.result.unwrap()["answers"], json!(["No"]));
}

#[tokio::test]
async fn hanging_up_on_a_resumed_call_withdraws_the_question() {
    let rig = Rig::new();
    rig.held().await;
    let reply = rig
        .server
        .ask_or_resume(
            "codex",
            "s",
            "s",
            input("Ship it?", &[]),
            std::future::ready(()),
        )
        .await;
    assert_eq!(reply.result.unwrap()["cancelled"], true);
    assert_eq!(rig.count(EVENT_QUESTION_CANCELLED), 1);
}

#[tokio::test]
async fn other_agents_wait_on() {
    let rig = Rig::new();
    let call = rig.call("claude", "s", input("Ship it?", &["Yes"]));
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(!call.is_finished());
    let id = rig.server.open_ask_ids().remove(0);
    rig.server.answer_ask(&id, None);
    assert_eq!(call.await.unwrap()["cancelled"], true);
}
