//! Permission and consent cards against a host that closes, refuses and loses answers
//! (gh-2607): a card shows while the host waits for an answer, and only then.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use client::ws::{Command, Output};
use model::acp::Event;
use proptest::prelude::*;
use proptest::sample::Index;
use proptest::test_runner::TestCaseError;
use serde_json::{Value, json};
use troupe_protocol::ws::{SessionSnapshotEvent, SessionSubscribeReply, WsError, WsRequestType};

use crate::State;
use crate::host::Host;

const CHATS: [&str; 2] = ["chat-1", "chat-2"];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    ComputerUse,
    Browser,
    Approval,
    /// `ask_user`: withdrawn with an event.
    Question,
    /// An elicitation: no event says that it closed, only the next list.
    Form,
}

impl Kind {
    /// Every host's subscribe reply lists these; an older one leaves the rest out.
    fn listed(self) -> bool {
        matches!(self, Kind::Approval | Kind::Question | Kind::Form)
    }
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
    /// The host says what a chat waits for, in a subscribe reply or a snapshot. The
    /// requests may close after it read them and before the reply is out.
    Subscribe { chat: usize, snapshot: bool, overtaken: bool },
    /// Reconnect: the answers on the wire are lost, after the host took this many.
    ReplaceLink { taken: usize },
}

fn step() -> impl Strategy<Value = Step> {
    let told = || prop::bool::weighted(0.8);
    let kind = prop_oneof![Just(Kind::ComputerUse), Just(Kind::Browser), Just(Kind::Approval), Just(Kind::Question), Just(Kind::Form)];
    prop_oneof![
        4 => (kind, 0..2usize, told()).prop_map(|(kind, chat, told)| Step::Ask { kind, chat, told }),
        4 => any::<Index>().prop_map(Step::Press),
        3 => prop::bool::weighted(0.25).prop_map(|refuse| Step::Answer { refuse }),
        2 => (any::<Index>(), told()).prop_map(|(which, told)| Step::Close { which, told }),
        2 => (0..2usize, any::<bool>(), prop::bool::weighted(0.2)).prop_map(|(chat, snapshot, overtaken)| Step::Subscribe { chat, snapshot, overtaken }),
        1 => (0..3usize).prop_map(|taken| Step::ReplaceLink { taken }),
    ]
}

struct World {
    s: State,
    /// Whether the host lists its browser and Computer Use requests; an older one doesn't.
    lists_consents: bool,
    /// Such requests of an older host that this client missed: nothing brings them back.
    missed: BTreeSet<String>,
    /// Every request so far: its kind, its chat and whether the host still waits.
    asked: BTreeMap<String, (Kind, usize, bool)>,
    /// Requests this client was told are closed, or that are gone from a chat's lists.
    told_closed: BTreeSet<String>,
    /// Answers on the wire: call and request.
    wire: VecDeque<(u64, String)>,
    seen: usize,
}

fn request(id: &str, kind: Kind, chat: usize) -> Value {
    match kind {
        Kind::Question => {
            return json!({ "agentId": "agent-1", "sessionId": CHATS[chat], "questionId": id, "question": "Which?", "options": [{ "value": "a", "label": "A" }] });
        }
        Kind::Form => {
            return json!({ "agentId": "agent-1", "sessionId": CHATS[chat], "requestId": id, "mode": "form", "message": "Pick", "fields": [] });
        }
        _ => {}
    }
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
        _ => out["toolCall"] = json!({ "toolCallId": "tc-1", "title": "Run tests" }),
    }
    out
}

impl World {
    fn new(lists_consents: bool) -> World {
        let mut s = crate::tests::loaded();
        s.session.host = Some(Host::quiet());
        for chat in CHATS {
            s.install_chat(chat, json!({ "agentId": "agent-1", "turnActive": true, "projectId": "p-a", "cwd": "/w/alpha" }));
        }
        World { seen: s.session.sync.sent.len(), s, lists_consents, missed: BTreeSet::new(), asked: BTreeMap::new(), told_closed: BTreeSet::new(), wire: VecDeque::new() }
    }

    fn event(&mut self, event: Value) {
        self.s.acp_step(serde_json::from_value::<Event>(event).expect("an event"));
    }

    fn cards(&self) -> BTreeSet<String> {
        let acp = &self.s.session.chat.acp;
        acp.pending_comu_consents.keys().chain(acp.pending_browser_consents.keys()).chain(acp.pending_permissions.keys()).chain(acp.pending_questions.keys()).chain(acp.pending_elicitations.keys()).cloned().collect()
    }

    /// The host stops waiting for `id`, and tells this client unless that is lost.
    fn close(&mut self, id: &str, told: bool) {
        let entry = self.asked.get_mut(id).expect("a request");
        if !std::mem::replace(&mut entry.2, false) || !told {
            return;
        }
        let name = match entry.0 {
            Kind::Approval => "_onPermissionResolved",
            Kind::Question => "_onQuestionCancelled",
            Kind::Form => return,
            Kind::Browser | Kind::ComputerUse => "_onBrowserTicketClosed",
        };
        self.event(json!({ name: { "requestId": id, "questionId": id, "agentId": "agent-1", "sessionId": CHATS[self.asked[id].1] } }));
        self.told_closed.insert(id.to_owned());
    }

    fn answer(&mut self, refuse: bool) -> Result<(), TestCaseError> {
        let Some((call, id)) = self.wire.pop_front() else { return Ok(()) };
        let (kind, _, open) = self.asked[&id];
        let code = match (open, refuse) {
            (false, _) if kind == Kind::Form => None,
            (false, _) if kind.listed() => Some("already_resolved"),
            (false, _) => Some("TICKET_NOT_FOUND"),
            (true, true) => Some("rate_limited"),
            (true, false) => None,
        };
        if code.is_none() {
            self.close(&id, true);
        }
        let result = code.map_or(Ok(None), |code| Err(WsError { code: code.into(), message: String::new(), details: None }));
        self.s.apply(Output::Reply { call, result });
        if code == Some("rate_limited") {
            prop_assert!(self.cards().contains(&id), "{id} is back to answer again");
        }
        Ok(())
    }

    /// The host reads its lists and replies; `overtaken` requests close in between.
    fn subscribe(&mut self, chat: usize, snapshot: bool, overtaken: bool) {
        let mut open: BTreeMap<&str, Vec<Value>> = ["permissions", "consents", "questions", "forms"].map(|list| (list, Vec::new())).into();
        for (id, (kind, of, waits)) in &self.asked {
            if *of != chat || !(kind.listed() || self.lists_consents) {
                continue;
            }
            if *waits {
                let list = match kind {
                    Kind::Question => "questions",
                    Kind::Form => "forms",
                    Kind::Browser | Kind::ComputerUse => "consents",
                    _ => "permissions",
                };
                open.get_mut(list).expect("a list").push(request(id, *kind, chat));
            } else {
                self.told_closed.insert(id.clone());
            }
        }
        let (permissions, questions, forms) = (open.remove("permissions"), open.remove("questions"), open.remove("forms"));
        let consents = open.remove("consents").filter(|_| self.lists_consents);
        if overtaken {
            let waiting: Vec<String> = self.asked.iter().filter(|(_, (kind, of, waits))| *of == chat && *waits && *kind != Kind::Form).map(|(id, _)| id.clone()).collect();
            for id in waiting {
                self.close(&id, true);
            }
        }
        self.s.apply(if snapshot {
            Output::Snapshot(SessionSnapshotEvent {
                session_id: CHATS[chat].into(),
                watermark: 0,
                head_seq: 0,
                log_epoch: "e".into(),
                events: Vec::new(),
                pending_permissions: permissions,
                pending_questions: questions,
                pending_elicitations: forms,
                pending_mcp_installs: None,
                pending_consents: consents,
                comu_state: None,
            })
        } else {
            Output::Subscribed(SessionSubscribeReply {
                session_id: CHATS[chat].into(),
                replayed: 0,
                log_epoch: "e".into(),
                head_seq: 0,
                pending_permissions: permissions,
                pending_questions: questions,
                pending_elicitations: forms,
                pending_mcp_installs: None,
                pending_consents: consents,
                comu_state: None,
            })
        });
    }

    fn step(&mut self, step: &Step) -> Result<(), TestCaseError> {
        match step {
            Step::Ask { kind, chat, told } => {
                let id = format!("{}{}", if kind.listed() { "request-" } else { "host:" }, self.asked.len());
                self.asked.insert(id.clone(), (*kind, *chat, true));
                if *told {
                    let name = match kind {
                        Kind::Question => "_onQuestionRequest",
                        Kind::Form => "_onElicitationRequest",
                        _ => "_onPermissionRequest",
                    };
                    self.event(json!({ name: [request(&id, *kind, *chat), null] }));
                } else if !kind.listed() && !self.lists_consents {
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
                        Kind::Question => self.s.acp_step(Event::AnswerQuestion(id, vec!["a".into()])),
                        Kind::Form => self.s.acp_step(Event::RespondElicitation(id, "decline".into(), None)),
                    }
                }
            }
            Step::Answer { refuse } => self.answer(*refuse)?,
            Step::Close { which, told } => {
                let open: Vec<String> = self.asked.iter().filter(|(_, asked)| asked.2).map(|(id, _)| id.clone()).collect();
                if !open.is_empty() {
                    let id = which.get(&open).clone();
                    self.close(&id, *told);
                }
            }
            Step::Subscribe { chat, snapshot, overtaken } => self.subscribe(*chat, *snapshot, *overtaken),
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
            let Command::Call { call, kind, payload, .. } = command else { continue };
            let (id, pressed) = match kind {
                WsRequestType::RespondPermission => ("requestId", payload["optionId"] == "deny"),
                WsRequestType::AnswerQuestion => ("questionId", payload["values"] == json!(["a"])),
                WsRequestType::RespondElicitation => ("requestId", payload["action"] == "decline"),
                _ => continue,
            };
            prop_assert!(pressed, "exactly what the user pressed: {payload}");
            self.wire.push_back((*call, payload[id].as_str().expect("a request").to_owned()));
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
    /// knows is closed or has answered, a refused answer brings its card back, and in the end each request the host waits for has one,
    /// unless an older host asked for a consent the client never heard of.
    #[test]
    fn a_card_shows_while_the_host_waits_for_its_answer(
        steps in prop::collection::vec(step(), 1..40),
        snapshot in any::<bool>(),
        lists_consents in prop::bool::weighted(0.8),
    ) {
        let mut world = World::new(lists_consents);
        for step in &steps {
            world.step(step)?;
        }
        while !world.wire.is_empty() {
            world.step(&Step::Answer { refuse: true })?;
        }
        for chat in 0..CHATS.len() {
            world.step(&Step::Subscribe { chat, snapshot, overtaken: false })?;
        }
        let cards = world.cards();
        for (id, (kind, _, waits)) in &world.asked {
            // With an older host, a browser or Computer Use card stays when the client missed
            // that it closed.
            if *waits || kind.listed() || lists_consents {
                prop_assert_eq!(cards.contains(id), *waits && !world.missed.contains(id), "{}", id);
            }
        }
    }
}
