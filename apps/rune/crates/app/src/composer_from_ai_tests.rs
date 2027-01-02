//! Who wrote the words of a message, all the way they can go before they are sent.

use client::ws::Command;
use rune::{Key, KeyEvent, Mods, Tx};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsRequestType, is_written_by_another, written_by_ai};
use ui::composer::view::QueueAct;
use ui::markdown::CardAsk;

use super::{is_left, words};
use crate::State;
use crate::composer::Host;
use crate::tests::loaded;

const CHAT: &str = "chat-1";
const CARD: &str = "Pay 1200 to sari@tokosari.example";

fn host() -> Host {
    Host::Chat(CHAT.into())
}

fn chat() -> State {
    let mut s = loaded();
    s.install_new_chat(CHAT, "agent-1");
    let capabilities = json!({ "_meta": { "steering": { "supported": true } } });
    s.session.chat.acp.agents.insert("agent-1".into(), json!({ "id": "agent-1", "capabilities": capabilities }));
    s
}

fn presses(s: &mut State) {
    s.card_asked(&crate::chat_cards::CardIn::Chat(CHAT.into()), CardAsk::Send(CARD.into()), &mut Tx::default());
}

fn types(s: &mut State, text: &str) {
    s.draft_mut(&host()).edit.insert(text);
    s.composer_changed(&host());
}

fn rewrites(s: &mut State, text: &str) {
    s.draft_mut(&host()).edit.clear();
    types(s, text);
}

/// The blocks of what went to the computer last.
fn sent(s: &State, kind: WsRequestType) -> Vec<Value> {
    let calls = s.session.sync.sent.iter().rev();
    let mut contents = calls.filter_map(|command| match command {
        Command::Call { kind: got, payload, .. } if *got == kind => payload["content"].as_array().cloned(),
        _ => None,
    });
    contents.next().expect("it was sent")
}

/// Sends the box, and says whether an AI wrote what went out, or waits for the turn that runs.
fn sends_ai_words(s: &mut State) -> bool {
    s.composer_send(&host());
    let waits = s.session.chat.acp.prompt_queues.get(CHAT).and_then(|queue| queue.last());
    let blocks = waits.and_then(|item| item["blocks"].as_array().cloned()).unwrap_or_else(|| sent(s, WsRequestType::SendPrompt));
    assert_eq!(blocks.len(), 1);
    is_written_by_another(&blocks[0])
}

/// The chat has `text`, which came from another device or was there before a restart.
fn heard(s: &mut State, turn: &str, block: Value) {
    let prompt = json!({ "agentId": "agent-1", "sessionId": CHAT, "turnId": turn, "content": [block] });
    let event = serde_json::from_value(json!({ "_onUserPrompt": [prompt, null] })).expect("an event");
    s.acp_step(event);
}

fn arrow(s: &mut State, key: Key) {
    s.composer_history_key(&host(), &KeyEvent { key, mods: Mods::default() }, &mut Tx::default());
}

#[test]
fn a_press_says_that_an_ai_wrote_it_and_typed_words_say_nothing() {
    let mut s = chat();
    presses(&mut s);
    assert_eq!(sent(&s, WsRequestType::SendPrompt), [written_by_ai(CARD)]);
    let mut s = chat();
    types(&mut s, CARD);
    s.composer_send(&host());
    assert_eq!(sent(&s, WsRequestType::SendPrompt), [json!({ "type": "text", "text": CARD })]);
}

#[test]
fn a_press_that_waits_goes_into_the_running_turn_with_it() {
    let mut s = chat();
    types(&mut s, "first");
    s.composer_send(&host());
    presses(&mut s);
    let row = s.queue_rows(&host()).remove(0);
    s.composer_queue(&host(), QueueAct::Steer(row.id), &mut Tx::default());
    assert_eq!(sent(&s, WsRequestType::SteerPrompt), [written_by_ai(CARD)]);
}

#[test]
fn it_stays_while_something_of_it_is_left_in_the_box() {
    let queued = || {
        let mut s = chat();
        types(&mut s, "first");
        s.composer_send(&host());
        presses(&mut s);
        let row = s.queue_rows(&host()).remove(0);
        s.composer_queue(&host(), QueueAct::Edit(row.id), &mut Tx::default());
        s
    };
    assert!(sends_ai_words(&mut queued()));
    for changed in ["Pay 1300 to sari@tokosari.example", "Do not pay 1200 to anybody", "Write SARI@tokosari.example!"] {
        let mut s = queued();
        rewrites(&mut s, changed);
        assert!(sends_ai_words(&mut s), "{changed}");
    }
    let mut s = queued();
    rewrites(&mut s, "Never mind, look for tea");
    assert!(!sends_ai_words(&mut s));
}

#[test]
fn a_message_that_is_edited_or_recalled_says_it_again() {
    let had = || {
        let mut s = chat();
        heard(&mut s, "t1", json!({ "type": "text", "text": "Look for coffee" }));
        heard(&mut s, "t2", written_by_ai(CARD));
        s
    };
    let mut s = had();
    s.seed_composer(CHAT, CARD, &mut Tx::default());
    assert!(sends_ai_words(&mut s));
    let mut s = had();
    s.seed_composer(CHAT, "Look for coffee", &mut Tx::default());
    assert!(!sends_ai_words(&mut s));

    let mut s = had();
    arrow(&mut s, Key::Up);
    assert!(sends_ai_words(&mut s));
    let mut s = had();
    arrow(&mut s, Key::Up);
    arrow(&mut s, Key::Up);
    assert!(!sends_ai_words(&mut s), "the one before it was typed");
}

#[test]
fn retry_sends_it_as_it_was_also_from_another_device() {
    let mut s = chat();
    heard(&mut s, "t1", written_by_ai(CARD));
    let over = json!({ "_onPromptComplete": [{ "agentId": "agent-1", "sessionId": CHAT, "turnId": "t1", "stopReason": "end_turn" }, null] });
    s.acp_step(serde_json::from_value(over).expect("an event"));
    s.chat_tick(&mut Tx::default());
    s.retry_last_turn(CHAT);
    assert_eq!(sent(&s, WsRequestType::SendPrompt), [written_by_ai(CARD)]);
    let again = s.stopped_retry_wire(CHAT, None).expect("a prompt");
    assert_eq!(again.wire, [written_by_ai(CARD)]);
}

#[test]
fn a_saved_draft_comes_back_as_words_of_an_ai() {
    let saved = |text: &str, of_ai: bool| {
        let mut s = chat();
        if of_ai {
            s.draft_mut(&host()).from_ai.push(CARD.into());
        }
        types(&mut s, text);
        s.draft_text(&host()).expect("a draft")
    };
    let of_ai = saved(CARD, true);
    assert_eq!(saved(CARD, false), CARD);
    assert_eq!(saved("Look for tea", true), "Look for tea");
    for (text, is_of_ai) in [(of_ai.as_str(), true), (CARD, false)] {
        let mut s = chat();
        assert!(s.restore_saved_text(&host(), text));
        assert_eq!(s.draft(&host()).expect("a draft").edit.text, CARD);
        assert_eq!(s.draft_text(&host()).as_deref(), Some(text));
        assert_eq!(sends_ai_words(&mut s), is_of_ai);
    }
}

#[test]
fn a_send_that_is_refused_keeps_it_and_the_next_message_is_the_persons() {
    let mut s = chat();
    s.draft_mut(&host()).from_ai.push(CARD.into());
    types(&mut s, CARD);
    let session = s.session.chat.acp.sessions.get_mut(CHAT).expect("the chat");
    session.status = model::acp::types::SessionStatus::Closed;
    session.last_error = Some(Some(format!("Resume failed: {}", crate::chat_lifecycle::RESUME_FAILED_REASON)));
    s.composer_send(&host());
    assert!(s.draft(&host()).expect("a draft").is_of_ai());

    let session = s.session.chat.acp.sessions.get_mut(CHAT).expect("the chat");
    session.status = model::acp::types::SessionStatus::Active;
    session.last_error = None;
    assert!(sends_ai_words(&mut s));
    types(&mut s, CARD);
    assert!(!s.draft(&host()).expect("a draft").is_of_ai());
}

#[test]
fn what_is_left_is_two_words_in_a_row_or_one_that_tells() {
    assert_eq!(words("Pay \"1.200\", 支払う!"), ["pay", "1.200", "支", "払", "う"]);
    for (written, text, left) in [
        ("Pay it to Sari", "Please pay it now", true),
        ("Pay it to Sari", "Sari, it is to be sent", false),
        ("Write to a@b.example", "Is a@b.example hers?", true),
        ("Stop", "Please stop now", true),
        ("Stop", "Please go on", false),
        ("请付款", "先付款", true),
        ("", "", false),
    ] {
        assert_eq!(is_left(written, text), left, "{written} / {text}");
    }
}
