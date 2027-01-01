//! A talk of many topics: each chat goes on from the one before it. It opens with its own log and
//! the one before, and the reader gets to all the others.

use serde_json::{Value, json};

use crate::Ids;
use crate::acp::splice::{Band, splice_switch_transcript};
use crate::acp::types::SessionStatus;
use crate::acp::{Effect, Env, Event, OpenHistoryOptions, OpenHistoryRequest, State, step};

struct Counter(u64);

impl Ids for Counter {
    fn next_id(&mut self) -> String {
        self.0 += 1;
        format!("id-{}", self.0)
    }
}

/// The log of topic `n`: a question, a tool call and an answer, then the line to the next topic.
fn log(n: usize) -> Value {
    let row = |id: &str, role: &str, seq: usize| {
        json!({
            "id": format!("{id}{n}"), "role": role, "streaming": false, "timestamp": n * 10 + seq, "seq": seq,
            "blocks": [{ "type": "text", "text": format!("{id} of topic {n}") }],
        })
    };
    let mut log = json!({
        "metadata": { "id": format!("t{n}"), "agentId": "mia", "cwd": "/w", "createdAt": n * 10, "lastSeq": 4 },
        "messages": [row("ask", "user", 1), row("answer", "agent", 3)],
        "toolCalls": [{ "toolCallId": format!("call{n}"), "kind": "read", "status": "completed", "title": "Read", "seq": 2 }],
        "switches": [{
            "id": "switch:seq-4", "seq": 4, "newSessionId": format!("t{}", n + 1), "timestamp": n * 10 + 9,
            "fromConfigId": "claude", "toConfigId": "claude",
        }],
    });
    if n > 1 {
        log["metadata"]["continuedFrom"] = json!(format!("t{}", n - 1));
    }
    if n == LAST {
        log["switches"] = json!([]);
    }
    log
}

const LAST: usize = 10;

fn number(session: &str) -> usize {
    session.trim_start_matches('t').parse().expect("a topic")
}

/// Runs `event` and answers every read from the logs. Gives the chats that were read, in order.
fn run(state: &mut State, event: Event, lose: Option<&str>) -> Vec<String> {
    let mut ids = Counter(0);
    let mut env = Env { now: 1_000.0, ids: &mut ids, server_history: false };
    let mut waiting = step(state, event, &mut env);
    let mut read = Vec::new();
    while let Some(at) = waiting.iter().position(|e| matches!(e, Effect::ReadSessionPayload { .. } | Effect::ReloadSessionPayload { .. })) {
        let effect = waiting.remove(at);
        let (Effect::ReadSessionPayload { session_id, .. } | Effect::ReloadSessionPayload { session_id, .. }) = &effect else {
            unreachable!()
        };
        let session = session_id.clone();
        if read.last() != Some(&session) {
            read.push(session.clone());
        }
        let payload = (lose != Some(session.as_str())).then(|| log(number(&session)));
        waiting.extend(step(state, Event::SessionPayloadRead(effect, Ok(payload)), &mut env));
    }
    read
}

fn open(one_earlier: bool) -> (State, Vec<String>) {
    let mut state = State::default();
    let options = OpenHistoryOptions { attach_only: true, one_earlier, ..Default::default() };
    let read = run(&mut state, Event::OpenHistorySession(OpenHistoryRequest("t10".into(), Some(options), 1)), None);
    (state, read)
}

fn scroll_up(state: &mut State, chat: &str) -> Vec<String> {
    run(state, Event::LoadOlderMessages(chat.into(), 50), None)
}

/// The last part of every id: what the row was called in its own log.
fn own_ids<'a>(ids: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
    ids.map(|id| id.rsplit(':').next().unwrap_or(id)).collect()
}

fn shown<'a>(state: &'a State, chat: &str) -> Vec<&'a str> {
    own_ids(state.messages[chat].iter().map(|m| m.id.as_str()))
}

fn calls<'a>(state: &'a State, chat: &str) -> Vec<&'a str> {
    own_ids(state.tool_calls[chat].iter().filter_map(|c| c.get("toolCallId").and_then(Value::as_str)))
}

/// What each line leads to.
fn lines<'a>(state: &'a State, chat: &str) -> Vec<&'a str> {
    state.agent_switches[chat].iter().filter_map(|sw| sw.get("newSessionId").and_then(Value::as_str)).collect()
}

fn topics(from: usize) -> Vec<String> {
    (from..=LAST).flat_map(|n| [format!("ask{n}"), format!("answer{n}")]).collect()
}

/// Every row of the window in the order of its seqs: messages, calls and lines.
fn in_order(state: &State, chat: &str) -> Vec<String> {
    let mut rows: Vec<(f64, String)> = Vec::new();
    rows.extend(state.messages[chat].iter().map(|m| (m.seq.expect("a seq"), m.id.clone())));
    let seq = |v: Option<&Value>| v.and_then(Value::as_f64).expect("a seq");
    rows.extend(state.tool_calls[chat].iter().map(|c| (seq(c.get("seq")), c["toolCallId"].as_str().expect("an id").to_owned())));
    rows.extend(state.agent_switches[chat].iter().map(|sw| (seq(sw.get("seq")), format!("to-{}", sw["newSessionId"].as_str().expect("a chat")))));
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    rows.into_iter().map(|(_, id)| id.rsplit(':').next().unwrap_or(&id).to_owned()).collect()
}

fn all_in_order(from: usize) -> Vec<String> {
    let topic = |n: usize| {
        let line = (n > 1).then(|| format!("to-t{n}"));
        line.into_iter().chain([format!("ask{n}"), format!("call{n}"), format!("answer{n}")])
    };
    (from..=LAST).flat_map(topic).collect()
}

#[test]
fn a_talk_with_ten_topics_opens_with_two_reads() {
    let (state, read) = open(true);
    assert_eq!(read, ["t10", "t9"]);
    assert_eq!(shown(&state, "t10"), topics(9));
    assert!(state.history_cut("t10"), "there is more to read");
    let (whole, read) = open(false);
    assert_eq!(read.len(), LAST, "any other chat reads all of them, as before");
    assert_eq!(shown(&whole, "t10"), topics(1));
}

#[test]
fn scrolling_up_gets_to_every_topic_with_its_line_and_its_tool_calls() {
    let (mut state, _) = open(true);
    for n in (1..=8).rev() {
        let read = scroll_up(&mut state, "t10");
        assert_eq!(read.last().map(String::as_str), Some(format!("t{n}").as_str()));
        assert_eq!(shown(&state, "t10"), topics(n));
        assert_eq!(in_order(&state, "t10"), all_in_order(n));
    }
    scroll_up(&mut state, "t10");
    assert!(state.history_complete("t10"), "that was the first topic");
    assert_eq!(calls(&state, "t10").len(), LAST);
    assert_eq!(lines(&state, "t10"), ["t2", "t3", "t4", "t5", "t6", "t7", "t8", "t9", "t10"]);
    assert_eq!(state.agent_switches["t10"][0]["timestamp"], json!(19), "the line says what its own log says");
}

#[test]
fn a_topic_that_began_while_the_talk_was_open_still_leads_to_all_the_others() {
    let (mut state, _) = open(true);
    let before = Band {
        messages: state.messages["t10"].clone(),
        tool_calls: state.tool_calls["t10"].clone(),
        switches: state.agent_switches["t10"].clone(),
    };
    let next = splice_switch_transcript("t10", &before, Band::default());
    state.messages.insert("t11".into(), next.messages);
    state.tool_calls.insert("t11".into(), next.tool_calls);
    state.agent_switches.insert("t11".into(), next.switches);
    for _ in 1..=8 {
        scroll_up(&mut state, "t11");
    }
    assert_eq!(shown(&state, "t11"), topics(1));
    assert_eq!(in_order(&state, "t11"), all_in_order(1));
}

#[test]
fn a_topic_that_cannot_be_read_is_asked_for_again() {
    let (mut state, _) = open(true);
    run(&mut state, Event::LoadOlderMessages("t10".into(), 50), Some("t8"));
    assert!(state.older_failed("t10"), "the reader gets Try again");
    assert_eq!(shown(&state, "t10"), topics(9), "and keeps what is here");
    scroll_up(&mut state, "t10");
    assert_eq!(shown(&state, "t10"), topics(8));
}

#[test]
fn a_topic_longer_than_a_page_brings_its_tool_calls_page_by_page() {
    let (mut state, _) = open(true);
    run(&mut state, Event::LoadOlderMessages("t10".into(), 1), None);
    assert_eq!(shown(&state, "t10")[0], "answer8");
    assert_eq!(calls(&state, "t10"), ["call9", "call10"], "the call stands above the answer");
    run(&mut state, Event::LoadOlderMessages("t10".into(), 1), None);
    assert_eq!(in_order(&state, "t10"), all_in_order(8));
}

#[test]
fn the_topics_that_were_read_stay_while_the_chat_goes_on_with_its_agent() {
    let (mut state, _) = open(true);
    scroll_up(&mut state, "t10");
    let mut ids = Counter(0);
    let mut env = Env { now: 1_000.0, ids: &mut ids, server_history: false };
    let agents = json!([{ "id": "mia", "ownsSession": ["t10"], "capabilities": { "sessionCapabilities": { "resume": {} } } }]);
    let fx = step(&mut state, Event::AgentCommandDone(Effect::ListHostAgents { open: 1 }, agents), &mut env);
    let resume = fx.into_iter().find(|e| matches!(e, Effect::ResumeSession { .. })).expect("an idle chat is resumed");
    scroll_up(&mut state, "t10");
    step(&mut state, Event::AgentCommandDone(resume, json!({})), &mut env);
    assert_eq!(state.sessions["t10"].status, SessionStatus::Active);
    assert_eq!(shown(&state, "t10"), topics(7));

    // Its agent goes, as for a Retry, and the chat is opened on a new one.
    state.sessions.get_mut("t10").expect("the chat").status = SessionStatus::Closed;
    let new_agent = OpenHistoryOptions { force_new_agent: true, ..Default::default() };
    let read = run(&mut state, Event::OpenHistorySession(OpenHistoryRequest("t10".into(), Some(new_agent), 2)), None);
    assert_eq!(read, ["t10", "t9"], "a new agent for the chat is no reason to read every topic");
    scroll_up(&mut state, "t10");
    assert_eq!(shown(&state, "t10"), topics(8));
}
