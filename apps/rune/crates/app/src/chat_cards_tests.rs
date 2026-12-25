//! The cards setting: off until the reader turns it on, and it decides whether a chat's `openui`
//! fence draws as a card.

use rune::Runtime;
use serde_json::json;

use super::SETTING;
use crate::State;
use crate::composer_accounts_tests::{claude_chat, settle};
use crate::tests::{present, runtime_at, tap};

const REPLY: &str = "```openui\nroot = Tabs([TabItem(\"a\", \"First\", [TextContent(\"Alpha\")]), TabItem(\"b\", \"Second\", [TextContent(\"Beta\")])])\n```\n";

fn says(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().into_iter().any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

fn press(rt: &mut Runtime<State>, words: &str) {
    let found = rt.elements().into_iter().find(|e| !e.exiting && e.text.as_deref() == Some(words));
    let [x, y, w, h] = found.unwrap_or_else(|| panic!("{words} drawn")).rect;
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
}

fn chat(reply: &str) -> Runtime<State> {
    let mut rt = claude_chat();
    rt.update_if(|s, _| {
        let message = json!({ "id": "m1", "role": "agent", "blocks": [{ "type": "text", "text": reply }], "streaming": false, "timestamp": 1.0 });
        s.session.chat.acp.messages.entry("chat-1".into()).or_default().push(serde_json::from_value(message).expect("a message"));
        true
    });
    settle(&mut rt);
    settle(&mut rt);
    rt
}

#[test]
fn a_reply_is_code_until_the_setting_is_on_and_a_card_keeps_its_tab() {
    let mut rt = chat(REPLY);
    assert!(!says(&rt, "Alpha"), "off by default: the fence is code");
    rt.update_if(|s, _| {
        s.set_setting(SETTING, json!(true));
        true
    });
    settle(&mut rt);
    settle(&mut rt);
    assert!(says(&rt, "Alpha") && !says(&rt, "Beta"), "the card shows its first tab");
    tap(&mut rt, "md-m1-seg0-0-tab/1");
    settle(&mut rt);
    settle(&mut rt);
    assert!(says(&rt, "Beta") && !says(&rt, "Alpha"), "a cached row follows the pick");
    assert_eq!(rt.state.session.chat.card_views.len(), 1);
}

#[test]
fn a_cards_button_changes_a_reply_already_drawn() {
    let mut rt = chat("```openui\nroot = Col([Text(\"count \" + $n), Button(\"More\", @Set($n, $n + 1))])\n$n = 1\n```\n");
    rt.update_if(|s, _| {
        s.set_setting(SETTING, json!(true));
        true
    });
    settle(&mut rt);
    settle(&mut rt);
    assert!(says(&rt, "count 1"));
    for _ in 0..2 {
        press(&mut rt, "More");
        settle(&mut rt);
    }
    settle(&mut rt);
    assert!(says(&rt, "count 3"));
}

#[test]
fn the_experimental_page_turns_cards_on_and_off() {
    let mut rt = runtime_at((1280.0, 800.0));
    rt.update_if(|s, _| {
        s.open_settings(Some("experimental"));
        true
    });
    settle(&mut rt);
    assert!(present(&rt, "openui-cards-switch"));
    assert!(!rt.state.settings.bool(SETTING), "off by default");
    tap(&mut rt, "openui-cards-switch");
    settle(&mut rt);
    assert!(rt.state.settings.bool(SETTING));
    tap(&mut rt, "openui-cards-switch");
    settle(&mut rt);
    assert!(!rt.state.settings.bool(SETTING));
}
