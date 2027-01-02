use client::terminal::{Command as TermCommand, Output as TermOutput};
use client::ws::Command;
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::terminal::{WebTerminalEventPayload, WebTerminalRequestType};
use troupe_protocol::ws::{WsError, WsRequestType};
use ui::composer::selector::SelectorAct;

use super::*;
use crate::tests::{present, runtime_with, tap_settled};

const CONFIG: &str = "acp-registry:opencode";
const NOTICE: &str = "chat-error-chat-1";
const SIGN_IN: &str = "The model provider refused access. Sign in again or connect another provider.";

fn catalog() -> Value {
    json!({ "host": { "os": "linux", "arch": "x86_64", "runtimes": {} }, "agents": [
        { "id": "opencode", "name": "OpenCode", "version": "2.7.0", "description": "The open source coding agent", "status": "ready",
          "installed": { "command": "/opt/oc/opencode", "args": ["acp"], "version": "2.7.0" } }
    ]})
}

fn base() -> State {
    let mut s = crate::tests::showing_alpha();
    s.apply(crate::tests::read_reply(8, Value::Null));
    s.apply(crate::tests::read_reply(9, Value::Null));
    s.host_switcher.active_host_id = model::remote_cache::LOCAL_HOST_ID.to_owned();
    s.host_switcher.is_local_supervised = true;
    s
}

fn state() -> State {
    let mut s = base();
    s.agents_loaded(Some(json!([{ "id": CONFIG, "configId": CONFIG, "name": "OpenCode", "command": "/opt/oc/opencode", "args": ["acp"], "env": {} }])));
    s.acp_catalog_fetched(Ok(catalog()));
    let acp = &mut s.session.chat.acp;
    acp.config_to_live_agent.insert(format!("{CONFIG}\0/w/alpha\0project\0p-a"), json!("agent-1"));
    acp.agents.insert("agent-1".into(), json!({ "id": "agent-1",
        "capabilities": { "loadSession": true, "_meta": { "troupe/opencode": { "version": "2.7.0" } } },
        "authMethods": [{ "id": "opencode-login", "name": "Login with opencode", "type": "terminal", "args": ["--login"] }] }));
    acp.agent_status.insert("agent-1".into(), json!("connected"));
    s.install_chat("chat-1", json!({ "agentId": "agent-1", "turnActive": false, "cwd": "/w/alpha", "projectId": "p-a", "agentConfigId": CONFIG }));
    let models = json!({ "currentModelId": "anthropic/sonnet", "availableModels": [
        { "modelId": "anthropic/sonnet", "name": "Anthropic / Claude Sonnet" },
        { "modelId": "openai/gpt", "name": "OpenAI / GPT" },
        { "modelId": "opencode/big-pickle", "name": "OpenCode Zen / Big Pickle" } ] });
    s.session.chat.acp.sessions.get_mut("chat-1").unwrap().rest.insert("models".into(), models);
    s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-1".into(), None));
    s
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..4 {
        let now = rt.state.now + 0.5;
        rt.frame(now);
    }
}

fn edit(rt: &mut Runtime<State>, f: impl FnOnce(&mut State)) {
    rt.update_if(move |s, _| {
        f(s);
        true
    });
    settle(rt);
}

fn on(s: &mut State, name: &str, payload: Value) {
    s.acp_step(serde_json::from_value(json!({ name: [payload, null] })).unwrap());
    s.flush_chat();
}

fn calls(s: &State, kind: WsRequestType) -> Vec<Value> {
    s.session.sync.sent.iter().filter_map(|c| match c {
        Command::Call { kind: k, payload, .. } if *k == kind => Some(payload.clone()),
        _ => None,
    }).collect()
}

fn spawns(s: &State) -> Vec<(u64, Value)> {
    s.session.terms.sent.iter().filter_map(|c| match c {
        TermCommand::Call { call, kind: WebTerminalRequestType::Spawn, payload, .. } => Some((*call, payload.clone())),
        _ => None,
    }).collect()
}

fn toasts(s: &State) -> Vec<String> {
    s.toasts.visible().iter().map(|t| t.title.clone()).collect()
}

fn says(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|t| t.contains(words)))
}

fn send(s: &mut State, words: &str) -> String {
    s.acp_step(Event::SendPrompt("chat-1".into(), words.into()));
    calls(s, WsRequestType::SendPrompt).last().expect("sent")["turnId"].as_str().unwrap().to_owned()
}

fn fail(s: &mut State, turn: &str, message: &str, verdict: Value) {
    let code = if verdict["kind"] == "sign-in" { -32000 } else { -32603 };
    on(s, "_onPromptComplete", json!({ "agentId": "agent-1", "sessionId": "chat-1", "turnId": turn, "stopReason": "error",
        "error": { "message": message, "code": code, "opencode": verdict } }));
    s.prompt_settled("chat-1".into(), turn.into(), Err(WsError { code: "not_implemented".into(), message: message.into(), details: None }));
}

fn failed(s: &mut State, words: &str, message: &str, verdict: Value) {
    let turn = send(s, words);
    fail(s, &turn, message, verdict);
}

fn answered(s: &mut State) {
    let turn = send(s, "Summarize the release notes");
    on(s, "_onMessageChunk", json!({ "agentId": "agent-1", "sessionId": "chat-1", "role": "agent",
        "content": { "type": "text", "text": "The release adds faster search and fixes the export of large files." } }));
    on(s, "_onPromptComplete", json!({ "agentId": "agent-1", "sessionId": "chat-1", "turnId": turn, "stopReason": "end_turn",
        "usage": { "input": 4200, "output": 830, "reasoning": 400, "cacheRead": 18000, "total": 23430 } }));
    s.prompt_settled("chat-1".into(), turn, Ok(Some(json!("end_turn"))));
}

fn open_terminal(s: &mut State) -> Value {
    let (call, payload) = spawns(s).pop().expect("the login terminal spawns");
    s.terminal_output(TermOutput::Reply { call, result: Ok(json!({ "id": "pty-1", "shell": "opencode", "cwd": "/w/alpha", "pid": 7, "cols": 80, "rows": 24, "claim": "c" })) });
    s.login_terminal_tick();
    payload
}

fn exit(s: &mut State, code: i32) {
    s.terminal_output(TermOutput::Event(WebTerminalEventPayload::Exit { terminal_id: "pty-1".into(), exit_code: Some(code), signal: None }));
    s.login_terminal_tick();
}

fn has_terminal_tab(s: &State) -> bool {
    model::workspace::leaves(s.session.workspace.root()).into_iter().flat_map(|l| l.tabs.iter()).any(|t| matches!(t, Tab::Terminal { .. }))
}

fn chat(setup: impl FnOnce(&mut State)) -> Runtime<State> {
    let mut s = state();
    setup(&mut s);
    let mut rt = runtime_with(s, (1280.0, 800.0));
    settle(&mut rt);
    rt
}

fn limit() -> Value {
    json!({ "kind": "limit", "name": "provider.go-limit", "status": 429, "resetsAt": crate::ids::now_ms() + 5_400_000.0 })
}

#[test]
fn sign_in_on_the_notice_moves_the_chat_to_a_new_process() {
    let mut rt = chat(|s| failed(s, "hello", SIGN_IN, json!({ "kind": "sign-in" })));
    assert!(says(&rt, "Sign in to continue."));
    tap_settled(&mut rt, &format!("{NOTICE}-sign-in"));
    edit(&mut rt, |s| {
        let spawn = open_terminal(s);
        assert_eq!(spawn["program"], "/opt/oc/opencode");
        assert_eq!(spawn["args"], json!(["acp", "--login"]));
        assert!(has_terminal_tab(s));
        exit(s, 0);
    });
    let s = &rt.state;
    assert!(!has_terminal_tab(s), "the finished terminal closes");
    assert_eq!(s.session.chat.acp.credential_epoch(CONFIG, "p-a"), 1);
    assert_eq!(calls(s, WsRequestType::KillAgent), [json!({ "agentId": "agent-1" })]);
    assert!(s.session.chat.acp.is_retrying_crashed("chat-1"), "the prompt goes again after the move");
}

#[test]
fn a_cancelled_sign_in_keeps_the_notice() {
    let mut s = state();
    failed(&mut s, "hello", SIGN_IN, json!({ "kind": "sign-in" }));
    s.opencode_sign_in(CONFIG, From::Chat { session: "chat-1".into(), resend: true });
    open_terminal(&mut s);
    exit(&mut s, 130);
    assert!(!s.opencode_signing_in(CONFIG));
    assert!(s.session.chat.acp.opencode_failure("chat-1").is_some());
    assert!(calls(&s, WsRequestType::KillAgent).is_empty());
}

#[test]
fn without_a_terminal_the_notice_says_what_to_run() {
    let mut rt = chat(|s| {
        s.host_switcher.is_local_supervised = false;
        crate::git_gate_tests::read_only(s);
        failed(s, "hello", SIGN_IN, json!({ "kind": "sign-in" }));
    });
    assert!(!present(&rt, &format!("{NOTICE}-sign-in")));
    assert!(says(&rt, "run this on the host computer: /opt/oc/opencode acp --login"));
    tap_settled(&mut rt, &format!("{NOTICE}-retry"));
    assert_eq!(calls(&rt.state, WsRequestType::KillAgent).len(), 1, "Retry moves to a new process");
    let mut s = state();
    s.route = crate::Route::ThreadWindow("chat-1".into());
    s.opencode_sign_in(CONFIG, From::Settings);
    assert!(spawns(&s).is_empty());
    assert_eq!(toasts(&s), ["Cannot open the OpenCode sign-in"]);
}

#[test]
fn a_remote_host_explains_where_the_sign_in_runs() {
    let mut s = state();
    s.host_switcher.is_local_supervised = false;
    s.opencode_sign_in(CONFIG, From::Settings);
    assert_eq!(spawns(&s).len(), 1);
    assert_eq!(toasts(&s), ["Sign-in runs on the host computer"]);
}

#[test]
fn the_same_error_shows_again_after_retry() {
    let mut rt = chat(|s| failed(s, "hello", "Connection reset by peer", json!({ "kind": "failed", "name": "provider.transport" })));
    assert!(says(&rt, "Connection reset by peer"), "OpenCode's own words stay");
    tap_settled(&mut rt, &format!("{NOTICE}-retry"));
    assert!(!present(&rt, NOTICE));
    edit(&mut rt, |s| {
        let turn = calls(s, WsRequestType::SendPrompt).last().unwrap()["turnId"].as_str().unwrap().to_owned();
        fail(s, &turn, "Connection reset by peer", json!({ "kind": "failed", "name": "provider.transport" }));
    });
    assert!(present(&rt, NOTICE));
    tap_settled(&mut rt, &format!("{NOTICE}-dismiss"));
    assert!(!present(&rt, NOTICE));
    edit(&mut rt, |s| failed(s, "again", "Connection reset by peer", json!({ "kind": "failed" })));
    assert!(present(&rt, NOTICE));
}

#[test]
fn a_command_error_is_a_quiet_hint() {
    let rt = chat(|s| failed(s, "/goal resume", "No paused goal to resume.", json!({ "kind": "command" })));
    assert!(says(&rt, "No paused goal to resume."));
    assert!(!present(&rt, &format!("{NOTICE}-retry")) && !present(&rt, &format!("{NOTICE}-details")));
    assert!(present(&rt, &format!("{NOTICE}-dismiss")));
    assert!(toasts(&rt.state).is_empty(), "{:?}", toasts(&rt.state));
}

#[test]
fn a_limit_names_its_reset() {
    let rt = chat(|s| failed(s, "hello", "Weekly limit reached", limit()));
    assert!(says(&rt, "Usage limit reached.") && says(&rt, "Resets at") && says(&rt, "(in 1h 30m)"));
    let rt = chat(|s| failed(s, "hello", "Free usage limit reached.", json!({ "kind": "limit", "name": "provider.free-limit" })));
    assert!(present(&rt, &format!("{NOTICE}-connect")));
}

#[test]
fn a_saved_chat_shows_its_failure_and_tokens() {
    let mut s = state();
    let payload = json!({ "metadata": { "agentId": "agent-1", "agentConfigId": CONFIG, "lastSeq": 4,
        "lastTurnError": { "stopReason": "error", "message": SIGN_IN, "code": -32000, "opencode": { "kind": "sign-in" } } },
        "messages": [
            { "id": "turn:a", "role": "user", "seq": 1, "timestamp": 1, "streaming": false, "blocks": [{ "type": "text", "text": "hi" }] },
            { "id": "snapshot:agent:2", "role": "agent", "seq": 2, "timestamp": 2, "streaming": false, "blocks": [{ "type": "text", "text": "yo" }],
              "turnUsage": { "input": 1000, "output": 100, "total": 1100 } } ] });
    s.chat_payload("chat-2".into(), Ok(Some(payload)));
    s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-2".into(), None));
    let mut rt = runtime_with(s, (1280.0, 800.0));
    settle(&mut rt);
    assert!(present(&rt, "chat-error-chat-2-sign-in"));
    assert!(says(&rt, "1.1k tokens"));
}

#[test]
fn a_finished_turn_shows_its_tokens() {
    let rt = chat(answered);
    assert!(says(&rt, "23.4k tokens"));
}

fn picker(s: &mut State) -> Host {
    let host = Host::Chat("chat-1".into());
    s.selector_act_plain(&host, SelectorAct::Open(true));
    host
}

#[test]
fn the_picker_connects_a_provider_and_reloads_the_chat() {
    let mut rt = chat(|s| {
        answered(s);
        picker(s);
    });
    let host = Host::Chat("chat-1".into());
    tap_settled(&mut rt, &format!("{}-connect-provider", host.key()));
    assert!(!rt.state.draft(&host).unwrap().agent_open, "the picker closes");
    edit(&mut rt, |s| {
        open_terminal(s);
        exit(s, 0);
    });
    assert!(rt.state.session.chat.acp.is_reloading("chat-1"));
}

fn sheet() -> Runtime<State> {
    let mut s = state();
    answered(&mut s);
    let mut rt = runtime_with(s, (390.0, 800.0));
    edit(&mut rt, |s| s.open_model_sheet(&Host::Chat("chat-1".into())));
    rt
}

#[test]
fn the_phone_sheet_closes_for_the_terminal() {
    let mut rt = sheet();
    tap_settled(&mut rt, "model-sheet-connect-provider");
    assert_eq!(spawns(&rt.state).len(), 1);
    assert!(!rt.state.overlays.is_open(crate::model_sheet::MODEL_SHEET));
}

#[test]
fn settings_connects_a_provider_without_a_running_agent() {
    let mut s = base();
    s.agents_loaded(Some(json!([])));
    s.acp_catalog_fetched(Ok(catalog()));
    s.open_settings(Some(model::settings::agents::PAGE));
    s.acp_catalog_fetched(Ok(catalog()));
    let mut rt = runtime_with(s, (1280.0, 900.0));
    settle(&mut rt);
    tap_settled(&mut rt, "opencode-connect-opencode");
    assert!(!rt.state.overlays.is_open(crate::settings_view::APP));
    edit(&mut rt, |s| {
        assert_eq!(open_terminal(s)["args"], json!(["acp", "--login"]));
        exit(s, 0);
    });
    assert!(toasts(&rt.state).contains(&"Signed in to OpenCode".to_owned()));
}

/// Not a check: renders the notices to `opencode-*.png` in the temp dir.
/// `cargo test -p troupe-app opencode_errors_png -- --ignored --nocapture`
#[test]
#[ignore]
fn opencode_errors_png() {
    fn save(rt: &mut Runtime<State>, name: &str) {
        settle(rt);
        let key = match name {
            "picker" => "composer-chat-chat-1-selector-panel",
            "sheet" => "model-sheet-selector-panel",
            "settings" => "agents-card",
            _ => "troupe-root",
        };
        let px = rt.capture_subtree_pixels(key).unwrap();
        let (w, h) = px.size();
        let path = std::env::temp_dir().join(format!("opencode-{name}.png"));
        image::save_buffer(&path, &px.rgba(), w, h, image::ColorType::Rgba8).unwrap();
        println!("{}", path.display());
    }
    let cases: [(&str, fn(&mut State)); 5] = [
        ("sign-in", |s| failed(s, "Now list the open bugs", SIGN_IN, json!({ "kind": "sign-in" }))),
        ("by-hand", |s| {
            s.host_switcher.is_local_supervised = false;
            crate::git_gate_tests::read_only(s);
            failed(s, "Now list the open bugs", SIGN_IN, json!({ "kind": "sign-in" }));
        }),
        ("limit", |s| failed(s, "Now list the open bugs", "OpenCode Go 5 hour usage limit reached. Switch to a free model to keep going.", limit())),
        ("hint", |s| failed(s, "/goal resume", "No paused goal to resume.", json!({ "kind": "command" }))),
        ("usage", |_| {}),
    ];
    for (name, setup) in cases {
        for (size, suffix) in [((1100.0, 700.0), ""), ((390.0, 800.0), "-phone")] {
            let mut s = state();
            answered(&mut s);
            setup(&mut s);
            let mut rt = runtime_with(s, size);
            save(&mut rt, &format!("{name}{suffix}"));
        }
    }
    let mut rt = chat(|s| {
        answered(s);
        picker(s);
    });
    save(&mut rt, "picker");
    save(&mut sheet(), "sheet");
    let mut s = state();
    s.open_settings(Some(model::settings::agents::PAGE));
    s.acp_catalog_fetched(Ok(catalog()));
    let mut rt = runtime_with(s, (1100.0, 800.0));
    save(&mut rt, "settings");
}
