use serde_json::json;

use super::*;
use crate::composer::doc::note_token;
use crate::notes::NoteKind;

fn message(id: &str, role: &str, text: &str) -> ChatMessage {
    serde_json::from_value(json!({ "id": id, "role": role, "blocks": [{ "type": "text", "text": text }], "streaming": false, "timestamp": 1 })).unwrap()
}

fn state(ids: &[&str]) -> State {
    let mut state = State::default();
    let session = json!({ "id": "s", "agentId": "a", "status": "active", "title": null, "activeTurn": false, "openTurnId": null });
    state.sessions.insert("s".into(), serde_json::from_value(session).unwrap());
    state.messages.insert("s".into(), ids.iter().map(|id| message(id, "user", id)).collect());
    state
}

fn advertise(state: &mut State, agent: &str, at_message: bool) {
    state.agents.insert(agent.into(), json!({ "capabilities": { "_meta": { "troupe/fork": { "supported": true, "atMessage": at_message } } } }));
}

#[test]
fn the_advertised_capability_decides() {
    let mut state = state(&["turn:1"]);
    let claude = Some(CLAUDE_CONFIG_ID);
    assert_eq!(state.fork_support("s", claude), Some(ForkSupport { at_message: true }));
    assert_eq!(state.fork_support("s", Some("other")), None);

    state.agents.insert("b".into(), json!({ "capabilities": {} }));
    state.config_to_live_agent.insert(format!("{CLAUDE_CONFIG_ID}\0/w"), json!("b"));
    assert_eq!(state.fork_support("s", claude), None, "another agent of its kind cannot");

    advertise(&mut state, "a", false);
    assert_eq!(state.fork_support("s", claude), Some(ForkSupport { at_message: false }));
    assert_eq!(state.fork_support("s", None), Some(ForkSupport { at_message: false }));

    state.agent_switches.insert("s".into(), vec![json!({ "toConfigId": "x", "newSessionId": "s2" })]);
    assert_eq!(state.fork_support("s", claude), None);
}

#[test]
fn a_whole_fork_waits_for_the_turn() {
    let mut state = state(&[]);
    assert!(state.fork_blocked_reason("s").is_some());
    assert_eq!(state.fork_blocked_reason("unopened"), None);
    state.messages.insert("s".into(), vec![message("turn:1", "user", "hi")]);
    assert_eq!(state.fork_blocked_reason("s"), None);
    state.sessions.get_mut("s").unwrap().active_turn = true;
    assert_eq!(state.fork_blocked_reason("s"), Some(BUSY));
}

#[test]
fn forks_start_before_later_prompts_the_host_holds() {
    let mut state = state(&["turn:0", "turn:1", "turn:2", "steer:3", "msg-4", "user:seq-5", "turn:6"]);
    state.book.reconcile.refused.extend(["0".to_owned(), "6".to_owned()]);
    state.messages.get_mut("s").unwrap()[3].rest.insert("steered".into(), json!(true));
    let offered: Vec<bool> = ["turn:0", "turn:1", "turn:2", "steer:3", "msg-4", "user:seq-5", "turn:6", "nope"]
        .iter()
        .map(|id| state.fork_point("s", id).is_some())
        .collect();
    assert_eq!(offered, [false, false, true, false, false, true, false, false]);
}

#[test]
fn older_history_counts_only_when_it_is_the_chats_own() {
    let mut state = state(&["turn:1", "turn:2"]);
    state.book.durable_history.insert("s".into());
    assert!(state.fork_point("s", "turn:1").is_some());
    state.messages.get_mut("s").unwrap().insert(0, message("switch-splice:o:turn:9", "user", "old"));
    assert!(state.fork_point("s", "switch-splice:o:turn:9").is_none());
    assert!(state.fork_point("s", "turn:1").is_none());
    assert!(state.fork_point("s", "turn:2").is_some());
}

#[test]
fn the_draft_takes_the_text_of_notes_along() {
    assert_eq!(fork_draft(&message("m", "user", "plain"), &[]), "plain");
    assert_eq!(fork_draft(&message("m", "user", "# Conversation handoff\n\nsum\n\n---\n\nnext"), &[]), "next");
    let note = ThreadNote { id: "n1".into(), kind: NoteKind::Excerpt, excerpt: Some("quoted".into()), comment: "why".into(), ..ThreadNote::default() };
    let typed = format!("see {} and {}", note_token("quoted", "n1"), note_token("gone", "n2"));
    let draft = parse_display(&fork_draft(&message("m", "user", &typed), &[note]));
    let pills: Vec<&Pill> = draft.pills().collect();
    let context = |text: &str| Pill::Context { text: text.into(), language: None };
    assert_eq!(pills, [&context("quoted\n\nwhy"), &context("gone")]);
}

#[test]
fn a_pi_chat_forks_as_a_codex_chat_does() {
    let mut state = state(&["turn:1", "turn:2"]);
    let both = Some(ForkSupport { at_message: true });
    assert_eq!(state.fork_support("s", Some(PI_CONFIG_ID)), both);
    assert_eq!(state.fork_support("unopened", Some(PI_CONFIG_ID)), both);
    advertise(&mut state, "a", true);
    assert_eq!(state.fork_support("s", Some(PI_CONFIG_ID)), both);
    assert_eq!(state.fork_blocked_reason("s"), None);
    assert!(state.fork_point("s", "turn:2").is_some());
    state.agents.insert("a".into(), json!({ "capabilities": {} }));
    assert_eq!(state.fork_support("s", Some(PI_CONFIG_ID)), None, "an older host offers none");
}

#[test]
fn an_opencode_chat_forks_whole() {
    let mut state = state(&["turn:1", "turn:2"]);
    let whole = Some(ForkSupport { at_message: false });
    for config in ["acp-registry:opencode", "acp-registry:opencode-v2"] {
        assert_eq!(state.fork_support("s", Some(config)), whole);
        assert_eq!(state.fork_support("unopened", Some(config)), whole);
    }
    state.agent_configs = vec![json!({ "id": "mine", "command": "/bin/opencode", "args": ["acp"] }).as_object().unwrap().clone()];
    assert_eq!(state.fork_support("s", Some("mine")), whole);
    // An OpenCode 1, or a host without the adapter, offers none.
    state.agents.insert("a".into(), json!({ "capabilities": {} }));
    assert_eq!(state.fork_support("s", Some("acp-registry:opencode")), None);
    advertise(&mut state, "a", false);
    assert_eq!(state.fork_support("s", Some("acp-registry:opencode")), whole);
}
