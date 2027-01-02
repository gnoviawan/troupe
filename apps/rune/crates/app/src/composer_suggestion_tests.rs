use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::json;
use troupe_protocol::ws::{WsEvent, WsEventType, WsRequestType};

use crate::State;
use crate::composer::Host;

const FIELD: &str = "composer-chat-chat-1-field";
const HINT: &str = "composer-chat-chat-1-suggestion";
const USE: &str = "composer-chat-chat-1-suggestion-use";

fn host() -> Host {
    Host::Chat("chat-1".into())
}

/// A chat tab showing chat-1 on agent-1, at `size` (a phone below 768 points).
fn chat_at(size: (f32, f32)) -> Runtime<State> {
    let mut s = crate::tests::showing_alpha();
    s.apply(client::ws::Output::Reply { call: 8, result: Ok(None) });
    s.apply(client::ws::Output::Reply { call: 9, result: Ok(None) });
    let mut rt = Runtime::new(s, crate::view, size, rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update_if(|s, _| {
        if s.session.host.is_none() {
            s.session.host = Some(crate::host::Host::quiet());
        }
        s.install_new_chat("chat-1", "agent-1");
        s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-1".into(), None));
        true
    });
    rt.frame(0.05);
    rt
}

fn suggest(rt: &mut Runtime<State>, agent: &str, texts: &[&str]) {
    let payload = json!({
        "agentId": agent,
        "sessionId": "chat-1",
        "suggestions": texts.iter().map(|t| json!({ "text": t })).collect::<Vec<_>>()
    });
    rt.update_if(move |s, _| {
        s.chat_event(WsEvent { sid: Some("chat-1".into()), seq: 0, kind: WsEventType::PromptSuggestions, payload: payload.clone() });
        true
    });
    rt.frame(0.1);
}

fn press(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    rt.frame(0.2);
}

fn shown(rt: &Runtime<State>, key: &str) -> bool {
    rt.elements().into_iter().any(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn draft(rt: &Runtime<State>) -> String {
    rt.state.draft(&host()).map(|d| d.edit.text.clone()).unwrap_or_default()
}

fn prompts(s: &State) -> usize {
    s.session.sync
        .sent
        .iter()
        .filter(|c| matches!(c, client::ws::Command::Call { kind: WsRequestType::SendPrompt, .. }))
        .count()
}

#[test]
fn the_empty_composer_offers_the_suggestion_and_tab_fills_it_without_sending() {
    let mut rt = chat_at((1280.0, 800.0));
    assert!(!shown(&rt, HINT), "nothing before the agent predicts");
    suggest(&mut rt, "agent-1", &["  ", "Run the tests"]);
    assert_eq!(rt.state.offered_suggestion(&host()), Some("Run the tests"));
    assert!(shown(&rt, HINT), "the suggestion and its Tab key show");
    // `[suggestion …] [Tab]` on the field's own first line, not a caption row above it.
    let at = |key: &str| rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).map(|e| e.rect).unwrap();
    let (hint, field) = (at(HINT), at(FIELD));
    assert!(hint[1] >= field[1] - 0.5 && hint[1] < field[1] + field[3], "hint {hint:?} on the field {field:?}");

    crate::tests::tap(&mut rt, FIELD);
    let sent = prompts(&rt.state);
    press(&mut rt, Key::Tab);
    assert_eq!(draft(&rt), "Run the tests", "Tab fills the field");
    assert!(rt.state.draft(&host()).is_some_and(|draft| draft.is_of_ai()), "and the agent wrote it");
    assert_eq!(prompts(&rt.state), sent, "and sends nothing");
    assert!(!shown(&rt, HINT));
    assert!(rt.state.session.composer.suggestions.is_empty(), "a used suggestion is gone");
}

#[test]
fn escape_or_typing_dismisses_it() {
    let mut rt = chat_at((1280.0, 800.0));
    suggest(&mut rt, "agent-1", &["Run the tests"]);
    crate::tests::tap(&mut rt, FIELD);
    press(&mut rt, Key::Escape);
    assert!(!shown(&rt, HINT));
    assert_eq!(draft(&rt), "");
    assert!(rt.state.session.composer.suggestions.is_empty());

    suggest(&mut rt, "agent-1", &["Run the tests"]);
    assert!(shown(&rt, HINT));
    press(&mut rt, Key::Text("x".into()));
    assert_eq!(draft(&rt), "x");
    assert!(rt.state.session.composer.suggestions.is_empty(), "typing drops it");
    press(&mut rt, Key::Backspace);
    assert!(!shown(&rt, HINT), "clearing the field does not bring it back");
}

#[test]
fn without_a_suggestion_tab_and_escape_do_nothing_new() {
    let mut rt = chat_at((1280.0, 800.0));
    crate::tests::tap(&mut rt, FIELD);
    press(&mut rt, Key::Tab);
    assert_eq!(draft(&rt), "");
    assert!(rt.state.session.composer.suggestions.is_empty());
}

#[test]
fn an_empty_list_withdraws_and_another_agents_list_is_ignored() {
    let mut rt = chat_at((1280.0, 800.0));
    suggest(&mut rt, "agent-2", &["Not mine"]);
    assert!(!shown(&rt, HINT));
    suggest(&mut rt, "agent-1", &["Run the tests"]);
    assert!(shown(&rt, HINT));
    suggest(&mut rt, "agent-1", &[]);
    assert!(!shown(&rt, HINT));
}

#[test]
fn a_sent_prompt_makes_the_held_suggestion_stale() {
    let mut rt = chat_at((1280.0, 800.0));
    suggest(&mut rt, "agent-1", &["Run the tests"]);
    rt.update_if(|s, _| {
        s.draft_mut(&host()).edit.insert("something else");
        s.composer_send(&host());
        true
    });
    rt.frame(0.1);
    assert!(rt.state.chat_busy("chat-1"));
    assert_eq!(rt.state.offered_suggestion(&host()), None, "nothing while the turn runs");
    assert!(!shown(&rt, HINT));
}

#[test]
fn leaving_the_chat_drops_the_suggestion_it_offered() {
    use model::workspace::Event;
    let mut rt = chat_at((1280.0, 800.0));
    suggest(&mut rt, "agent-1", &["Run the tests"]);
    assert!(shown(&rt, HINT));
    let (pane, chat_tab) = {
        let tree = rt.state.session.workspace.tree();
        let pane = tree.active_pane_id.clone();
        let leaf = model::workspace::leaves(rt.state.session.workspace.root()).into_iter().find(|l| l.id == pane).unwrap();
        (pane, leaf.active_tab_id.clone().unwrap())
    };
    // Another tab takes the pane: chat-1 is no longer drawn.
    rt.update_if(|s, _| {
        s.session.workspace.step(Event::AddTerminalTab("term-1".into(), None));
        true
    });
    rt.frame(0.3);
    // The app's poll runs the per-frame ticks (a bare `Runtime` runs none).
    rt.update_if(|s, tx| crate::poll(s, 0.35, tx));
    rt.frame(0.4);
    assert!(!shown(&rt, FIELD), "chat-1 is out of sight");
    assert!(rt.state.session.composer.suggestions.is_empty(), "leaving drops the offer");

    rt.update_if(move |s, _| {
        s.session.workspace.step(Event::SetActiveTab(pane.clone(), chat_tab.clone()));
        true
    });
    rt.frame(0.5);
    assert!(shown(&rt, FIELD), "back on chat-1");
    assert!(!shown(&rt, HINT), "coming back does not offer it again");
}

#[test]
fn a_suggestion_hidden_by_history_is_still_dropped_when_the_chat_is_left() {
    use model::workspace::Event;
    let mut rt = chat_at((1280.0, 800.0));
    suggest(&mut rt, "agent-1", &["Run the tests"]);
    assert!(shown(&rt, HINT));
    // A recalled history prompt hides it: the frame no longer draws it.
    rt.state.note_suggestion_drawn(&host(), false);
    rt.update_if(|s, _| {
        s.session.workspace.step(Event::AddTerminalTab("term-1".into(), None));
        true
    });
    rt.frame(0.3);
    rt.update_if(|s, tx| crate::poll(s, 0.35, tx));
    assert!(rt.state.session.composer.suggestions.is_empty(), "seen before history hid it, so leaving drops it");
}

#[test]
fn a_suggestion_for_a_chat_out_of_sight_waits_for_it() {
    use model::workspace::Event;
    let mut rt = chat_at((1280.0, 800.0));
    rt.update_if(|s, _| {
        s.session.workspace.step(Event::AddTerminalTab("term-1".into(), None));
        true
    });
    rt.frame(0.1);
    suggest(&mut rt, "agent-1", &["Run the tests"]);
    rt.frame(0.3);
    rt.update_if(|s, tx| crate::poll(s, 0.35, tx));
    assert_eq!(rt.state.session.composer.suggestions.len(), 1, "not seen yet, so not left");
}

#[test]
fn the_phone_caption_is_a_button_that_fills_the_field() {
    let mut rt = chat_at((390.0, 844.0));
    suggest(&mut rt, "agent-1", &["Run the tests"]);
    assert!(shown(&rt, HINT));
    // `[suggestion …] [Use]`: the button sits on the field's line, after the text.
    let button = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(USE)).expect("the Use button");
    assert!(button.focusable, "the button is in the keyboard focus order");
    let sent = prompts(&rt.state);
    crate::tests::tap(&mut rt, USE);
    rt.frame(0.2);
    assert_eq!(draft(&rt), "Run the tests");
    assert_eq!(prompts(&rt.state), sent, "the tap sends nothing");
}

#[test]
fn the_setting_hides_suggestions_and_drops_new_ones() {
    use model::prompt_suggestion::SETTING;
    let mut rt = chat_at((1280.0, 800.0));
    suggest(&mut rt, "agent-1", &["Run the tests"]);
    assert!(shown(&rt, HINT), "on by default");
    // Another device turned them off.
    rt.update_if(|s, _| {
        s.settings.settings.insert(SETTING.into(), json!(false));
        true
    });
    rt.frame(0.3);
    assert!(!shown(&rt, HINT));
    crate::tests::tap(&mut rt, FIELD);
    press(&mut rt, Key::Tab);
    assert_eq!(draft(&rt), "", "Tab takes no hidden suggestion");
    rt.update_if(|s, _| {
        s.session.composer.suggestions.clear();
        true
    });
    suggest(&mut rt, "agent-1", &["Commit this"]);
    assert!(rt.state.session.composer.suggestions.is_empty());
}

#[test]
fn the_preferences_page_turns_suggestions_off_and_on() {
    use model::prompt_suggestion::enabled;
    let mut rt = chat_at((1280.0, 2400.0));
    suggest(&mut rt, "agent-1", &["Run the tests"]);
    rt.update_if(|s, _| {
        s.open_settings(Some("preferences"));
        true
    });
    let settle = |rt: &mut Runtime<State>| {
        for _ in 0..30 {
            rt.frame(0.05);
        }
    };
    settle(&mut rt);
    assert!(shown(&rt, "prompt-suggestions-switch"));
    assert!(enabled(&rt.state.settings), "on by default");
    crate::tests::tap(&mut rt, "prompt-suggestions-switch");
    settle(&mut rt);
    assert!(!enabled(&rt.state.settings));
    assert!(rt.state.session.composer.suggestions.is_empty());
    crate::tests::tap(&mut rt, "prompt-suggestions-switch");
    settle(&mut rt);
    assert!(enabled(&rt.state.settings));
}
