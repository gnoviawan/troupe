use client::ws::{Command, Output};
use model::acp::Event;
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;

use crate::State;
use crate::tests::{present, tap};

fn chat_at(size: (f32, f32)) -> Runtime<State> {
    let mut s = crate::tests::showing_alpha();
    s.apply(Output::Reply { call: 8, result: Ok(None) });
    s.apply(Output::Reply { call: 9, result: Ok(None) });
    let mut rt = Runtime::new(s, crate::view, size, rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update_if(|s, _| {
        s.install_new_chat("chat-1", "agent-1");
        s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-1".into(), None));
        true
    });
    rt.frame(0.05);
    rt
}

fn ask(rt: &mut Runtime<State>, request: Value) {
    let event = json!({ "_onElicitationRequest": [request] });
    rt.update_if(|s, _| {
        s.acp_step(serde_json::from_value::<Event>(event.clone()).expect("an event"));
        true
    });
    rt.frame(0.1);
    rt.frame(0.15);
}

fn sent(s: &State) -> Vec<Value> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { kind: WsRequestType::RespondElicitation, payload, .. } => Some(payload.clone()),
            _ => None,
        })
        .collect()
}

fn press(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    rt.frame(0.2);
    rt.frame(0.25);
}

fn focused(rt: &mut Runtime<State>) -> Option<String> {
    let mut out = None;
    rt.update(|_, tx| out = tx.focused().map(str::to_owned));
    out
}

/// Claude's `ask_user_question` batch: titled picks, the first with its `_custom` companion.
fn batch() -> Value {
    let options = json!([{ "value": "repo", "label": "Whole repo" }, { "value": "dir", "label": "This folder" }]);
    json!({
        "agentId": "agent-1", "sessionId": "chat-1", "requestId": "el-q", "mode": "form", "message": "A few questions",
        "fields": [
            { "name": "scope", "kind": "enum", "required": false, "title": "Scope", "description": "What should I search?", "options": options },
            { "name": "scope_custom", "kind": "string", "required": false, "options": [] },
            { "name": "depth", "kind": "multi-enum", "required": false, "title": "Depth", "description": "How deep?", "options": [{ "value": "a", "label": "A" }, { "value": "b", "label": "B" }] },
        ],
    })
}

#[test]
fn a_question_batch_is_a_stepper_not_a_flat_form() {
    let mut rt = chat_at((1280.0, 800.0));
    ask(&mut rt, batch());
    assert!(present(&rt, "elicitation-el-q"), "the batch takes the composer's place");
    assert!(present(&rt, "elicitation-option-scope-0"), "the first question shows as numbered rows");
    assert!(present(&rt, "elicitation-other-scope"), "with an Other row for its companion");
    assert!(!present(&rt, "elicitation-field-scope_custom"), "the companion is no bare text box");
    assert!(!present(&rt, "elicitation-option-depth-0"), "one question at a time");
    tap(&mut rt, "elicitation-option-scope-1");
    assert!(present(&rt, "elicitation-option-depth-0"), "a single pick moves to the next question");
    assert!(!present(&rt, "elicitation-other-depth"), "no Other row without a companion or allowOther");
    tap(&mut rt, "elicitation-q-prev");
    rt.update_if(|s, _| {
        s.session.chat.reader.form("el-q").text("scope").text = "src only".into();
        true
    });
    tap(&mut rt, "elicitation-q-next");
    tap(&mut rt, "elicitation-q-skip");
    assert_eq!(
        sent(&rt.state),
        [json!({ "agentId": "agent-1", "requestId": "el-q", "action": "accept", "content": { "scope": "dir", "scope_custom": "src only" } })],
        "Skip on the last step sends the answered questions"
    );
}

#[test]
fn stepper_keys_pick_page_move_and_cancel() {
    let mut rt = chat_at((1280.0, 800.0));
    let mut request = batch();
    request["allowOther"] = json!(true);
    ask(&mut rt, request);
    tap(&mut rt, "elicitation-option-scope-0");
    assert_eq!(rt.state.session.chat.reader.form_of("el-q").map(|f| f.step), Some(1));
    press(&mut rt, Key::Left);
    assert_eq!(rt.state.session.chat.reader.form_of("el-q").map(|f| f.step), Some(0), "Left pages back");
    press(&mut rt, Key::Down);
    assert_eq!(focused(&mut rt).as_deref(), Some("elicitation-option-scope-0"), "Down from outside the rows lands on the first");
    press(&mut rt, Key::Down);
    assert_eq!(focused(&mut rt).as_deref(), Some("elicitation-option-scope-1"), "Down moves to the next row");
    press(&mut rt, Key::Text("3".into()));
    assert_eq!(focused(&mut rt).as_deref(), Some("elicitation-other-scope"), "the digit after the options focuses Other");
    press(&mut rt, Key::Up);
    assert_eq!(focused(&mut rt).as_deref(), Some("elicitation-option-scope-1"), "Up leaves Other");
    press(&mut rt, Key::Right);
    press(&mut rt, Key::Text("2".into()));
    assert_eq!(rt.state.session.chat.reader.form_of("el-q").map(|f| f.picks.get("depth").cloned()), Some(Some(vec!["b".to_owned()])), "a digit picks");
    press(&mut rt, Key::Escape);
    assert_eq!(sent(&rt.state), [json!({ "agentId": "agent-1", "requestId": "el-q", "action": "cancel", "content": null })], "Escape cancels");
}

#[test]
fn a_phone_focuses_the_field_that_fails_and_a_select_lists_only_its_options() {
    let mut rt = chat_at((390.0, 844.0));
    ask(
        &mut rt,
        json!({
            "agentId": "agent-1", "sessionId": "chat-1", "requestId": "el-1", "mode": "form", "message": "Settings",
            "fields": [
                { "name": "branch", "kind": "enum", "required": true, "title": "Branch", "options": [{ "value": "main", "label": "main" }] },
                { "name": "runs", "kind": "integer", "required": true, "title": "Runs", "options": [] },
            ],
        }),
    );
    let label = |rt: &Runtime<State>, key: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).and_then(|e| e.label);
    tap(&mut rt, "elicitation-field-branch-trigger");
    assert_eq!(label(&rt, "option0").as_deref(), Some("main"), "the list holds the options alone, no \"Select\" row to check");
    assert!(!present(&rt, "option1"));
    tap(&mut rt, "option0");
    assert_eq!(rt.state.session.chat.reader.form_of("el-1").and_then(|f| f.picks.get("branch").cloned()), Some(vec!["main".to_owned()]));
    tap(&mut rt, "elicitation-accept-el-1");
    assert!(sent(&rt.state).is_empty());
    assert_eq!(focused(&mut rt).as_deref(), Some("elicitation-field-runs"), "focus moves to the failing field");
    assert!(present(&rt, "elicitation-error-runs"), "with the reason under it");

    tap(&mut rt, "elicitation-field-runs");
    press(&mut rt, Key::Text("4x".into()));
    assert_eq!(rt.state.session.chat.reader.form_of("el-1").map(|f| f.texts["runs"].text.clone()).as_deref(), Some("4"), "a number field keeps only numbers");
    press(&mut rt, Key::Up);
    assert_eq!(rt.state.session.chat.reader.form_of("el-1").map(|f| f.texts["runs"].text.clone()).as_deref(), Some("5"), "Up steps it");
}

/// `2.5` in an integer field: Down snaps it to the step grid (2, as the browser does), so the
/// whole-number check passes and Submit sends it.
#[test]
fn down_snaps_an_off_grid_integer_so_submit_sends_it() {
    let mut rt = chat_at((1280.0, 800.0));
    ask(
        &mut rt,
        json!({
            "agentId": "agent-1", "sessionId": "chat-1", "requestId": "el-2", "mode": "form", "message": "Settings",
            "fields": [{ "name": "runs", "kind": "integer", "required": true, "title": "Runs", "options": [] }],
        }),
    );
    tap(&mut rt, "elicitation-field-runs");
    press(&mut rt, Key::Text("2.5".into()));
    press(&mut rt, Key::Down);
    assert_eq!(rt.state.session.chat.reader.form_of("el-2").map(|f| f.texts["runs"].text.clone()).as_deref(), Some("2"), "Down snaps 2.5 to 2");
    tap(&mut rt, "elicitation-accept-el-2");
    assert_eq!(
        sent(&rt.state),
        [json!({ "agentId": "agent-1", "requestId": "el-2", "action": "accept", "content": { "runs": 2 } })],
        "the snapped whole number submits"
    );
}

#[test]
fn the_question_batch_minimises_to_a_bar_with_its_step_and_resumes() {
    let mut rt = chat_at((1280.0, 800.0));
    ask(&mut rt, batch());
    tap(&mut rt, "elicitation-q-next");
    assert_eq!(rt.state.session.chat.reader.form_of("el-q").map(|f| f.step), Some(1));
    tap(&mut rt, "elicitation-q-minimize");
    assert!(present(&rt, "question-minimized"), "the batch folds to its bar");
    assert!(!present(&rt, "elicitation-option-depth-0"));
    assert!(texts(&rt).iter().any(|t| t == "2 / 2"), "the bar shows the step");
    assert_eq!(focused(&mut rt).as_deref(), Some("elicitation-q-resume"));
    press(&mut rt, Key::Left);
    assert_eq!(rt.state.session.chat.reader.form_of("el-q").map(|f| f.step), Some(1), "a minimised batch takes no paging key");
    tap(&mut rt, "elicitation-q-resume");
    assert!(present(&rt, "elicitation-option-depth-0"), "Resume brings the same question back");
    assert_eq!(rt.state.session.chat.reader.form_of("el-q").map(|f| f.step), Some(1));
    press(&mut rt, Key::Escape);
    assert_eq!(sent(&rt.state).len(), 1, "Escape still cancels");
}

fn texts(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect()
}

/// The card's footer says "esc close": it takes focus as it appears, in the empty composer's
/// place, so its keys work before any click (S12 of the December 2026 UI audit).
#[test]
fn a_question_card_takes_focus_as_it_appears_so_its_keys_work_at_once() {
    let mut rt = chat_at((1280.0, 800.0));
    // The field stays disabled until a host is set. A quiet host starts no socket thread.
    rt.update_if(|s, _| {
        s.session.host = Some(crate::host::Host::quiet());
        true
    });
    rt.frame(0.06);
    tap(&mut rt, "composer-chat-chat-1-field");
    assert_eq!(focused(&mut rt).as_deref(), Some("composer-chat-chat-1-field"), "the empty composer has focus");
    ask(&mut rt, batch());
    assert_eq!(focused(&mut rt).as_deref(), Some("elicitation-option-scope-0"), "the first option takes focus");
    press(&mut rt, Key::Down);
    assert_eq!(focused(&mut rt).as_deref(), Some("elicitation-option-scope-1"), "arrows move at once");
    press(&mut rt, Key::Escape);
    assert_eq!(sent(&rt.state), [json!({ "agentId": "agent-1", "requestId": "el-q", "action": "cancel", "content": null })], "Escape closes it at once");
}

/// Focus the user holds outside the chat (here the rail's Search; a terminal, another pane or
/// a side panel alike) stays: the card takes focus only from inside its own pane.
#[test]
fn a_question_card_leaves_focus_outside_the_chat_alone() {
    let mut rt = chat_at((1280.0, 800.0));
    rt.update(|_, tx| tx.focus("rail-search".to_owned(), false));
    rt.frame(0.08);
    rt.frame(0.09);
    assert_eq!(focused(&mut rt).as_deref(), Some("rail-search"));
    ask(&mut rt, batch());
    assert_eq!(focused(&mut rt).as_deref(), Some("rail-search"));
    // It mounts once: frames after it appeared take nothing either.
    for n in 0..5 {
        rt.frame(0.3 + f64::from(n) * 0.05);
    }
    assert_eq!(focused(&mut rt).as_deref(), Some("rail-search"));
}
