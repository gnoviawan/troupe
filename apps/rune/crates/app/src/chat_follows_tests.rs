//! Chats already open keep their live events when the app replaces the link. The new client knows
//! no chat and drops what it does not know, so each one has to be subscribed again.

use client::machine::{Effect, Event, Machine, SocketEvent};
use client::ws::{AuthenticatedReply, Command, Output, WsClient};
use model::acp::types::SessionStatus;
use serde_json::{Value, json};
use troupe_protocol::ws::{
    AuthHost, SessionSubscribeReply, WsError, WsEvent, WsEventType, WsRequestType,
};

use crate::State;
use crate::host::Host;

pub(crate) const CHAT: &str = "chat-1";
/// A chat's cursor as a subscribe carries it.
type Start = (Option<String>, u64);

/// One poll with one output, turn ends included.
pub(crate) fn hear(s: &mut State, output: Output) {
    s.apply(output);
    s.flush_chat();
}

/// A chat that finished one turn at seq 3 of log `e1`.
pub(crate) fn idle_chat() -> State {
    let mut s = crate::tests::loaded();
    s.session.host = Some(Host::quiet());
    s.install_new_chat(CHAT, "agent-1");
    hear(&mut s, subscribed(None));
    hear(&mut s, prompt(1, "t-1", "first ask"));
    hear(&mut s, words(2, "first answer"));
    hear(&mut s, done(3, "t-1"));
    s
}

fn event(seq: u64, kind: WsEventType, mut payload: Value) -> Output {
    payload["agentId"] = json!("agent-1");
    payload["sessionId"] = json!(CHAT);
    Output::Event(WsEvent { sid: Some(CHAT.into()), seq, kind, payload })
}

pub(crate) fn prompt(seq: u64, turn: &str, text: &str) -> Output {
    event(seq, WsEventType::UserPrompt, json!({ "turnId": turn, "content": [{ "type": "text", "text": text }] }))
}

pub(crate) fn words(seq: u64, text: &str) -> Output {
    event(seq, WsEventType::MessageChunk, json!({ "role": "agent", "content": { "type": "text", "text": text } }))
}

pub(crate) fn done(seq: u64, turn: &str) -> Output {
    event(seq, WsEventType::PromptComplete, json!({ "turnId": turn, "stopReason": "end_turn" }))
}

fn subscribed(permissions: Option<Vec<Value>>) -> Output {
    Output::Subscribed(SessionSubscribeReply {
        session_id: CHAT.into(),
        replayed: 0,
        log_epoch: "e1".into(),
        head_seq: 0,
        pending_permissions: permissions,
        pending_questions: None,
        pending_elicitations: None,
        pending_mcp_installs: None,
        pending_consents: None,
        comu_state: None,
    })
}

fn signed_in(host_id: &str) -> Output {
    Output::Authenticated(AuthenticatedReply {
        host: Some(AuthHost {
            id: host_id.into(),
            display_name: host_id.into(),
            public_spki: format!("spki-{host_id}"),
            generation: 1,
        }),
        ..Default::default()
    })
}

/// Where each subscribe of the chat sent after `at` starts.
pub(crate) fn follows_since(s: &State, at: usize) -> Vec<Start> {
    s.session.sync.sent[at..]
        .iter()
        .filter_map(|command| match command {
            Command::Subscribe { session_id, cursor } if session_id == CHAT => {
                Some((cursor.log_epoch.clone(), cursor.last_seq))
            }
            _ => None,
        })
        .collect()
}

/// Replaces the link and returns where the chat is followed from on the new one.
fn relink(s: &mut State, host: Host) -> Vec<Start> {
    let at = s.session.sync.sent.len();
    s.connect(host);
    follows_since(s, at)
}

pub(crate) fn at(seq: u64) -> Vec<Start> {
    vec![(Some("e1".to_owned()), seq)]
}

pub(crate) fn text_of(s: &State) -> String {
    let messages = s.session.chat.acp.messages.get(CHAT).into_iter().flatten();
    messages
        .flat_map(|message| message.blocks.iter())
        .filter_map(|block| block.get("text").and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join("\n")
}

pub(crate) fn tail_reads(s: &State) -> Vec<u64> {
    s.session
        .sync
        .sent
        .iter()
        .filter_map(|command| match command {
            Command::Call { call, kind: WsRequestType::GetSessionPayloadTail, .. } => Some(*call),
            _ => None,
        })
        .collect()
}

#[test]
fn an_idle_open_chat_is_followed_from_where_it_stood() {
    let mut s = idle_chat();
    assert_eq!(relink(&mut s, Host::quiet()), at(3), "after the last event shown, so nothing is replayed over it");

    hear(&mut s, subscribed(None));
    hear(&mut s, prompt(4, "t-2", "second ask"));
    hear(&mut s, words(5, "second answer"));
    hear(&mut s, done(6, "t-2"));
    let text = text_of(&s);
    for words in ["first ask", "first answer", "second ask", "second answer"] {
        assert_eq!(text.matches(words).count(), 1, "{words} shows once: {text}");
    }
    assert_eq!(relink(&mut s, Host::quiet()), at(6), "the next replaced link starts later");
}

#[test]
fn a_running_turn_and_its_approval_go_on_after_the_link_is_replaced() {
    let mut s = idle_chat();
    hear(&mut s, prompt(4, "t-2", "second ask"));
    hear(&mut s, words(5, "half one"));
    assert!(s.session.chat.acp.sessions[CHAT].active_turn);

    assert_eq!(relink(&mut s, Host::quiet()), at(5));
    assert!(s.session.chat.acp.sessions[CHAT].active_turn, "the turn runs on");

    let approval = json!({
        "agentId": "agent-1", "sessionId": CHAT, "requestId": "perm-1",
        "toolCall": { "toolCallId": "tc-1", "title": "Run tests" },
        "options": [{ "optionId": "allow", "name": "Allow", "kind": "allow_once" }],
    });
    hear(&mut s, subscribed(Some(vec![approval])));
    assert!(s.session.chat.acp.pending_permissions.contains_key("perm-1"), "the approval asked meanwhile shows");
    hear(&mut s, words(6, "half two"));
    hear(&mut s, done(7, "t-2"));
    let text = text_of(&s);
    for words in ["second ask", "half one", "half two"] {
        assert_eq!(text.matches(words).count(), 1, "{words} shows once: {text}");
    }
    assert!(!s.session.chat.acp.sessions[CHAT].active_turn, "the end of the turn arrives");
}

#[test]
fn a_stopped_chat_reopened_while_the_link_is_replaced_is_followed_once() {
    let mut s = idle_chat();
    s.session.chat.acp.sessions.get_mut(CHAT).expect("the chat").status = SessionStatus::Closed;
    s.open_stopped_chat(CHAT);
    s.flush_chat();
    let old = *tail_reads(&s).last().expect("the reopen reads the tail");

    assert_eq!(relink(&mut s, Host::quiet()), at(3), "the chat was shown before, so it is followed at once");

    let call = *tail_reads(&s).last().expect("a tail read");
    assert_ne!(call, old, "the new link is asked for the tail");
    let since = s.session.sync.sent.len();
    let row = |id: &str, role: &str, text: &str, seq: u64| {
        json!({ "id": id, "role": role, "blocks": [{ "type": "text", "text": text }], "streaming": false, "timestamp": 1, "seq": seq })
    };
    let tail = json!({
        "metadata": { "id": CHAT, "agentId": "agent-1", "lastSeq": 3, "logEpoch": "e1", "turnActive": false },
        "messages": [row("m1", "user", "first ask", 1), row("m2", "agent", "first answer", 2)],
    });
    hear(&mut s, Output::Reply { call, result: Ok(Some(tail)) });
    assert!(follows_since(&s, since).is_empty(), "the read finds the chat followed");
}

#[test]
fn another_computer_is_not_asked_for_the_chats_of_the_one_left() {
    let mut s = idle_chat();
    // A page's own server says who it is only once the link is signed in.
    hear(&mut s, signed_in("host-a"));
    assert!(relink(&mut s, Host::quiet_for("host-b", "https://b.example")).is_empty(), "host-b has no such chat");
    assert!(relink(&mut s, Host::quiet_for("host-b", "https://relay.example/b")).is_empty(), "nor on its other route");
    assert_eq!(relink(&mut s, Host::quiet_for("host-a", "https://relay.example/a")), at(3), "back on host-a it goes on");
}

#[test]
fn a_computer_whose_link_moved_to_another_route_is_the_same_one_after_a_reconnect() {
    let mut s = idle_chat();
    hear(&mut s, signed_in("host-a"));
    s.session.host.as_mut().expect("host").move_to("host-a", "https://a.example");
    assert_eq!(relink(&mut s, Host::quiet()), at(3), "a page dials its launch address again, with no id");
}

#[test]
fn a_chat_the_host_refused_is_not_asked_for_again() {
    let mut s = idle_chat();
    let error = WsError { code: "not_found".into(), message: "session not found".into(), details: None };
    hear(&mut s, Output::SessionLost { session_id: CHAT.into(), error });
    assert!(relink(&mut s, Host::quiet()).is_empty());
}

/// The real `/ws` client on a socket the test answers for.
struct Wire {
    client: WsClient,
    socket: Option<client::Attempt>,
    sent: Vec<Value>,
}

impl Wire {
    /// Signed in, and asked for what the app sent last: to follow the chat.
    fn following(s: &State) -> Wire {
        let subscribe = s.session.sync.sent.iter().rfind(|command| matches!(command, Command::Subscribe { .. }));
        let mut wire = Wire { client: WsClient::new(Host::quiet().config().clone()), socket: None, sent: Vec::new() };
        wire.step(Event::Start);
        wire.step(Event::Socket(SocketEvent::Opened(wire.socket.expect("a socket"))));
        wire.answer("authenticate", json!({ "historyMode": "server", "protocolVersion": 7 }));
        wire.step(Event::Command(subscribe.expect("the chat is followed").clone()));
        wire
    }

    fn step(&mut self, event: Event<Command>) -> Vec<Output> {
        let mut out = Vec::new();
        for effect in self.client.step(event, 0.0) {
            match effect {
                Effect::Open { socket, .. } => self.socket = Some(socket),
                Effect::Send { text, .. } => self.sent.push(serde_json::from_str(&text).expect("a frame")),
                Effect::Output(output) => out.push(output),
                _ => {}
            }
        }
        out
    }

    fn frame(&mut self, frame: Value) -> Vec<Output> {
        self.step(Event::Socket(SocketEvent::Text(self.socket.expect("a socket"), frame.to_string())))
    }

    fn answer(&mut self, kind: &str, payload: Value) -> Vec<Output> {
        let asked = self.sent.iter().rfind(|frame| frame["type"] == kind).expect("the request");
        let id = asked["id"].clone();
        self.frame(json!({ "id": id, "ok": true, "payload": payload }))
    }
}

#[test]
fn a_link_replaced_during_a_subscribe_misses_nothing_the_client_still_held() {
    let mut s = idle_chat();
    assert_eq!(relink(&mut s, Host::quiet()), at(3));
    let mut wire = Wire::following(&s);
    // The replay overtakes the reply. The client does not know the type of the event at 5.
    let replay = json!({ "type": "events", "events": [
        { "sid": CHAT, "seq": 4, "type": "message_chunk", "payload": {
            "agentId": "agent-1", "sessionId": CHAT, "role": "agent", "content": { "type": "text", "text": "missed" } } },
        { "sid": CHAT, "seq": 5, "type": "browser_agent_tab", "payload": {
            "action": "open", "tabId": "t1", "sessionId": CHAT } },
    ] });
    for output in wire.frame(replay.clone()) {
        hear(&mut s, output);
    }
    assert_eq!(relink(&mut s, Host::quiet()), at(3), "the words at 4 were not shown yet");

    let mut wire = Wire::following(&s);
    let mut heard = wire.frame(replay);
    heard.extend(wire.answer("subscribe", json!({ "sessionId": CHAT, "replayed": 2, "logEpoch": "e1", "headSeq": 5 })));
    for output in heard {
        hear(&mut s, output);
    }
    assert_eq!(text_of(&s).matches("missed").count(), 1);
    assert_eq!(relink(&mut s, Host::quiet()), at(5), "both count once they are shown");
}

#[test]
fn an_agent_tab_that_opened_in_a_gap_is_known_and_the_chat_goes_on() {
    let mut s = idle_chat();
    assert_eq!(relink(&mut s, Host::quiet()), at(3));
    let mut wire = Wire::following(&s);
    let log = |seq: u64, kind: &str, payload: Value| json!({ "sid": CHAT, "seq": seq, "type": kind, "payload": payload });
    let words = |seq: u64, text: &str| {
        let content = json!({ "type": "text", "text": text });
        log(seq, "message_chunk", json!({ "agentId": "agent-1", "sessionId": CHAT, "role": "agent", "content": content }))
    };
    let tab = |seq: u64, id: &str| log(seq, "browser_agent_tab", json!({ "action": "open", "tabId": id, "sessionId": CHAT }));
    let mut heard = wire.answer("subscribe", json!({ "sessionId": CHAT, "replayed": 0, "logEpoch": "e1", "headSeq": 3 }));
    // The tab at 4 is lost on the way, so the words at 5 show a hole.
    heard.extend(wire.frame(words(5, "after the tab")));
    let events = json!([
        log(1, "user_prompt", json!({ "agentId": "agent-1", "sessionId": CHAT, "turnId": "t-1",
            "content": [{ "type": "text", "text": "first ask" }] })),
        tab(2, "old"),
        log(3, "prompt_complete", json!({ "agentId": "agent-1", "sessionId": CHAT, "turnId": "t-1", "stopReason": "end_turn" })),
        tab(4, "new"),
        words(5, "after the tab"),
    ]);
    heard.extend(wire.answer("recover_session_snapshot", json!({
        "sessionId": CHAT, "watermark": 5, "headSeq": 5, "logEpoch": "e1", "events": events })));
    for output in heard {
        hear(&mut s, output);
    }
    assert_eq!(s.browser.control.agent_tab_session("new"), Some(CHAT), "Stop can reach the tab");
    assert_eq!(s.browser.control.agent_tab_session("old"), None, "a tab from before the hole is not opened again");
    assert_eq!(text_of(&s).matches("after the tab").count(), 1);
    assert_eq!(relink(&mut s, Host::quiet()), at(5), "the chat is still followed");
}
