//! The cards setting: off until the reader turns it on, and it decides whether a chat's `openui`
//! fence draws as a card.

use client::http::HttpError;
use client::ws::Command;
use rune::Runtime;
use serde_json::json;
use troupe_protocol::ws::WsRequestType;

use super::SETTING;
use crate::State;
use crate::host::{Fetch, Host};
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

fn on(reply: &str) -> Runtime<State> {
    let mut rt = chat(reply);
    rt.update_if(|s, _| {
        s.set_setting(SETTING, json!(true));
        true
    });
    settle(&mut rt);
    settle(&mut rt);
    rt
}

fn prompts(s: &State) -> Vec<String> {
    let calls = s.session.sync.sent.iter().filter_map(|c| match c {
        Command::Call { kind: WsRequestType::SendPrompt, payload, .. } => Some(payload.to_string()),
        _ => None,
    });
    calls.collect()
}

#[test]
fn a_cards_button_sends_the_readers_message_and_asks_before_it_opens_a_link() {
    let mut rt = on("```openui\nroot = Col([Button(\"Go\", @ToAssistant(\"Do the first one\")), Button(\"Site\", @OpenUrl(\"https://example.com/a\"))])\n```\n");
    press(&mut rt, "Go");
    settle(&mut rt);
    let sent = prompts(&rt.state);
    assert!(matches!(sent.as_slice(), [one] if one.contains("Do the first one")), "{sent:?}");
    press(&mut rt, "Site");
    settle(&mut rt);
    assert_eq!(rt.state.session.chat.link_confirm.as_deref(), Some("https://example.com/a"));
}

#[test]
fn a_cards_list_opens_over_the_window_and_a_pick_closes_it() {
    let mut rt = on("```openui\nroot = Col([Text(\"size \" + $size), Select($size, [\"Small\", \"Large\"], \"Size\")])\n$size = \"Small\"\n```\n");
    assert!(!says(&rt, "Large"));
    let at = rt.elements().into_iter().find(|e| e.role == "combobox" && e.label.as_deref() == Some("Size")).expect("the list's button").rect;
    rt.pointer_down(at[0] + at[2] / 2.0, at[1] + at[3] / 2.0);
    rt.pointer_up(at[0] + at[2] / 2.0, at[1] + at[3] / 2.0);
    settle(&mut rt);
    assert!(says(&rt, "Large"), "the list is open");
    press(&mut rt, "Large");
    settle(&mut rt);
    settle(&mut rt);
    assert!(says(&rt, "size Large"));
    assert!(rt.state.session.chat.card_views.values().all(|view| view.over().is_none()));
}

/// Runs the parts of a tick that hand over answers and send what cards wait for.
fn turn(rt: &mut Runtime<State>) {
    for _ in 0..2 {
        rt.update_if(|s, tx| {
            let now = s.now;
            s.pump(now);
            s.card_calls_tick(now, tx);
            true
        });
        settle(rt);
    }
}

/// Answers the call of `statement` that is out.
fn answer(rt: &mut Runtime<State>, statement: &str, result: Result<serde_json::Value, HttpError>) {
    let running = &rt.state.session.chat.card_calls.running;
    let call = running.iter().find(|(_, call)| call.statement == statement).expect("the call is out").1.clone();
    let fetch = Fetch::CardCall { session: Some("chat-1".into()), call: Box::new(call) };
    rt.state.session.host.as_ref().expect("a host").answer((fetch, result));
    turn(rt);
}

fn sent(rt: &Runtime<State>) -> Vec<(String, bool)> {
    let calls = rt.state.session.chat.card_calls.sent.iter();
    calls.map(|body| (body["tool"].as_str().unwrap_or_default().to_owned(), body["approved"] == true)).collect()
}

const TOOLS: &str = "```openui\nitems = Query(\"shop.list\", {}, {rows: []})\nbuy = Mutation(\"shop.buy\", {})\nroot = Col([Text(\"Rows \" + @Count(items.rows)), Button(\"Buy\", Action([@Run(buy), @ToAssistant(\"Bought\")]))])\n```\n";

#[test]
fn a_card_reads_by_itself_and_changes_something_only_once_allowed() {
    let mut rt = chat(TOOLS);
    rt.update_if(|s, _| {
        s.session.host = Some(Host::quiet());
        s.set_setting(SETTING, json!(true));
        true
    });
    settle(&mut rt);
    turn(&mut rt);
    turn(&mut rt);
    assert_eq!(sent(&rt), [("shop.list".to_owned(), false)], "one read, however often the card is drawn");
    answer(&mut rt, "items", Ok(json!({ "result": { "rows": [1, 2] } })));
    assert!(says(&rt, "Rows 2"));

    press(&mut rt, "Buy");
    settle(&mut rt);
    let refused = HttpError::Refused { status: 200, code: "NEEDS_APPROVAL".into(), message: "ask".into() };
    answer(&mut rt, "buy", Err(refused));
    assert!(says(&rt, "Allow buy on shop?") && prompts(&rt.state).is_empty());
    press(&mut rt, "Allow once");
    settle(&mut rt);
    assert_eq!(sent(&rt)[1..], [("shop.buy".to_owned(), false), ("shop.buy".to_owned(), true)]);
    answer(&mut rt, "buy", Ok(json!({ "result": "ok" })));
    assert_eq!(prompts(&rt.state).len(), 1, "the step after it runs once it is done");
}

fn with_tools() -> Runtime<State> {
    let mut rt = chat(TOOLS);
    rt.update_if(|s, _| {
        s.session.host = Some(Host::quiet());
        s.set_setting(SETTING, json!(true));
        true
    });
    settle(&mut rt);
    turn(&mut rt);
    turn(&mut rt);
    rt
}

fn refused(code: &str) -> HttpError {
    HttpError::Refused { status: 200, code: code.into(), message: "why".into() }
}

#[test]
fn a_new_link_reads_again_and_never_repeats_a_change() {
    let mut rt = with_tools();
    press(&mut rt, "Buy");
    settle(&mut rt);
    assert_eq!(rt.state.session.chat.card_calls.running.len(), 2);
    rt.update_if(|s, tx| {
        s.card_calls_link_replaced();
        s.card_calls_tick(s.now + 1.0, tx);
        true
    });
    settle(&mut rt);
    let tools: Vec<String> = sent(&rt).into_iter().map(|(tool, _)| tool).collect();
    assert_eq!(tools, ["shop.list", "shop.buy", "shop.list"]);
    assert!(rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|t| t.contains("it may have run"))));
}

#[test]
fn a_change_whose_answer_is_too_large_still_counts_as_done() {
    let mut rt = with_tools();
    press(&mut rt, "Buy");
    settle(&mut rt);
    answer(&mut rt, "buy", Err(refused("MCP_RESULT_TOO_LARGE")));
    assert_eq!(prompts(&rt.state).len(), 1, "the step after it runs");
}

#[test]
fn a_call_names_its_chat_and_none_goes_out_once_cards_are_off() {
    let mut rt = with_tools();
    assert_eq!(rt.state.session.chat.card_calls.sent[0]["chatId"], "chat-1");
    let (session, call) = rt.state.session.chat.card_calls.running.pop().expect("the read is out");
    rt.update_if(|s, tx| {
        crate::card_calls::want(&s.session.chat.card_calls.wanted, session.as_deref(), &[call], None);
        s.set_setting(SETTING, json!(false));
        s.card_calls_tick(s.now + 1.0, tx);
        true
    });
    assert_eq!(sent(&rt).len(), 1);
}
