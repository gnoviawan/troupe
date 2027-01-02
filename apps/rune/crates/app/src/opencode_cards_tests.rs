//! OpenCode's approval and question cards and its tool rows in a whole chat, in the shapes the
//! host's adapter sends.

use client::ws::{Command, Output};
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;

use crate::State;
use crate::chat_docks_tests::ask;
use crate::tests::{present, tap_settled};

const META: &str = model::acp::opencode::TOOL_META;

fn chat_at(size: (f32, f32)) -> Runtime<State> {
    let mut s = crate::tests::showing_alpha();
    s.apply(Output::Reply { call: 8, result: Ok(None) });
    s.apply(Output::Reply { call: 9, result: Ok(None) });
    let mut rt = Runtime::new(s, crate::view, size, rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update_if(|s, _| {
        s.session.host = Some(crate::host::Host::quiet());
        s.install_new_chat("chat-1", "agent-1");
        s.session.chat.loaded.insert("chat-1".into());
        s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-1".into(), None));
        true
    });
    ask(&mut rt, json!({ "_onUserPrompt": [{ "agentId": "agent-1", "sessionId": "chat-1", "turnId": "t1", "content": [{ "type": "text", "text": "Fix the retry limit" }] }, 2] }));
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..4 {
        let now = rt.state.now + 0.5;
        rt.frame(now);
    }
}

fn says(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().into_iter().filter(|e| !e.exiting).any(|e| e.text.as_deref().is_some_and(|t| t.contains(words)))
}

fn sent(rt: &Runtime<State>, want: WsRequestType) -> Vec<Value> {
    rt.state.session.sync.sent.iter().filter_map(|c| match c {
        Command::Call { kind, payload, .. } if *kind == want => Some(payload.clone()),
        _ => None,
    }).collect()
}

fn request(call: Value) -> Value {
    json!({ "_onPermissionRequest": [{ "agentId": "agent-1", "sessionId": "chat-1", "requestId": "perm-1", "toolCall": call, "options": [
        { "optionId": "once", "kind": "allow_once", "name": "Allow once" },
        { "optionId": "always", "kind": "allow_always", "name": "Always allow" },
        { "optionId": "reject", "kind": "reject_once", "name": "Reject" } ] }, 9] })
}

fn edit() -> Value {
    let path = "/w/src/retry.rs";
    json!({ "toolCallId": "e", "title": "src/retry.rs", "kind": "edit", "status": "pending",
        "locations": [{ "path": path, "line": 4200 }],
        "rawInput": { "path": "src/retry.rs", "oldString": "3", "newString": "5" },
        "content": [{ "type": "diff", "path": path,
            "oldText": "fn limit() -> u32 {\n    3\n}\n", "newText": "fn limit() -> u32 {\n    5\n}\n" }],
        "_meta": { META: { "name": "edit", "verb": "edit", "subject": "src/retry.rs", "stops": true, "always": "Always allow editing all files" } } })
}

fn script() -> Value {
    json!({ "toolCallId": "x", "title": "execute", "status": "pending",
        "rawInput": { "code": "const res = await fetch(\"https://api.example.com/limits\");\nreturn await res.json();" },
        "_meta": { META: { "name": "execute", "verb": "run a script that uses", "subject": "fetch", "stops": false, "always": "Always allow this action" } } })
}

fn form(message: &str, fields: Value) -> Value {
    json!({ "_onElicitationRequest": [{ "agentId": "agent-1", "sessionId": "chat-1", "requestId": "el-1", "mode": "form", "message": message, "fields": fields, "allowOther": false }] })
}

fn question() -> Value {
    form("Questions", json!([
        { "name": "troupe_oc_q000", "kind": "enum", "required": false, "title": "Limit", "description": "How many retries?",
          "options": [{ "value": "3", "label": "3", "description": "Keep the default" }, { "value": "5", "label": "5", "description": "For slow networks" }] },
        { "name": "troupe_oc_q000_custom", "kind": "string", "required": false, "title": "Limit (other)", "options": [] }]))
}

fn search() -> Value {
    form("Web Search", json!([{ "name": "troupe_oc_s000", "kind": "enum", "required": true, "title": "Web search",
        "description": "Allow OpenCode to search the web for up-to-date information?",
        "options": [{ "value": "allow", "label": "Allow search via Exa, Tavily", "description": "" }, { "value": "disable", "label": "Disable web search", "description": "" }] }]))
}

#[test]
fn an_edit_approval_shows_the_change_and_the_scope() {
    let mut rt = chat_at((1280.0, 800.0));
    ask(&mut rt, request(edit()));
    settle(&mut rt);
    assert!(present(&rt, "permission-diff-0"));
    for words in ["permission to edit", "src/retry.rs", "4201", "Always allow editing all files", "Reject and stop", "Reject stops the agent."] {
        assert!(says(&rt, words), "{words}");
    }
    tap_settled(&mut rt, "permission-option-reject");
    assert_eq!(sent(&rt, WsRequestType::RespondPermission), [json!({ "agentId": "agent-1", "requestId": "perm-1", "optionId": "reject" })]);
}

#[test]
fn a_script_approval_shows_the_script() {
    let mut rt = chat_at((1280.0, 800.0));
    ask(&mut rt, request(script()));
    settle(&mut rt);
    assert!(says(&rt, "return await res.json();"));
    assert!(!says(&rt, "Reject and stop"));
}

#[test]
fn the_answers_fit_a_phone() {
    let mut rt = chat_at((390.0, 844.0));
    ask(&mut rt, request(edit()));
    settle(&mut rt);
    for id in ["once", "always", "reject"] {
        let r = rt.presented(&format!("permission-option-{id}")).expect("drawn").0;
        assert!(r[0] >= 0.0 && r[0] + r[2] <= 390.5 && r[3] < 80.0, "{id} {r:?}");
    }
    let mut rt = chat_at((390.0, 844.0));
    ask(&mut rt, question());
    settle(&mut rt);
    for key in ["elicitation-q-cancel", "elicitation-q-skip", "elicitation-q-primary"] {
        let r = rt.presented(key).expect("drawn").0;
        assert!(r[0] >= 0.0 && r[0] + r[2] <= 390.5, "{key} {r:?}");
    }
}

#[test]
fn escape_folds_a_question_and_dismiss_stops() {
    let mut rt = chat_at((1280.0, 800.0));
    ask(&mut rt, question());
    settle(&mut rt);
    assert!(says(&rt, "Dismiss and stop") && says(&rt, "esc hide"));
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    settle(&mut rt);
    assert!(sent(&rt, WsRequestType::RespondElicitation).is_empty());
    tap_settled(&mut rt, "elicitation-q-resume");
    tap_settled(&mut rt, "elicitation-q-cancel");
    assert_eq!(sent(&rt, WsRequestType::RespondElicitation), [json!({ "agentId": "agent-1", "requestId": "el-1", "action": "cancel", "content": null })]);
}

#[test]
fn the_web_search_form_needs_an_answer() {
    let mut rt = chat_at((1280.0, 800.0));
    ask(&mut rt, search());
    settle(&mut rt);
    assert!(says(&rt, "Allow search via Exa, Tavily") && !says(&rt, "Dismiss and stop"));
    assert!(!present(&rt, "elicitation-q-skip"));
    tap_settled(&mut rt, "elicitation-option-troupe_oc_s000-0");
    tap_settled(&mut rt, "elicitation-q-primary");
    assert_eq!(sent(&rt, WsRequestType::RespondElicitation)[0]["content"], json!({ "troupe_oc_s000": "allow" }));
}

#[test]
fn a_plain_form_has_one_way_out() {
    let mut rt = chat_at((1280.0, 800.0));
    ask(&mut rt, form("Questions", json!([{ "name": "troupe_oc_q000", "kind": "integer", "required": false, "title": "Runs", "options": [] }])));
    settle(&mut rt);
    assert!(says(&rt, "Dismiss and stop") && !present(&rt, "elicitation-decline-el-1"));
}

fn words(text: &str) -> Value {
    json!([{ "type": "content", "content": { "type": "text", "text": text } }])
}

fn rows(rt: &mut Runtime<State>) {
    let calls = [
        json!({ "toolCallId": "a", "title": "mcp__troupe__ask_user", "status": "completed", "content": words("null"),
            "rawInput": { "question": "How many retries?" }, "rawOutput": { "result": { "answers": ["5"], "cancelled": false } },
            "_meta": { META: { "name": "execute", "script": "x" } } }),
        json!({ "toolCallId": "b", "title": "cargo test", "kind": "execute", "status": "failed", "content": words("Exit code: 101"),
            "rawInput": { "command": "cargo test" }, "_meta": { META: { "name": "shell", "exit": 101 } } }),
        json!({ "toolCallId": "c", "title": "Used skill Rust", "status": "completed", "content": words("..."),
            "_meta": { META: { "name": "skill", "label": { "now": "Using skill", "done": "Used skill", "subject": "Rust", "icon": "skill" } } } }),
        json!({ "toolCallId": "d", "title": "Ran troupe.plan, fetch", "status": "failed", "content": words("Error: timeout"),
            "_meta": { META: { "name": "execute", "script": "await tools.troupe.plan({ todos: [] });\nawait fetch(url);",
                "calls": [{ "tool": "troupe.plan", "status": "completed" }, { "tool": "fetch", "status": "error" }],
                "label": { "now": "Running", "done": "Ran", "subject": "troupe.plan, fetch", "icon": "execute" } } } }),
    ];
    for (n, call) in calls.into_iter().enumerate() {
        ask(rt, json!({ "_onToolCall": [{ "agentId": "agent-1", "sessionId": "chat-1", "toolCall": call }, 3 + n] }));
    }
    settle(rt);
    if present(rt, "run-a-toggle") && !present(rt, "tool-d-toggle") {
        tap_settled(rt, "run-a-toggle");
        settle(rt);
    }
    tap_settled(rt, "tool-d-toggle");
    settle(rt);
}

#[test]
fn tool_rows_say_what_ran() {
    let mut rt = chat_at((1280.0, 1000.0));
    rows(&mut rt);
    for words in ["Asked How many retries?", "Answered 5", "exit 101", "Used skill Rust", "fetch \u{b7} failed", "await fetch(url);"] {
        assert!(says(&rt, words), "{words}");
    }
}

/// Not a check: renders the cards to `opencode-*.png` in the temp dir.
/// `cargo test -p troupe-app opencode_cards_png -- --ignored --nocapture`
#[test]
#[ignore]
fn opencode_cards_png() {
    fn save(rt: &mut Runtime<State>, name: &str) {
        settle(rt);
        let px = rt.capture_subtree_pixels("troupe-root").unwrap_or_else(|e| panic!("{e:?}"));
        let (w, h) = px.size();
        let path = std::env::temp_dir().join(format!("opencode-{name}.png"));
        image::save_buffer(&path, &px.rgba(), w, h, image::ColorType::Rgba8).unwrap();
        println!("{}", path.display());
    }
    let desk = (1280.0, 800.0);
    let phone = (390.0, 844.0);
    for (size, event, name) in [
        (desk, request(edit()), "edit"),
        (phone, request(edit()), "edit-phone"),
        (desk, request(script()), "script"),
        (desk, question(), "question"),
        (phone, question(), "question-phone"),
        (desk, search(), "search"),
    ] {
        let mut rt = chat_at(size);
        ask(&mut rt, event);
        save(&mut rt, name);
    }
    let mut rt = chat_at((1280.0, 1000.0));
    rows(&mut rt);
    save(&mut rt, "rows");
}
