//! Permission and consent cards against a host that closes, refuses and loses answers
//! (gh-2607): a card shows while the host waits for an answer, and only then.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use client::ws::{Command, Output};
use model::acp::Event;
use proptest::prelude::*;
use proptest::sample::Index;
use proptest::test_runner::TestCaseError;
use serde_json::{Value, json};
use troupe_protocol::ws::{SessionSubscribeReply, WsError, WsRequestType};

use crate::State;
use crate::host::Host;

const CHATS: [&str; 2] = ["chat-1", "chat-2"];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    ComputerUse,
    Browser,
    Approval,
}

#[derive(Clone, Debug)]
enum Step {
    /// The host asks for an answer in a chat; this client may miss it.
    Ask { kind: Kind, chat: usize, told: bool },
    /// The user answers a card on screen.
    Press(Index),
    /// The host takes the oldest answer, or refuses it for now.
    Answer { refuse: bool },
    /// Another device answers, or the agent withdraws the request; this client may miss it.
    Close { which: Index, told: bool },
    /// The host says which approvals a chat waits for. Its list never has the other kinds.
    Subscribe(usize),
    /// Reconnect: the answers on the wire are lost, after the host took this many.
    ReplaceLink { taken: usize },
}

fn step() -> impl Strategy<Value = Step> {
    let told = || prop::bool::weighted(0.8);
    let kind = prop_oneof![Just(Kind::ComputerUse), Just(Kind::Browser), Just(Kind::Approval)];
    prop_oneof![
        4 => (kind, 0..2usize, told()).prop_map(|(kind, chat, told)| Step::Ask { kind, chat, told }),
        4 => any::<Index>().prop_map(Step::Press),
        3 => prop::bool::weighted(0.25).prop_map(|refuse| Step::Answer { refuse }),
        2 => (any::<Index>(), told()).prop_map(|(which, told)| Step::Close { which, told }),
        2 => (0..2usize).prop_map(Step::Subscribe),
        1 => (0..3usize).prop_map(|taken| Step::ReplaceLink { taken }),
    ]
}

struct World {
    s: State,
    /// The browser and Computer Use requests this client missed: nothing brings them back.
    missed: BTreeSet<String>,
    /// Every request so far: its kind, its chat and whether the host still waits.
    asked: BTreeMap<String, (Kind, usize, bool)>,
    /// Requests this client was told are closed, or approvals gone from a chat's list.
    told_closed: BTreeSet<String>,
    /// Answers on the wire: call and request.
    wire: VecDeque<(u64, String)>,
    seen: usize,
}

fn request(id: &str, kind: Kind, chat: usize) -> Value {
    let mut out = json!({
        "agentId": "agent-1", "sessionId": CHATS[chat], "requestId": id,
        "options": [{ "optionId": "allow_session" }, { "optionId": "deny" }],
    });
    match kind {
        Kind::ComputerUse => {
            out["_meta"] = json!({ "termul": { "origin_kind": "comu", "comu": { "appName": "Notes", "appId": "com.apple.Notes", "toolName": "comu_click" } } });
        }
        Kind::Browser => {
            out["_meta"] = json!({ "termul": { "origin_kind": "browser", "browser": { "origin": "https://example.com", "targetUrl": "https://example.com/login", "action": "password_submit" } } });
        }
        Kind::Approval => out["toolCall"] = json!({ "toolCallId": "tc-1", "title": "Run tests" }),
    }
    out
}

impl World {
    fn new() -> World {
        let mut s = crate::tests::loaded();
        s.session.host = Some(Host::quiet());
        for chat in CHATS {
            s.install_chat(chat, json!({ "agentId": "agent-1", "turnActive": true, "projectId": "p-a", "cwd": "/w/alpha" }));
        }
        World { seen: s.session.sync.sent.len(), s, missed: BTreeSet::new(), asked: BTreeMap::new(), told_closed: BTreeSet::new(), wire: VecDeque::new() }
    }

    fn event(&mut self, event: Value) {
        self.s.acp_step(serde_json::from_value::<Event>(event).expect("an event"));
    }

    fn cards(&self) -> BTreeSet<String> {
        let acp = &self.s.session.chat.acp;
        acp.pending_comu_consents.keys().chain(acp.pending_browser_consents.keys()).chain(acp.pending_permissions.keys()).cloned().collect()
    }

    /// The host stops waiting for `id`, and tells this client unless that is lost.
    fn close(&mut self, id: &str, told: bool) {
        let entry = self.asked.get_mut(id).expect("a request");
        if !std::mem::replace(&mut entry.2, false) || !told {
            return;
        }
        let name = if entry.0 == Kind::Approval { "_onPermissionResolved" } else { "_onBrowserTicketClosed" };
        self.event(json!({ name: { "requestId": id, "agentId": "agent-1", "sessionId": CHATS[self.asked[id].1] } }));
        self.told_closed.insert(id.to_owned());
    }

    fn answer(&mut self, refuse: bool) {
        let Some((call, id)) = self.wire.pop_front() else { return };
        let (kind, _, open) = self.asked[&id];
        let code = match (open, refuse) {
            (false, _) if kind == Kind::Approval => Some("already_resolved"),
            (false, _) => Some("TICKET_NOT_FOUND"),
            (true, true) => Some("rate_limited"),
            (true, false) => None,
        };
        if code.is_none() {
            self.close(&id, true);
        }
        let result = code.map_or(Ok(None), |code| Err(WsError { code: code.into(), message: String::new(), details: None }));
        self.s.apply(Output::Reply { call, result });
    }

    fn subscribe(&mut self, chat: usize) {
        let mut open = Vec::new();
        for (id, (kind, of, waits)) in &self.asked {
            if *of != chat || *kind != Kind::Approval {
                continue;
            }
            if *waits {
                open.push(request(id, *kind, chat));
            } else {
                self.told_closed.insert(id.clone());
            }
        }
        self.s.apply(Output::Subscribed(SessionSubscribeReply {
            session_id: CHATS[chat].into(),
            replayed: 0,
            log_epoch: "e".into(),
            head_seq: 0,
            pending_permissions: Some(open),
            pending_questions: None,
            pending_elicitations: None,
            pending_mcp_installs: None,
            comu_state: None,
        }));
    }

    fn step(&mut self, step: &Step) -> Result<(), TestCaseError> {
        match step {
            Step::Ask { kind, chat, told } => {
                let id = format!("{}{}", if *kind == Kind::Approval { "request-" } else { "host:" }, self.asked.len());
                self.asked.insert(id.clone(), (*kind, *chat, true));
                if *told {
                    self.event(json!({ "_onPermissionRequest": [request(&id, *kind, *chat), null] }));
                } else if *kind != Kind::Approval {
                    self.missed.insert(id);
                }
            }
            Step::Press(which) => {
                let cards: Vec<String> = self.cards().into_iter().collect();
                if !cards.is_empty() {
                    let id = which.get(&cards).clone();
                    match self.asked[&id].0 {
                        Kind::ComputerUse => self.s.respond_comu_consent(id, "deny".into()),
                        Kind::Browser => self.s.respond_browser_consent(id, "deny".into()),
                        Kind::Approval => self.s.acp_step(Event::RespondPermission(id, Some("deny".into()))),
                    }
                }
            }
            Step::Answer { refuse } => self.answer(*refuse),
            Step::Close { which, told } => {
                let open: Vec<String> = self.asked.iter().filter(|(_, asked)| asked.2).map(|(id, _)| id.clone()).collect();
                if !open.is_empty() {
                    let id = which.get(&open).clone();
                    self.close(&id, *told);
                }
            }
            Step::Subscribe(chat) => self.subscribe(*chat),
            Step::ReplaceLink { taken } => {
                for (_, id) in std::mem::take(&mut self.wire).into_iter().take(*taken) {
                    self.asked.get_mut(&id).expect("a request").2 = false;
                }
                self.s.connect(Host::quiet());
            }
        }
        self.collect()
    }

    fn collect(&mut self) -> Result<(), TestCaseError> {
        for command in &self.s.session.sync.sent[self.seen..] {
            if let Command::Call { call, kind: WsRequestType::RespondPermission, payload, .. } = command {
                let id = payload["requestId"].as_str().expect("a request").to_owned();
                prop_assert_eq!(&payload["optionId"], "deny", "exactly what the user pressed");
                self.wire.push_back((*call, id));
            }
        }
        self.seen = self.s.session.sync.sent.len();
        let cards = self.cards();
        for (_, id) in &self.wire {
            prop_assert!(!cards.contains(id), "{id} shows while its answer is on the wire");
        }
        for id in &cards {
            prop_assert!(!self.told_closed.contains(id), "{id} shows after the host closed it");
        }
        Ok(())
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, ..ProptestConfig::default() })]

    /// Whatever is refused, lost or answered elsewhere: no card shows for a request this client
    /// knows is closed or has answered, and in the end each request the host waits for has one,
    /// unless the client never heard of it.
    #[test]
    fn a_card_shows_while_the_host_waits_for_its_answer(steps in prop::collection::vec(step(), 1..40)) {
        let mut world = World::new();
        for step in &steps {
            world.step(step)?;
        }
        while !world.wire.is_empty() {
            world.step(&Step::Answer { refuse: true })?;
        }
        for chat in 0..CHATS.len() {
            world.step(&Step::Subscribe(chat))?;
        }
        let cards = world.cards();
        for (id, (kind, _, waits)) in &world.asked {
            // A browser or Computer Use card stays when the client missed that it closed.
            if *waits || *kind == Kind::Approval {
                prop_assert_eq!(cards.contains(id), *waits && !world.missed.contains(id), "{}", id);
            }
        }
    }
}
