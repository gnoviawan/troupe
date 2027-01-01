//! Where the wire reverse applies (`normalizeUserMessageBlocks`, the `user_prompt` echo): a
//! prompt another client sent, and a user bubble that finished streaming, show chips and the
//! user's text, not the wire framing.

use serde_json::{Value, json};

use super::transcript::UserPromptEvent;
use super::turn::normalize_user_message;
use super::types::ChatMessage;
use super::{Env, Event, State, step};
use crate::Ids;

struct Counter(u64);

impl Ids for Counter {
    fn next_id(&mut self) -> String {
        self.0 += 1;
        format!("id-{}", self.0)
    }
}

const PATH: &str = "/home/u/.agents/skills/git-worktree/SKILL.md";

fn chat() -> State {
    serde_json::from_value(json!({
        "sessions": { "s1": {
            "id": "s1", "agentId": "agent-1", "cwd": "/work", "status": "active",
            "title": null, "activeTurn": false, "openTurnId": null, "createdAt": 1
        } },
        "messages": { "s1": [] }, "toolCalls": {}, "plans": {}, "commands": {},
        "commandsSeq": {}, "sessionUsage": {}, "sessionIndex": [{ "id": "s1" }],
        "pendingPermissions": {}, "pendingQuestions": {}, "pendingElicitations": {},
        "pendingBrowserConsents": {}, "agentStatus": { "agent-1": "connected" },
        "turnEndNotices": {}, "promptQueues": {}, "suppressQueueFlush": {},
        "agentOptionsCache": {}, "configToLiveAgent": {}, "activeSessionId": "s1",
        "preparedSessions": {}, "agentSwitches": {}, "agents": {}, "pendingSignIn": {},
        "autoOpenBrowserUrl": {}, "launchingSessionIds": {}, "discoveredSessions": {},
        "book": { "seq": 0, "historyWatermarks": {} }
    }))
    .expect("a state")
}

fn echo(state: &mut State, turn: &str, blocks: Vec<Value>) {
    echo_with(state, turn, blocks, None, None);
}

fn echo_with(state: &mut State, turn: &str, blocks: Vec<Value>, knows: Option<Value>, via: Option<Value>) {
    let mut ids = Counter(0);
    let mut env = Env {
        now: 1_000.0,
        ids: &mut ids,
        server_history: false,
    };
    let event = UserPromptEvent {
        session_id: "s1".into(),
        turn_id: Some(turn.into()),
        content: Some(blocks),
        knows,
        via,
    };
    step(state, Event::UserPrompt(event, Some(3.0)), &mut env);
}

fn texts(state: &State) -> Vec<String> {
    state.messages["s1"]
        .iter()
        .flat_map(|m| m.blocks.iter())
        .filter_map(|b| b["text"].as_str().map(str::to_owned))
        .collect()
}

#[test]
fn a_remote_echo_shows_chips_not_the_skill_framing() {
    let mut state = chat();
    let wire = format!("# Agent Skills\n\ngit-worktree: {PATH}\n\n---\n\nuse (git-worktree) now");
    echo(
        &mut state,
        "t1",
        vec![json!({ "type": "text", "text": wire })],
    );
    assert_eq!(
        texts(&state),
        vec!["use \u{E000}git-worktree\u{E001} now".to_owned()]
    );
}

#[test]
fn a_remote_echo_drops_the_chat_envelope_and_restores_file_pills() {
    let mut state = chat();
    echo(
        &mut state,
        "t1",
        vec![
            json!({ "type": "text", "text": "see (a.ts) and (conversation: Bug [termul-chat:c1])" }),
            json!({ "type": "text", "text": "<termul-conversation id=\"c1\" title=\"Bug\">\nUser: hi\n</termul-conversation>" }),
            json!({ "type": "resource_link", "uri": "file:///w/a.ts", "name": "a.ts" }),
        ],
    );
    let shown = texts(&state);
    assert_eq!(
        shown.len(),
        1,
        "the envelope is not a bubble block: {shown:?}"
    );
    assert_eq!(
        shown[0],
        "see \u{E006}a.ts\u{1F}/w/a.ts\u{E007} and \u{E00A}Bug\u{1F}c1\u{E00B}"
    );
}

#[test]
fn an_echo_of_a_chat_own_prompt_still_dedups_against_its_display_text() {
    let mut state = chat();
    let mut ids = Counter(0);
    let mut env = Env {
        now: 1_000.0,
        ids: &mut ids,
        server_history: false,
    };
    step(
        &mut state,
        Event::SendPrompt("s1".into(), "use \u{E000}git-worktree\u{E001} now".into()),
        &mut env,
    );
    let before = state.messages["s1"].len();
    let wire = format!("# Agent Skills\n\ngit-worktree: {PATH}\n\n---\n\nuse (git-worktree) now");
    echo(
        &mut state,
        "id-1",
        vec![json!({ "type": "text", "text": wire })],
    );
    assert_eq!(
        state.messages["s1"].len(),
        before,
        "the echo is the same bubble"
    );
}

#[test]
fn a_finished_user_bubble_reads_its_framing_back() {
    let wire = format!("# Agent Skills\n\ngit-worktree: {PATH}\n\n---\n\n(git-worktree)");
    let mut message: ChatMessage = serde_json::from_value(json!({
        "id": "m", "role": "user", "streaming": false, "timestamp": 1,
        "blocks": [{ "type": "text", "text": wire }, { "type": "image", "data": "abc" }]
    }))
    .expect("a message");
    normalize_user_message(&mut message);
    assert_eq!(
        message.blocks[0]["text"],
        json!("\u{E000}git-worktree\u{E001}")
    );
    assert_eq!(message.blocks[1], json!({ "type": "image", "data": "abc" }));
}

#[test]
fn an_agent_message_that_echoes_the_framing_is_untouched() {
    let wire = format!("# Agent Skills\n\ngit-worktree: {PATH}\n\n---\n\n(git-worktree)");
    let mut message: ChatMessage = serde_json::from_value(json!({
        "id": "m", "role": "agent", "streaming": false, "timestamp": 1,
        "blocks": [{ "type": "text", "text": wire.clone() }]
    }))
    .expect("a message");
    normalize_user_message(&mut message);
    assert_eq!(message.blocks[0]["text"], json!(wire));
}

#[test]
fn a_restored_and_an_echoed_skill_prompt_keep_the_skill_paths_for_retry() {
    let wire = format!("# Agent Skills\n\ngit-worktree: {PATH}\n\n---\n\n(git-worktree)");
    let kept = vec![("git-worktree".to_owned(), PATH.to_owned())];

    let mut message: ChatMessage = serde_json::from_value(json!({
        "id": "m", "role": "user", "streaming": false, "timestamp": 1,
        "blocks": [{ "type": "text", "text": wire.clone() }]
    }))
    .expect("a message");
    normalize_user_message(&mut message);
    assert_eq!(message.blocks[0]["text"], json!("\u{E000}git-worktree\u{E001}"));
    assert_eq!(super::queries::wire_skills(&message), kept);

    let mut state = chat();
    echo(&mut state, "t1", vec![json!({ "type": "text", "text": wire })]);
    assert_eq!(super::queries::wire_skills(&state.messages["s1"][0]), kept);

    // A prompt with no framing keeps none.
    let mut plain: ChatMessage = serde_json::from_value(json!({
        "id": "p", "role": "user", "streaming": false, "timestamp": 1,
        "blocks": [{ "type": "text", "text": "hi" }]
    }))
    .expect("a message");
    normalize_user_message(&mut plain);
    assert!(super::queries::wire_skills(&plain).is_empty());
}

#[test]
fn the_bubble_a_client_sent_itself_gets_what_the_teammate_was_told() {
    let mut state = chat();
    let blocks = || vec![json!({ "type": "text", "text": "What did you do?" })];
    let shop = json!({ "groupId": "shop", "name": "Shop team", "count": 1, "since": 5 });
    let knows = json!({ "places": [shop], "text": "- Shop team" });
    echo(&mut state, "t1", blocks());
    echo_with(&mut state, "t1", blocks(), Some(knows.clone()), None);
    let rows = &state.messages["s1"];
    assert_eq!(rows.len(), 1);
    assert_eq!(crate::crew_knows::news(&rows[0]).expect("news").places[0].count, 1);
    echo(&mut state, "t2", blocks());
    let rows = &state.messages["s1"];
    assert_eq!(rows.len(), 2);
    assert_eq!(crate::crew_knows::news(&rows[1]), None);
}

#[test]
fn a_message_from_the_phone_says_so_while_it_arrives() {
    let mut state = chat();
    let blocks = || vec![json!({ "type": "text", "text": "Ship it" })];
    echo_with(&mut state, "t1", blocks(), None, Some(json!("telegram")));
    echo_with(&mut state, "t2", blocks(), None, Some(json!({ "newer": true })));
    echo(&mut state, "t3", blocks());
    let from: Vec<_> = state.messages["s1"].iter().map(crate::crew_via::of).collect();
    assert_eq!(from, [Some("from Telegram"), None, None]);
}
