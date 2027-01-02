//! Claude Agent ACP's cards in a whole chat: the plan review over the composer, an MCP tool's
//! arguments, and the transcript rows.

use client::ws::{Command, Output};
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;

use crate::State;
use crate::chat_docks_tests::ask;
use crate::tests::{present, tap_settled};

const DOCK: &str = "permission-dock-chat-1";
const COMPOSER: &str = "composer-chat-chat-1-card";
const IDS: [&str; 4] = ["exit-plan-default", "exit-plan-auto", "exit-plan-bypass", "reject"];
const PLAN: &str = "# Fold the idle composer\n\nThe composer takes too much room while the agent works. See [the notes](https://example.com/docs).\n\n## Steps\n\n1. Track whether the draft is empty in `composer_fold.rs`.\n2. Fold the card to one line after the turn starts.\n3. Open it again on focus or on a drop.\n\n```rust\nfn folded(draft: &Draft) -> bool {\n    draft.is_empty()\n}\n```\n\n| Case | Result |\n| --- | --- |\n| Empty draft | Folds |\n| Typed text | Stays open |\n";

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
    let pdf = json!({ "type": "resource", "resource": { "uri": "attachment:///brief.pdf", "mimeType": "application/pdf", "blob": "JVBERi0xLjcK" } });
    ask(&mut rt, json!({ "_onUserPrompt": [{ "agentId": "agent-1", "sessionId": "chat-1", "turnId": "t1", "content": [{ "type": "text", "text": "Plan the composer fold" }, pdf] }, 2] }));
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..4 {
        let now = rt.state.now + 0.5;
        rt.frame(now);
    }
}

fn words(text: &str) -> Value {
    json!([{ "type": "content", "content": { "type": "text", "text": text } }])
}

fn plan_call(plan: &str) -> Value {
    json!({ "toolCallId": "plan", "title": "Approve Plan", "kind": "switch_mode", "status": "pending", "content": words(plan), "rawInput": { "plan": plan } })
}

fn plan_request(plan: &str) -> Value {
    json!({ "_onPermissionRequest": [{
        "agentId": "agent-1", "sessionId": "chat-1", "requestId": "perm-1", "toolCall": plan_call(plan),
        "options": [
            { "optionId": IDS[0], "name": "Yes, manually approve edits", "kind": "allow_once" },
            { "optionId": IDS[1], "name": "Yes, and use auto mode", "kind": "allow_always" },
            { "optionId": IDS[2], "name": "Yes, and bypass permissions", "kind": "allow_always" },
            { "optionId": IDS[3], "name": "No, keep planning", "kind": "reject_once" },
        ],
    }, 5] })
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.presented(key).unwrap_or_else(|| panic!("{key} is not drawn")).0
}

#[test]
fn the_plan_review_answers_claude_with_the_chosen_option() {
    let mut rt = chat_at((1280.0, 800.0));
    ask(&mut rt, plan_request(PLAN));
    assert!(present(&rt, "plan-review-body"));
    tap_settled(&mut rt, "permission-option-exit-plan-auto");
    let sent: Vec<Value> = rt
        .state
        .session
        .sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { kind: WsRequestType::RespondPermission, payload, .. } => Some(payload.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(sent, [json!({ "agentId": "agent-1", "requestId": "perm-1", "optionId": "exit-plan-auto" })]);
    assert!(!present(&rt, DOCK));
}

#[test]
fn a_link_in_the_plan_asks_before_it_opens() {
    let mut rt = chat_at((1280.0, 800.0));
    ask(&mut rt, plan_request(PLAN));
    tap_settled(&mut rt, "https://example.com/docs");
    assert_eq!(rt.state.session.chat.link_confirm.as_deref(), Some("https://example.com/docs"));
}

#[test]
fn a_long_plan_leaves_its_answers_and_the_composer_on_screen() {
    let long = PLAN.repeat(6);
    for size in [(1280.0, 800.0), (390.0, 844.0), (320.0, 568.0)] {
        let mut rt = chat_at(size);
        ask(&mut rt, plan_request(&long));
        settle(&mut rt);
        let composer = rect(&rt, COMPOSER);
        assert!(composer[1] + composer[3] <= size.1 + 0.5, "composer {composer:?} in {size:?}");
        assert!(rect(&rt, DOCK)[1] >= 0.0);
        for id in IDS {
            let r = rect(&rt, &format!("permission-option-{id}"));
            assert!(r[1] >= 0.0 && r[1] + r[3] <= composer[1] && r[0] + r[2] <= size.0 && r[3] < 80.0, "{id} {r:?} in {size:?}");
        }
    }
}

fn add_call(rt: &mut Runtime<State>, call: Value, seq: u64) {
    ask(rt, json!({ "_onToolCall": [{ "agentId": "agent-1", "sessionId": "chat-1", "toolCall": call }, seq] }));
    settle(rt);
}

fn open_plan_row(rt: &mut Runtime<State>) {
    if present(rt, "run-plan-toggle") && !present(rt, "tool-plan-toggle") {
        tap_settled(rt, "run-plan-toggle");
        settle(rt);
    }
    tap_settled(rt, "tool-plan-toggle");
    settle(rt);
}

#[test]
fn the_plan_row_opens_to_the_plan_with_working_links() {
    let mut rt = chat_at((1280.0, 900.0));
    let mut call = plan_call(PLAN);
    call["status"] = json!("completed");
    call["title"] = json!("Exited Plan Mode");
    add_call(&mut rt, call, 3);
    open_plan_row(&mut rt);
    assert!(present(&rt, "tool-plan-plan"));
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("brief.pdf")), "the PDF's card names it");
    let link = rt.elements().into_iter().filter_map(|e| e.key).find(|k| k.ends_with("https://example.com/docs")).expect("the link");
    tap_settled(&mut rt, &link);
    assert_eq!(rt.state.session.chat.link_confirm.as_deref(), Some("https://example.com/docs"));
}

/// Not a check: renders the cards to `claude-*.png` in the temp dir.
/// `cargo test -p troupe-app claude_cards_png -- --ignored --nocapture`
#[test]
#[ignore]
fn claude_cards_png() {
    fn save(rt: &mut Runtime<State>, key: &str, name: &str) {
        settle(rt);
        let px = rt.capture_subtree_pixels(key).unwrap_or_else(|e| panic!("{key}: {e:?}"));
        let (w, h) = px.size();
        let path = std::env::temp_dir().join(format!("claude-{name}.png"));
        image::save_buffer(&path, &px.rgba(), w, h, image::ColorType::Rgba8).unwrap();
        println!("{}", path.display());
    }
    for (size, name) in [((1280.0, 900.0), "plan"), ((390.0, 844.0), "plan-phone")] {
        let mut rt = chat_at(size);
        ask(&mut rt, plan_request(PLAN));
        save(&mut rt, "troupe-root", name);
    }
    let mut rt = chat_at((1280.0, 800.0));
    ask(&mut rt, json!({ "_onPermissionRequest": [{
        "agentId": "agent-1", "sessionId": "chat-1", "requestId": "perm-1",
        "toolCall": { "toolCallId": "m", "title": "linear: create_issue", "kind": "other", "content": [], "rawInput": { "team": "ENG", "title": "Fold the idle composer", "labels": ["ui", "composer"], "priority": 2 } },
        "options": [{ "optionId": "allow-once", "name": "Yes", "kind": "allow_once" }, { "optionId": "reject", "name": "No", "kind": "reject_once" }],
    }, 5] }));
    save(&mut rt, "troupe-root", "mcp");

    let mut rt = chat_at((1280.0, 1000.0));
    let mut call = plan_call("# Fold the idle composer\n\n1. Track the empty draft.\n2. Fold the card in `composer_fold.rs`.");
    call["status"] = json!("completed");
    call["title"] = json!("Exited Plan Mode");
    add_call(&mut rt, call, 3);
    add_call(&mut rt, json!({ "toolCallId": "e", "kind": "edit", "status": "completed", "title": "Edit fold.rs",
        "content": [{ "type": "diff", "path": "/w/fold.rs", "oldText": "fn folded() -> bool {\n    false\n}", "newText": "fn folded() -> bool {\n    true\n}" }],
        "locations": [{ "path": "/w/fold.rs", "line": 118 }] }), 4);
    open_plan_row(&mut rt);
    rt.update_if(|s, _| {
        let host = crate::composer::Host::Chat("chat-1".into());
        s.draft_mut(&host).attachments.push(ui::composer::Attachment::FileBlob { id: "a".into(), name: "brief.pdf".into(), mime_type: "application/pdf".into(), base64: "A".repeat(400_000) });
        true
    });
    save(&mut rt, "troupe-root", "rows");
}
