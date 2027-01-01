//! A stopped chat that is shown and followed is reopened here while its turn runs on the host.
//! What the host streams before the open is through must not get lost.

use client::ws::{Command, Output};
use model::acp::Event;
use model::acp::types::SessionStatus;
use serde_json::{Value, json};
use troupe_protocol::ws::{SessionSnapshotEvent, WsError, WsEvent, WsRequestType};

use crate::State;
use crate::chat_follows_tests::{CHAT, at, done, follows_since, hear, idle_chat, prompt, tail_reads, text_of, words};
use crate::chat_reopen_events::{HELD_LIMIT, HELD_S};
use crate::history_relink_tests::owner_call;
use crate::host::Host;

/// The idle chat stopped here, its agent runs on, and the open asked for the transcript.
fn reopening() -> (State, u64) {
    reopening_from(SessionStatus::Closed)
}

fn reopening_from(status: SessionStatus) -> (State, u64) {
    let mut s = idle_chat();
    let acp = &mut s.session.chat.acp;
    acp.agent_status.insert("agent-1".into(), json!("connected"));
    acp.sessions.get_mut(CHAT).expect("the chat").status = status;
    s.open_stopped_chat(CHAT);
    s.flush_chat();
    let call = last_read(&s);
    (s, call)
}

fn last_read(s: &State) -> u64 {
    *tail_reads(s).last().expect("the open reads the tail")
}

fn waiting(s: &State) -> usize {
    s.session.chat.held_events.waiting(CHAT)
}

/// The whole log up to the words at 6.
fn snapshot() -> Output {
    let log = [prompt(1, "t-1", "first ask"), words(2, "first answer"), done(3, "t-1"), prompt(4, "t-2", "second ask"), words(5, "one "), words(6, "two")];
    let events: Vec<WsEvent> = log
        .into_iter()
        .filter_map(|output| match output {
            Output::Event(event) => Some(event),
            _ => None,
        })
        .collect();
    Output::Snapshot(SessionSnapshotEvent {
        session_id: CHAT.into(),
        watermark: 6,
        head_seq: 6,
        log_epoch: "e1".into(),
        events,
        pending_permissions: None,
        pending_questions: None,
        pending_elicitations: None,
        pending_mcp_installs: None,
        pending_consents: None,
        comu_state: None,
    })
}

/// The app followed the chat from no known log since `from`, which the client answers with a
/// snapshot (`WsClient::subscribe`).
fn log_read_again(s: &State, from: usize) -> bool {
    follows_since(s, from) == [(None, 1)]
}

fn row(id: &str, role: &str, text: &str, seq: u64) -> Value {
    json!({ "id": id, "role": role, "blocks": [{ "type": "text", "text": text }], "streaming": false, "timestamp": 1, "seq": seq })
}

/// The transcript the host read at seq 5, in the middle of the second turn.
fn mid_turn(call: u64) -> Output {
    let tail = json!({
        "metadata": { "id": CHAT, "agentId": "agent-1", "lastSeq": 5, "logEpoch": "e1", "turnActive": true },
        "messages": [
            row("m1", "user", "first ask", 1),
            row("m2", "agent", "first answer", 2),
            row("m3", "user", "second ask", 4),
            row("m4", "agent", "one ", 5),
        ],
    });
    Output::Reply { call, result: Ok(Some(tail)) }
}

fn working(s: &State) -> bool {
    s.session.chat.acp.sessions[CHAT].active_turn
}

#[test]
fn words_that_overtake_the_transcript_of_a_reopened_chat_show_once_and_in_order() {
    let (mut s, call) = reopening();
    let since = s.session.sync.sent.len();
    hear(&mut s, words(6, "two "));
    // In one poll, before the replay window of the open ends.
    s.apply(mid_turn(call));
    s.apply(words(7, "three "));
    s.flush_chat();
    assert!(working(&s), "the open attached to the running turn");
    assert!(follows_since(&s, since).is_empty(), "the chat was followed all along");
    hear(&mut s, words(8, "four"));
    assert!(text_of(&s).ends_with("second ask\none two three four"), "{}", text_of(&s));
    hear(&mut s, done(9, "t-2"));
    assert!(!working(&s));
}

#[test]
fn a_turn_that_ends_during_the_reopen_does_not_run_forever() {
    let (mut s, call) = reopening();
    hear(&mut s, words(6, "two"));
    hear(&mut s, done(7, "t-2"));
    hear(&mut s, mid_turn(call));
    assert!(text_of(&s).ends_with("one two"), "{}", text_of(&s));
    assert!(!working(&s), "its end came before the transcript that shows it running");
}

#[test]
fn what_the_transcript_already_holds_is_not_shown_twice() {
    let (mut s, call) = reopening();
    hear(&mut s, prompt(4, "t-2", "second ask"));
    hear(&mut s, words(5, "one "));
    hear(&mut s, words(6, "two"));
    hear(&mut s, mid_turn(call));
    let text = text_of(&s);
    for words in ["second ask", "one ", "two"] {
        assert_eq!(text.matches(words).count(), 1, "{words} shows once: {text}");
    }
}

#[test]
fn a_chat_followed_anew_takes_the_waiting_words_from_the_log() {
    let (mut s, call) = reopening();
    hear(&mut s, words(6, "two"));
    let error = WsError { code: "not_found".into(), message: "session not found".into(), details: None };
    hear(&mut s, Output::SessionLost { session_id: CHAT.into(), error });
    let since = s.session.sync.sent.len();
    hear(&mut s, mid_turn(call));
    assert_eq!(follows_since(&s, since), at(3), "from before the running turn's prompt");
    hear(&mut s, words(6, "two"));
    assert_eq!(text_of(&s).matches("two").count(), 1);
}

#[test]
fn words_only_a_snapshot_brought_during_the_reopen_come_back() {
    let (mut s, call) = reopening();
    let since = s.session.sync.sent.len();
    // The words at 6 fell into a hole of the live stream.
    hear(&mut s, snapshot());
    assert!(text_of(&s).ends_with("one two"), "it does not wait: {}", text_of(&s));
    assert!(!log_read_again(&s, since), "not before the open is through");
    hear(&mut s, mid_turn(call));
    assert!(log_read_again(&s, since), "the transcript was read before the words at 6");
    hear(&mut s, snapshot());
    assert!(text_of(&s).ends_with("second ask\none two"), "{}", text_of(&s));
    assert!(working(&s));
}

#[test]
fn a_link_replaced_during_the_reopen_asks_for_the_transcript_again() {
    let (mut s, old) = reopening();
    hear(&mut s, words(6, "two"));
    s.connect(Host::quiet());
    s.flush_chat();
    let call = last_read(&s);
    assert_ne!(call, old, "nobody answers the read of the old link");
    assert_eq!(waiting(&s), 1);
    hear(&mut s, mid_turn(call));
    assert_eq!(waiting(&s), 0);
    assert!(text_of(&s).ends_with("one two"), "{}", text_of(&s));
}

#[test]
fn a_change_of_computer_ends_the_reopen() {
    let (mut s, _) = reopening();
    hear(&mut s, words(6, "two"));
    s.reset_for_host_switch();
    s.connect(Host::quiet_for("host-b", "https://b.example"));
    s.flush_chat();
    assert!(!s.session.chat.acp.history_opening(CHAT), "the chat can be opened again after the return");
    assert_eq!(waiting(&s), 0);
    assert!(tail_reads(&s).is_empty(), "host-b has no such chat");
}

/// The idle chat after the host closed its agent, which has nothing to do.
fn closed() -> State {
    let mut s = idle_chat();
    s.session.chat.acp.sessions.get_mut(CHAT).expect("the chat").status = SessionStatus::Closed;
    let config = json!({ "id": "claude", "name": "Claude", "command": "claude" });
    s.session.chat.acp.agent_configs = vec![config.as_object().cloned().expect("a config")];
    s.session.sync.sent.clear();
    s
}

fn owned_by(s: &State, owners: Value) -> Output {
    let call = owner_call(s).expect("the host is asked who has the chat");
    Output::Reply { call, result: Ok(Some(owners)) }
}

#[test]
fn a_turn_the_host_begins_in_a_closed_chat_shows_whole() {
    let mut s = closed();
    // A routine, an idea or another device: the host opened the chat on a new agent for it.
    hear(&mut s, prompt(4, "t-2", "second ask"));
    hear(&mut s, words(5, "one "));
    let call = last_read(&s);
    hear(&mut s, mid_turn(call));
    hear(&mut s, words(6, "two "));
    let owners = json!([{ "id": "agent-2", "configId": "claude", "ownsSession": [CHAT], "capabilities": {} }]);
    let answer = owned_by(&s, owners);
    hear(&mut s, answer);
    hear(&mut s, words(7, "three"));
    assert!(text_of(&s).ends_with("second ask\none two three"), "{}", text_of(&s));
    let chat = &s.session.chat.acp.sessions[CHAT];
    assert_eq!((chat.agent_id.as_str(), &chat.status), ("agent-2", &SessionStatus::Active));
    assert!(working(&s));
    hear(&mut s, done(8, "t-2"));
    assert!(!working(&s));
    assert_eq!(tail_reads(&s).len(), 1, "one open for the whole turn");
}

#[test]
fn a_turn_that_ended_while_the_link_was_down_shows_and_starts_no_agent() {
    let mut s = closed();
    hear(&mut s, prompt(4, "t-2", "second ask"));
    hear(&mut s, words(5, "one two"));
    hear(&mut s, done(6, "t-2"));
    let Output::Reply { call, result: Ok(Some(mut tail)) } = ended_turn(last_read(&s), Some("claude")) else { panic!("a transcript") };
    tail["metadata"]["lastSeq"] = json!(6);
    let rows = tail["messages"].as_array_mut().expect("the messages");
    rows.extend([row("m3", "user", "second ask", 4), row("m4", "agent", "one two", 5)]);
    hear(&mut s, Output::Reply { call, result: Ok(Some(tail)) });
    let answer = owned_by(&s, json!([]));
    hear(&mut s, answer);
    assert!(text_of(&s).ends_with("second ask\none two"), "{}", text_of(&s));
    assert_eq!(asked(&s, WsRequestType::SpawnAgent), 0);
    assert_eq!(s.session.chat.acp.sessions[CHAT].status, SessionStatus::Closed);
    assert!(!s.session.chat.acp.history_opening(CHAT));
    hear(&mut s, prompt(4, "t-2", "second ask"));
    assert_eq!((waiting(&s), tail_reads(&s).len()), (0, 1), "the transcript has that turn");
}

/// The transcript after the first turn. `launch` says how the chat's agent is started.
fn ended_turn(call: u64, launch: Option<&str>) -> Output {
    let mut metadata = json!({ "id": CHAT, "agentId": "agent-1", "lastSeq": 3, "logEpoch": "e1", "turnActive": false });
    if let Some(config) = launch {
        metadata["agentConfigId"] = json!(config);
        metadata["cwd"] = json!("/work");
    }
    let messages = [row("m1", "user", "first ask", 1), row("m2", "agent", "first answer", 2)];
    Output::Reply { call, result: Ok(Some(json!({ "metadata": metadata, "messages": messages }))) }
}

fn asked(s: &State, wanted: WsRequestType) -> usize {
    s.session.sync.sent.iter().filter(|command| matches!(command, Command::Call { kind, .. } if *kind == wanted)).count()
}

/// The host's answer to an open that asks which agent has the chat.
fn host_agents(s: &mut State, agents: Value) {
    let call = last_call(s, WsRequestType::ListAgents);
    hear(s, Output::Reply { call, result: Ok(Some(agents)) });
}

/// `agent-3` has the chat, and left one command running in it.
fn owner() -> Value {
    json!([{ "id": "agent-3", "configId": "claude", "ownsSession": [CHAT], "workingSessions": [],
        "capabilities": { "sessionCapabilities": { "resume": {} } },
        "backgroundCommands": { "revision": 3, "sessions": { CHAT: [{ "toolCallId": "dev-server", "status": "running" }] } } }])
}

#[test]
fn an_idle_chat_opens_on_the_agent_that_has_it_and_keeps_its_commands() {
    let (mut s, call) = reopening();
    hear(&mut s, ended_turn(call, Some("claude")));
    host_agents(&mut s, owner());
    let resume = last_call(&s, WsRequestType::ResumeSession);
    hear(&mut s, prompt(4, "t-2", "second ask"));
    hear(&mut s, Output::Reply { call: resume, result: Ok(Some(json!({}))) });
    hear(&mut s, words(5, "one"));

    let session = &s.session.chat.acp.sessions[CHAT];
    assert_eq!((session.agent_id.as_str(), session.status), ("agent-3", SessionStatus::Active));
    assert_eq!(session.background_commands.as_ref().expect("its commands")["commands"][0]["toolCallId"], "dev-server");
    assert_eq!(asked(&s, WsRequestType::SpawnAgent), 0, "a second agent would take the chat, and the host would stop the command");
    assert!(working(&s) && text_of(&s).ends_with("second ask\none"), "a turn that starts meanwhile shows: {}", text_of(&s));
}

#[test]
fn a_reload_after_a_refresh_does_not_stop_a_chat_that_this_page_has_not_loaded() {
    for (chats, stops) in [(json!([CHAT, "in-another-tab"]), false), (json!([CHAT]), true)] {
        let (mut s, call) = reopening();
        hear(&mut s, ended_turn(call, Some("claude")));
        let mut agents = owner();
        agents[0]["ownsSession"] = chats;
        agents[0]["backgroundCommands"]["sessions"] = json!({});
        host_agents(&mut s, agents);
        let resume = last_call(&s, WsRequestType::ResumeSession);
        hear(&mut s, Output::Reply { call: resume, result: Ok(Some(json!({}))) });
        s.acp_step(Event::ReloadChat(CHAT.to_owned()));
        assert_eq!(asked(&s, WsRequestType::KillAgent), usize::from(stops), "the other chat's turn runs on agent-3");
        assert_eq!(asked(&s, WsRequestType::CloseSession), usize::from(!stops));
    }
}

#[test]
fn a_report_that_came_while_the_host_was_asked_wins_over_an_older_list() {
    let (mut s, call) = reopening();
    hear(&mut s, ended_turn(call, Some("claude")));
    let report = json!({ "_onBackgroundCommands": { "agentId": "agent-3", "sessionId": CHAT, "revision": 4, "commands": [] } });
    s.acp_step(serde_json::from_value(report).expect("an event"));
    let stopped = json!({ "_onAgentWorking": { "agentId": "agent-3", "sessionId": CHAT, "working": false } });
    s.acp_step(serde_json::from_value(stopped).expect("an event"));
    let mut agents = owner();
    agents[0]["workingSessions"] = json!([CHAT]);
    host_agents(&mut s, agents);
    assert_eq!(s.session.chat.acp.sessions[CHAT].agent_working, Some(false), "queued prompts would wait for good");
    let commands = s.session.chat.acp.sessions[CHAT].background_commands.clone().expect("its commands");
    assert_eq!((commands["revision"].as_f64(), &commands["commands"]), (Some(4.0), &json!([])));
}

#[test]
fn a_running_turn_shows_on_the_agent_that_has_the_chat() {
    let (mut s, call) = reopening();
    s.session.chat.acp.agent_status.remove("agent-1");
    let mut tail = mid_turn(call);
    if let Output::Reply { result: Ok(Some(tail)), .. } = &mut tail {
        tail["metadata"]["agentConfigId"] = json!("claude");
        tail["metadata"]["cwd"] = json!("/work");
    }
    hear(&mut s, tail);
    hear(&mut s, words(6, "two"));
    host_agents(&mut s, owner());
    assert_eq!(s.session.chat.acp.sessions[CHAT].agent_id, "agent-3");
    assert!(working(&s) && text_of(&s).ends_with("second ask\none two"), "{}", text_of(&s));
    assert_eq!(asked(&s, WsRequestType::SpawnAgent) + asked(&s, WsRequestType::ResumeSession), 0);
    hear(&mut s, done(7, "t-2"));
    assert!(!working(&s));
}

#[test]
fn a_host_that_cannot_list_its_agents_still_opens_the_chat() {
    let (mut s, call) = reopening();
    let config = json!({ "id": "claude", "name": "Claude", "command": "claude" });
    s.session.chat.acp.agent_configs = vec![config.as_object().cloned().expect("a config")];
    hear(&mut s, ended_turn(call, Some("claude")));
    let call = last_call(&s, WsRequestType::ListAgents);
    let error = WsError { code: "unsupported".into(), message: "no such list".into(), details: None };
    hear(&mut s, Output::Reply { call, result: Err(error) });
    assert_eq!(asked(&s, WsRequestType::SpawnAgent), 1);
}

#[test]
fn a_chat_does_not_go_back_to_an_agent_that_failed_here() {
    let (mut s, call) = reopening();
    let config = json!({ "id": "claude", "name": "Claude", "command": "claude" });
    s.session.chat.acp.agent_configs = vec![config.as_object().cloned().expect("a config")];
    s.session.chat.acp.agent_status.insert("agent-3".into(), json!("error"));
    hear(&mut s, ended_turn(call, Some("claude")));
    host_agents(&mut s, owner());
    assert_eq!((asked(&s, WsRequestType::SpawnAgent), asked(&s, WsRequestType::ResumeSession)), (1, 0));
}

#[test]
fn a_link_replaced_while_the_host_is_asked_for_the_owner_asks_again() {
    let (mut s, call) = reopening();
    hear(&mut s, ended_turn(call, Some("claude")));
    let old = last_call(&s, WsRequestType::ListAgents);
    s.connect(Host::quiet());
    s.flush_chat();
    assert_ne!(last_call(&s, WsRequestType::ListAgents), old);
    host_agents(&mut s, owner());
    assert_eq!(asked(&s, WsRequestType::ResumeSession), 1);
}

/// Leaves for another computer, comes back and opens the chat again.
fn there_and_back(s: &mut State) -> u64 {
    s.reset_for_host_switch();
    s.connect(Host::quiet_for("host-b", "https://b.example"));
    s.flush_chat();
    assert!(!s.session.chat.acp.history_opening(CHAT), "the open ended with the change of computer");
    assert!(s.session.chat.acp.sessions[CHAT].replaying().is_none());
    s.reset_for_host_switch();
    s.connect(Host::quiet());
    s.open_stopped_chat(CHAT);
    s.flush_chat();
    last_read(s)
}

#[test]
fn a_change_of_computer_ends_an_open_that_waits_for_its_agent() {
    let (mut s, call) = reopening();
    let config = json!({ "id": "claude", "name": "Claude", "command": "claude" });
    s.session.chat.acp.agent_configs = vec![config.as_object().cloned().expect("a config")];
    hear(&mut s, ended_turn(call, Some("claude")));
    host_agents(&mut s, json!([]));
    assert_eq!(asked(&s, WsRequestType::SpawnAgent), 1);
    assert!(s.session.chat.acp.history_opening(CHAT));
    let call = there_and_back(&mut s);
    hear(&mut s, ended_turn(call, Some("claude")));
    host_agents(&mut s, json!([]));
    assert_eq!(asked(&s, WsRequestType::SpawnAgent), 1, "a new start, not the one nobody answers");
}

fn last_call(s: &State, wanted: WsRequestType) -> u64 {
    let sent = s.session.sync.sent.iter().rev();
    let mut calls = sent.filter_map(|command| match command {
        Command::Call { call, kind, .. } if *kind == wanted => Some(*call),
        _ => None,
    });
    calls.next().expect("the call is sent")
}

#[test]
fn a_turn_that_starts_on_another_agent_during_the_open_shows_whole_and_once() {
    let (mut s, call) = reopening();
    // This device has not heard of the agent that will have the chat.
    s.session.chat.acp.agent_status.remove("agent-1");
    let config = json!({ "id": "claude", "name": "Claude", "command": "claude" });
    s.session.chat.acp.agent_configs = vec![config.as_object().cloned().expect("a config")];
    hear(&mut s, ended_turn(call, Some("claude")));
    // Nor does the host: that agent takes the chat after this answer.
    host_agents(&mut s, json!([]));
    let call = last_call(&s, WsRequestType::SpawnAgent);
    let agent = json!({ "agentId": "agent-2", "capabilities": { "loadSession": true }, "authMethods": [] });
    hear(&mut s, Output::Reply { call, result: Ok(Some(agent)) });
    let load = last_call(&s, WsRequestType::LoadSession);
    let since = s.session.sync.sent.len();
    // Another device sends its message to the agent that has the chat.
    hear(&mut s, prompt(4, "t-2", "second ask"));
    hear(&mut s, words(5, "one "));
    let message = format!("ACP_SESSION_OWNED_BY_OTHER: session {CHAT} is owned by live agent agent-1 with a turn in flight");
    let refusal = WsError { code: "session_owned_by_other".into(), message, details: None };
    hear(&mut s, Output::Reply { call: load, result: Err(refusal) });
    hear(&mut s, words(6, "two "));
    let Output::Reply { call, result: Ok(Some(mut tail)) } = mid_turn(last_read(&s)) else { panic!("a transcript") };
    assert!(s.session.sync.sent[since..].iter().any(|c| matches!(c, Command::Call { call: read, .. } if *read == call)), "the history is read again");
    tail["metadata"]["agentConfigId"] = json!("claude");
    tail["metadata"]["cwd"] = json!("/work");
    hear(&mut s, Output::Reply { call, result: Ok(Some(tail)) });
    let owner = owner_call(&s).expect("the open asks who runs the chat");
    let owners = json!([{ "id": "agent-1", "configId": "claude", "ownsSession": [CHAT], "capabilities": { "loadSession": true } }]);
    hear(&mut s, Output::Reply { call: owner, result: Ok(Some(owners)) });
    let chat = &s.session.chat.acp.sessions[CHAT];
    assert_eq!((chat.agent_id.as_str(), &chat.status, &chat.last_error), ("agent-1", &SessionStatus::Active, &Some(None)));
    assert!(working(&s));
    assert_eq!((asked(&s, WsRequestType::SpawnAgent), asked(&s, WsRequestType::LoadSession)), (1, 1), "no other agent gets it");
    hear(&mut s, words(7, "three"));
    assert!(text_of(&s).ends_with("second ask\none two three"), "{}", text_of(&s));
    hear(&mut s, done(8, "t-2"));
    assert!(!working(&s));
}

#[test]
fn a_change_of_computer_ends_an_open_that_waits_for_load() {
    let (mut s, call) = reopening();
    s.session.chat.acp.agents.insert("agent-1".into(), json!({ "id": "agent-1", "capabilities": { "loadSession": true } }));
    hear(&mut s, ended_turn(call, None));
    assert_eq!(asked(&s, WsRequestType::LoadSession), 1);
    assert!(s.session.chat.acp.history_opening(CHAT));
    let call = there_and_back(&mut s);
    hear(&mut s, ended_turn(call, None));
    assert_eq!(asked(&s, WsRequestType::LoadSession), 1);
}

#[test]
fn a_change_of_computer_ends_the_read_of_an_older_page() {
    let mut s = idle_chat();
    s.acp_step(Event::LoadOlderMessages(CHAT.into(), 50));
    assert!(s.session.chat.acp.loading_older(CHAT));
    s.reset_for_host_switch();
    assert!(!s.session.chat.acp.loading_older(CHAT), "the reader can scroll up again after the return");
}

#[test]
fn a_read_the_host_never_answers_does_not_hold_the_words_back() {
    let (mut s, call) = reopening_from(SessionStatus::Error);
    let now = s.now;
    hear(&mut s, words(6, "two"));
    assert_eq!(s.held_events_tick(now + HELD_S - 1.0), (false, Some(now + HELD_S)));
    assert!(!text_of(&s).contains("two"));
    assert_eq!(s.held_events_tick(now + HELD_S), (true, None));
    assert!(text_of(&s).contains("two"), "a crashed chat shows its live words again: {}", text_of(&s));
    hear(&mut s, words(7, " three"));
    assert!(text_of(&s).contains("two three"));

    // The answer comes after all, and its transcript ends at 5.
    let since = s.session.sync.sent.len();
    hear(&mut s, mid_turn(call));
    assert!(log_read_again(&s, since));
}

#[test]
fn more_words_than_the_limit_are_read_again_and_not_held() {
    let (mut s, call) = reopening();
    let last = 5 + HELD_LIMIT as u64;
    for seq in 6..last {
        hear(&mut s, words(seq, "x"));
    }
    assert_eq!(waiting(&s), HELD_LIMIT - 1);
    hear(&mut s, words(last, "x"));
    assert_eq!(waiting(&s), 0);
    hear(&mut s, words(last + 1, "x"));
    assert_eq!(waiting(&s), 0, "no new wait in the same open");
    let since = s.session.sync.sent.len();
    hear(&mut s, mid_turn(call));
    assert!(log_read_again(&s, since), "the words are not lost");
    let since = s.session.sync.sent.len();
    s.flush_chat();
    assert!(follows_since(&s, since).is_empty(), "once");
}

#[test]
fn words_of_a_sub_agent_the_transcript_already_holds_are_not_added_twice() {
    let (mut s, call) = reopening();
    let sub = |seq: u64, text: &str| {
        let mut output = words(seq, text);
        if let Output::Event(event) = &mut output {
            event.payload["parentToolCallId"] = json!("task-1");
        }
        output
    };
    hear(&mut s, sub(7, "looked "));
    hear(&mut s, sub(8, "around"));
    let mut reply = mid_turn(call);
    if let Output::Reply { result: Ok(Some(tail)), .. } = &mut reply {
        tail["metadata"]["lastSeq"] = json!(7);
        tail["toolCalls"] = json!([{
            "toolCallId": "task-1", "title": "Explore", "status": "in_progress", "seq": 6,
            "subagentMessages": [{ "seq": 7, "timestamp": 1, "text": "looked " }],
        }]);
    }
    hear(&mut s, reply);
    let call = s.session.chat.acp.tool_calls[CHAT].iter().find(|call| call["toolCallId"] == "task-1").expect("the sub-agent's call");
    let said: String = call["subagentMessages"].as_array().into_iter().flatten().filter_map(|m| m["text"].as_str()).collect();
    assert_eq!(said, "looked around");
}

/// This device read the list of agents before another one added the chat's, or has not read
/// it yet.
#[test]
fn a_chat_whose_agent_is_not_in_the_list_reads_the_list_again_before_it_opens() {
    let (mut s, call) = reopening();
    hear(&mut s, ended_turn(call, Some("claude")));
    host_agents(&mut s, json!([]));
    assert_eq!(asked(&s, WsRequestType::SpawnAgent), 0);
    let call = last_call(&s, WsRequestType::StoreRead);
    let list = json!({ "exists": true, "revision": 2, "value": [{ "id": "claude", "name": "Claude", "command": "claude" }] });
    hear(&mut s, Output::Reply { call, result: Ok(Some(list)) });
    assert_eq!(asked(&s, WsRequestType::SpawnAgent), 1, "its agent starts");

    // Once per open: a list without the agent, or no list, leaves the chat to be read.
    for result in [Ok(Some(json!({ "exists": false }))), Err(WsError { code: "closed".into(), message: "gone".into(), details: None })] {
        let (mut s, call) = reopening();
        hear(&mut s, ended_turn(call, Some("claude")));
        host_agents(&mut s, json!([]));
        let reads = asked(&s, WsRequestType::StoreRead);
        let call = last_call(&s, WsRequestType::StoreRead);
        hear(&mut s, Output::Reply { call, result });
        assert_eq!(asked(&s, WsRequestType::StoreRead), reads);
        assert!(!s.session.chat.acp.history_opening(CHAT));
        assert!(text_of(&s).contains("first answer"));
    }
}

/// The open found the chat's old agent, and the host refuses it: another one has the chat.
fn refused_for(owner: &str) -> State {
    refused_after(owner, Vec::new())
}

/// `event` as the agent `agent-2` sends it.
fn of_agent_2(event: Output) -> Output {
    let Output::Event(mut event) = event else { panic!("an event") };
    event.payload["agentId"] = json!("agent-2");
    Output::Event(event)
}

/// [`refused_for`], with what the host streams before its refusal.
fn refused_after(owner: &str, streamed: Vec<Output>) -> State {
    let (mut s, call) = reopening();
    let acp = &mut s.session.chat.acp;
    acp.agents.insert("agent-1".into(), json!({ "id": "agent-1", "capabilities": { "sessionCapabilities": { "resume": {} } } }));
    acp.agent_status.insert("agent-2".into(), json!("connected"));
    hear(&mut s, ended_turn(call, None));
    for event in streamed {
        hear(&mut s, event);
    }
    refuse(&mut s, owner);
    s
}

fn refuse(s: &mut State, owner: &str) {
    let call = last_call(s, WsRequestType::ResumeSession);
    let message = format!("ACP_SESSION_OWNED_BY_OTHER: session {CHAT} is owned by live agent {owner} with a turn in flight; stop that agent or wait");
    hear(s, Output::Reply { call, result: Err(WsError { code: "session_owned_by_other".into(), message, details: None }) });
}

#[test]
fn a_chat_that_another_live_agent_has_opens_on_that_agent() {
    let mut s = refused_for("agent-2");
    let session = &s.session.chat.acp.sessions[CHAT];
    assert_eq!((session.agent_id.as_str(), session.status), ("agent-2", SessionStatus::Active));
    assert!(session.last_error.clone().flatten().is_none(), "{:?}", session.last_error);
    // The host may still get the turn ready, and it can be stopped before the agent has it.
    assert!(!working(&s), "its prompt is not in the log yet");
    hear(&mut s, of_agent_2(prompt(4, "t-2", "second ask")));
    assert!(working(&s));
    hear(&mut s, of_agent_2(words(5, "on it")));
    hear(&mut s, of_agent_2(done(6, "t-2")));
    assert!(!working(&s) && text_of(&s).ends_with("second ask\non it"));

    // An agent this client has never heard of is looked for once.
    let mut s = refused_for("agent-3");
    assert!(s.session.chat.acp.history_opening(CHAT));
    let call = last_call(&s, WsRequestType::GetSessionPayloadTail);
    hear(&mut s, ended_turn(call, None));
    refuse(&mut s, "agent-3");
    let session = &s.session.chat.acp.sessions[CHAT];
    assert_eq!(session.agent_id, "agent-1");
    assert!(session.last_error.clone().flatten().is_some(), "the chat says why it did not open");
}

#[test]
fn a_turn_that_begins_while_the_open_is_refused_shows() {
    let ask = || of_agent_2(prompt(4, "t-2", "second ask"));
    let mut s = refused_after("agent-2", vec![ask()]);
    assert!(working(&s), "its prompt came before the refusal");
    hear(&mut s, of_agent_2(words(5, "on it")));
    hear(&mut s, of_agent_2(done(6, "t-2")));
    assert!(!working(&s) && text_of(&s).ends_with("second ask\non it"), "{}", text_of(&s));

    let s = refused_after("agent-2", vec![ask(), of_agent_2(words(5, "done")), of_agent_2(done(6, "t-2"))]);
    assert!(!working(&s), "one that is over already does not");
}

/// An older host gives the prompt no turn id.
#[test]
fn a_prompt_without_a_turn_id_during_the_refused_open_shows_its_turn() {
    let ask = || {
        let Output::Event(mut event) = of_agent_2(prompt(4, "t-2", "second ask")) else { panic!("an event") };
        event.payload.as_object_mut().expect("a payload").remove("turnId");
        Output::Event(event)
    };
    let mut s = refused_after("agent-2", vec![ask()]);
    assert!(working(&s), "its prompt came before the refusal");
    hear(&mut s, of_agent_2(done(5, "t-2")));
    assert!(!working(&s));
    let s = refused_after("agent-2", vec![ask(), of_agent_2(done(5, "t-2"))]);
    assert!(!working(&s), "one that is over already does not");
}

/// The transcript shows a running turn whose agent is gone from here, so the open starts one.
/// The host refuses it, as another agent has the chat by now.
#[test]
fn a_turn_that_ends_before_the_refusal_is_over() {
    for ended in [false, true] {
        let (mut s, call) = reopening();
        let acp = &mut s.session.chat.acp;
        acp.agent_status.remove("agent-1");
        acp.agent_status.insert("agent-2".into(), json!("connected"));
        let config = json!({ "id": "claude", "name": "Claude", "command": "claude" });
        acp.agent_configs = vec![config.as_object().cloned().expect("a config")];
        let mut tail = mid_turn(call);
        if let Output::Reply { result: Ok(Some(tail)), .. } = &mut tail {
            tail["metadata"]["agentConfigId"] = json!("claude");
            tail["metadata"]["cwd"] = json!("/work");
        }
        hear(&mut s, tail);
        host_agents(&mut s, json!([]));
        let call = last_call(&s, WsRequestType::SpawnAgent);
        let started = json!({ "agentId": "fresh", "capabilities": { "sessionCapabilities": { "resume": {} } } });
        hear(&mut s, Output::Reply { call, result: Ok(Some(started)) });
        let call = last_call(&s, WsRequestType::ResumeSession);
        if ended {
            hear(&mut s, of_agent_2(done(6, "t-2")));
        }
        let message = format!("ACP_SESSION_OWNED_BY_OTHER: session {CHAT} is owned by live agent agent-2 with a turn in flight; stop that agent or wait");
        hear(&mut s, Output::Reply { call, result: Err(WsError { code: "session_owned_by_other".into(), message, details: None }) });
        assert_eq!(s.session.chat.acp.sessions[CHAT].agent_id, "agent-2");
        assert_eq!(working(&s), !ended, "ended {ended}");
    }
}

/// The same computer over a new connection: nothing answers the read that is out.
#[test]
fn a_link_replaced_while_the_list_of_agents_is_read_asks_again() {
    let (mut s, call) = reopening();
    hear(&mut s, ended_turn(call, Some("claude")));
    host_agents(&mut s, json!([]));
    let old = last_call(&s, WsRequestType::StoreRead);
    s.connect(Host::quiet());
    s.flush_chat();
    let waits = |s: &State| s.session.sync.pending.iter().find(|(_, p)| matches!(p, crate::sync::Pending::ReadAgents(Some(_)))).map(|(call, _)| *call);
    let call = waits(&s).expect("asked again");
    assert_ne!(call, old);
    let list = json!({ "exists": true, "revision": 2, "value": [{ "id": "claude", "name": "Claude", "command": "claude" }] });
    hear(&mut s, Output::Reply { call, result: Ok(Some(list)) });
    assert_eq!(asked(&s, WsRequestType::SpawnAgent), 1);
}
