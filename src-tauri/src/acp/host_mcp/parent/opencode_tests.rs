use serde_json::json;

use super::*;
use crate::acp::vendor::opencode::{live_for_test, Live};

struct Rig {
    server: Arc<HostPlanServer>,
    agent: String,
    live: Arc<Live>,
    seen: Arc<Seen>,
    shared: Option<(String, String)>,
    runtime: tokio::runtime::Runtime,
}

impl Rig {
    fn new(sessions: &[&str]) -> Self {
        let agent = format!("oc-{}", Uuid::new_v4());
        let mut rig = Self {
            server: HostPlanServer::start(vec![], None),
            live: live_for_test(&agent, sessions),
            agent,
            seen: Arc::default(),
            shared: None,
            runtime: tokio::runtime::Runtime::new().unwrap(),
        };
        for session in sessions {
            rig.open(session);
        }
        rig
    }

    fn open(&mut self, session: &str) -> String {
        let (_, token, id) = self.server.register_session(&self.agent);
        if self.shared.is_none() {
            self.shared = share(&self.agent, &token, &id, &self.seen);
        }
        self.server.bind_session(&token, session);
        token
    }

    fn send(&self, req: FrameRequest) -> FrameReply {
        let (token, _) = self.shared.clone().unwrap();
        self.runtime
            .block_on(self.server.process_request(FrameRequest { token, ..req }, std::future::pending()))
    }

    fn plan(&self, caller: Option<&str>) -> FrameReply {
        let (_, id) = self.shared.clone().unwrap();
        self.send(FrameRequest {
            session_id: opencode::with_caller(&id, caller),
            todos: serde_json::from_value(json!([{ "content": "x" }])).unwrap(),
            ..FrameRequest::default()
        })
    }

    fn planned(&self, session: &str) -> bool {
        self.server.plan_cached_for_test(session)
    }
}

#[test]
fn each_call_goes_to_the_chat_that_made_it() {
    let rig = Rig::new(&["a", "b"]);
    assert!(rig.plan(Some("a")).ok);
    assert!(rig.planned("a") && !rig.planned("b"));
    rig.server.unregister_session(&rig.agent, "a");
    assert!(rig.plan(Some("b")).ok, "the token outlives the session it came from");
    assert!(rig.planned("b"));
}

#[test]
fn a_child_calls_for_its_chat() {
    let rig = Rig::new(&["a", "b"]);
    rig.live.adopt_for_test("kid", "b");
    assert!(rig.plan(Some("kid")).ok);
    assert!(rig.planned("b") && !rig.planned("a"));
}

#[test]
fn an_unknown_caller_takes_the_only_chat() {
    let rig = Rig::new(&["a"]);
    assert!(rig.plan(Some("who")).ok);
    assert!(rig.planned("a"));
    assert!(rig.plan(None).ok);
}

#[test]
fn an_unknown_caller_among_several_chats_is_refused() {
    let rig = Rig::new(&["a", "b"]);
    for caller in [Some("who"), None] {
        let reply = rig.plan(caller);
        assert_eq!(reply.code.as_deref(), Some("AMBIGUOUS_SESSION"));
    }
    assert!(!rig.planned("a") && !rig.planned("b"));
}

#[test]
fn a_session_of_another_process_is_out_of_reach() {
    let rig = Rig::new(&["a", "b"]);
    let (_, token, _) = rig.server.register_session("other");
    rig.server.bind_session(&token, "elsewhere");
    live_for_test("other-oc", &["elsewhere"]);
    assert!(!rig.plan(Some("elsewhere")).ok);
    assert!(!rig.planned("elsewhere"));
}

#[test]
fn a_held_chat_is_not_swapped_for_another_active_one() {
    let rig = Rig::new(&["a", "b"]);
    let (_, token, _) = rig.server.register_session("other");
    rig.server.bind_session(&token, "a");
    rig.server.begin_turn(&rig.agent, "b");
    assert_eq!(rig.plan(Some("a")).code.as_deref(), Some("NO_ACTIVE_TURN"));
    assert!(!rig.planned("b"));
}

#[test]
fn sessions_without_tools_and_closed_ones_are_refused() {
    let mut rig = Rig::new(&["a", "b"]);
    rig.seen.opened("a");
    rig.seen.opened("b");
    rig.seen.closed("b");
    rig.server.unregister_session(&rig.agent, "b");
    assert_eq!(rig.plan(Some("b")).code.as_deref(), Some("NO_ACTIVE_TURN"));
    rig.seen.opened("helper");
    let reply = rig.plan(Some("helper"));
    assert_eq!(reply.error.as_deref(), Some("Troupe tools are off in this session"));
    assert!(!rig.planned("a"));
    rig.seen.closed("helper");
    rig.open("c");
    assert!(rig.plan(Some("c")).ok);
}

#[test]
fn the_token_ends_with_the_last_session() {
    let rig = Rig::new(&["a"]);
    rig.server.unregister_session(&rig.agent, "a");
    assert_eq!(rig.plan(Some("a")).error.as_deref(), Some("auth rejected"));
}

#[test]
fn only_issued_credentials_are_exchanged() {
    let rig = Rig::new(&["a"]);
    let (_, token, id) = rig.server.register_session(&rig.agent);
    assert!(issued(&rig.agent, &token, &id));
    assert!(share("other", &token, &id, &rig.seen).is_none());
    assert!(share(&rig.agent, &token, "wrong", &rig.seen).is_none());
    let describe = rig.send(FrameRequest {
        session_id: rig.shared.clone().unwrap().1,
        kind: FrameKind::Describe,
        ..FrameRequest::default()
    });
    assert!(describe.ok);
    let forged = rig.send(FrameRequest { session_id: opencode::new_id(), ..FrameRequest::default() });
    assert_eq!(forged.error.as_deref(), Some("auth rejected"));
}
