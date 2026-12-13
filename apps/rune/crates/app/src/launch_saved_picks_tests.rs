//! The agent's saved picks on the launcher (`AgentLauncher`'s restore): a quick chat's launcher
//! shows them before Send, and a launched chat whose saved-picks read is still out holds its
//! picks and its first prompt until the read lands.

use client::ws::{Command, Output};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

use crate::State;
use crate::composer::Host;
use crate::launch_claim_tests::{calls, ready};
use crate::new_chat::QUICK;
use crate::tests::read_reply;

/// The call reading cfg-a's saved picks, sent since `from`.
fn saved_picks_read(s: &State, from: usize) -> u64 {
    s.session.sync.sent[from..]
        .iter()
        .find_map(|c| match c {
            Command::Call { call, kind: WsRequestType::StoreRead, payload, .. }
                if payload["key"].as_str().is_some_and(|k| k.ends_with("agents/composer-options/cfg-a")) =>
            {
                Some(*call)
            }
            _ => None,
        })
        .expect("the agent's saved picks are read")
}

fn models() -> Value {
    json!({ "currentModelId": "sonnet", "availableModels": [
        { "modelId": "sonnet", "name": "Sonnet" }, { "modelId": "opus", "name": "Opus" }
    ]})
}

fn models_set(s: &State) -> Vec<(Value, Value)> {
    calls(s, WsRequestType::SetModel).into_iter().map(|(_, p)| (p["sessionId"].clone(), p["modelId"].clone())).collect()
}

fn prompted(s: &State) -> Vec<Value> {
    calls(s, WsRequestType::SendPrompt).into_iter().map(|(_, p)| p["sessionId"].clone()).collect()
}

/// The quick launcher's agent spawned and its chat created.
fn quick_chat_created(s: &mut State) {
    s.launch_spawned(Ok(Some(json!({ "agentId": "agent-q" }))));
    s.launch_created("agent-q".into(), Vec::new(), Ok(Some(json!({ "sessionId": "chat-q", "models": models() }))));
    s.flush_chat();
}

/// A quick chat sent from a cold launcher: its session exists while the saved-picks read the
/// Send asked for is still out.
fn created_before_the_read() -> (State, u64) {
    let mut s = ready();
    s.open_new_quick_chat("test");
    let host = Host::Launcher(QUICK.into());
    s.draft_mut(&host).edit.insert("hi");
    let from = s.session.sync.sent.len();
    s.composer_send(&host);
    let read = saved_picks_read(&s, from);
    quick_chat_created(&mut s);
    (s, read)
}

/// [`created_before_the_read`] with the launcher's own model picked before Send.
fn picked_before_the_read() -> State {
    let mut s = ready();
    s.open_new_quick_chat("test");
    let host = Host::Launcher(QUICK.into());
    s.session.composer.selector.launcher_picks.insert(host.clone(), ("cfg-a".into(), json!({ "modelId": "opus" })));
    s.draft_mut(&host).edit.insert("hi");
    s.composer_send(&host);
    quick_chat_created(&mut s);
    s
}

#[test]
fn a_saved_picks_read_still_out_at_session_creation_holds_the_picks_and_the_prompt() {
    let (mut s, read) = created_before_the_read();
    assert!(models_set(&s).is_empty(), "nothing is set before the saved picks land");
    assert!(prompted(&s).is_empty(), "the first prompt waits for the saved picks");
    s.apply(read_reply(read, json!({ "modelId": "opus" })));
    s.flush_chat();
    assert_eq!(models_set(&s), [(json!("chat-q"), json!("opus"))], "the saved model is set once the read lands");
    assert!(prompted(&s).is_empty(), "the first prompt waits for the model");
}

#[test]
fn a_failed_saved_picks_read_lets_the_held_prompt_go() {
    let (mut s, read) = created_before_the_read();
    let error = WsError { code: "store_error".into(), message: String::new(), details: None };
    s.apply(Output::Reply { call: read, result: Err(error) });
    s.flush_chat();
    assert!(models_set(&s).is_empty(), "no saved model to set");
    assert_eq!(prompted(&s), [json!("chat-q")], "the first prompt goes");
}

/// #2770: a saved-picks read that never lands must not drop the launcher's own picks with the
/// hold's timeout. They apply over no saved record, and the first prompt then goes.
#[test]
fn a_launch_whose_saved_picks_never_land_still_applies_the_launchers_own_picks() {
    let mut s = picked_before_the_read();
    assert!(models_set(&s).is_empty(), "nothing is set before the picks apply");
    assert!(prompted(&s).is_empty(), "the first prompt waits for the picks");

    s.launch_holds_tick(10_000.0);

    assert_eq!(models_set(&s), [(json!("chat-q"), json!("opus"))], "the launcher's own model applies without the saved record");
    assert!(prompted(&s).is_empty(), "the first prompt waits for the model to settle");
}

#[test]
fn the_quick_launcher_shows_its_agents_saved_model_before_send() {
    let mut s = ready();
    s.session.chat.acp.agent_options_cache.insert("cfg-a".into(), json!({ "models": models() }));
    s.open_new_quick_chat("test");
    let host = Host::Launcher(QUICK.into());
    s.session.composer.attach.shown.borrow_mut().push(host.clone());
    let shown_model = |s: &State| s.selector_ctx(&host).catalog().and_then(|c| c.current_value);
    assert_eq!(shown_model(&s).as_deref(), Some("sonnet"), "the cached list's model before the read");

    let from = s.session.sync.sent.len();
    s.launcher_warm();
    let read = saved_picks_read(&s, from);
    s.apply(read_reply(read, json!({ "modelId": "opus" })));
    s.launcher_warm();
    assert_eq!(shown_model(&s).as_deref(), Some("opus"), "the saved model shows on the launcher");

    s.draft_mut(&host).edit.insert("hi");
    s.composer_send(&host);
    quick_chat_created(&mut s);
    assert_eq!(models_set(&s), [(json!("chat-q"), json!("opus"))], "the chat starts on the model shown");
}
