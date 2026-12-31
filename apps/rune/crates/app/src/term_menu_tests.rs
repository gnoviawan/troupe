use client::terminal::{Command, Output};
use model::workspace::Tab;
use serde_json::json;
use client::ws::Command as WsCommand;
use troupe_protocol::terminal::WebTerminalRequestType;
use troupe_protocol::ws::WsRequestType;

use super::{AssistKind, AssistStatus, MENU, suggested_commands};
use crate::State;

/// Project `p-a` shown, its workspace and terminal layout read (calls 8 and 9).
fn showing() -> State {
    let mut s = crate::tests::showing_alpha();
    s.apply(client::ws::Output::Reply { call: 8, result: Ok(None) });
    s.apply(client::ws::Output::Reply { call: 9, result: Ok(None) });
    s
}
use crate::term_select::tests::shown;
use crate::tests::present;

#[test]
fn suggested_commands_are_single_line_shell_fences_only() {
    let reply = "Try this:\n```sh\nnpm run build\n```\nor\n```bash\ncd app && ls\n```\n```\nmake\n```\n\
                 ```sh\nrm -rf a\nrm -rf b\n```\n```sh\necho \u{1b}[31m\n```";
    assert_eq!(suggested_commands(reply), ["npm run build", "cd app && ls", "make"]);
    // Insert refuses C1 controls and bidi or zero-width characters, so they are never offered.
    let tainted = "```sh\nls \u{9b}\n```\n```sh\nls\u{202e}\n```\n```sh\nl\u{200b}s\n```\n```sh\nls\n```";
    assert_eq!(suggested_commands(tainted), ["ls"]);
    assert!(suggested_commands("no fences here").is_empty());
}

/// Terminal tab `pty-1`'s session, live in pane `pane`.
fn live(s: &mut State, id: &str, call: u64) {
    let pane = s.session.workspace.tree().active_pane_id.clone();
    s.session.terms.sessions.spawn(call, "p-a", Some(pane));
    s.terminal_output(Output::Reply {
        call,
        result: Ok(json!({ "id": id, "shell": "bash", "cwd": "/a", "pid": 10, "cols": 80, "rows": 24, "claim": "c" })),
    });
}

fn terminal_tabs(s: &State) -> Vec<String> {
    model::workspace::leaves(s.session.workspace.root())
        .into_iter()
        .flat_map(|leaf| leaf.tabs.iter())
        .filter_map(|tab| match tab {
            Tab::Terminal { terminal_id, .. } => Some(terminal_id.clone()),
            _ => None,
        })
        .collect()
}

fn kinds(s: &State) -> Vec<(WebTerminalRequestType, String)> {
    s.session.terms
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { kind, payload, .. } => Some((*kind, payload.get("terminalId").and_then(|v| v.as_str()).unwrap_or("").to_owned())),
            _ => None,
        })
        .collect()
}

#[test]
fn a_secondary_press_opens_the_menu_and_the_ai_rows_need_a_selection() {
    let mut rt = shown(b"Error: EADDRINUSE");
    let (cx, cy) = rt.find("terminal-pty-1").expect("the terminal screen");
    rt.secondary_down(cx, cy);
    rt.secondary_up(cx, cy);
    rt.frame(0.048);
    assert!(rt.state.overlays.is_open(MENU), "the context menu opened");
    assert_eq!(rt.state.session.terms.menu.as_ref().map(|m| m.0.as_str()), Some("pty-1"));
    rt.update_if(|s, _| {
        s.close(MENU);
        s.terminal_assist("pty-1", AssistKind::Explain);
        true
    });
    rt.frame(0.064);
    let status = rt.state.session.terms.assist.as_ref().map(|a| a.status.clone());
    assert_eq!(status, Some(AssistStatus::Error("Select some terminal output first".into())));
    assert!(present(&rt, "terminal-assist-pty-1"), "the card shows over the pane");
    rt.update_if(|s, _| {
        s.session.terms.sessions.sessions.insert("pty-1".into(), pty("/a"));
        s.terminal_select_all("pty-1");
        s.terminal_assist("pty-1", AssistKind::Fix);
        true
    });
    let assist = rt.state.session.terms.assist.clone().expect("open");
    let refused = AssistStatus::Error("Error: Configure and select an ACP agent before using terminal assist".into());
    assert_eq!((assist.kind, assist.status), (AssistKind::Fix, refused));
    assert!(rt.state.toasts.visible().is_empty(), "the refusal is the card's, not the composer's");
    let escape = rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() };
    rt.update_if(move |s, tx| crate::keys::on_key(s, &escape, tx));
    assert!(rt.state.session.terms.assist.is_none(), "Escape closed the card");
}

#[test]
fn a_done_card_offers_its_commands_and_inserts_them_unsent() {
    let mut s = showing();
    live(&mut s, "pty-1", 41);
    s.session.terms.assist = Some(super::Assist {
        terminal: "pty-1".into(),
        kind: AssistKind::Fix,
        status: AssistStatus::Done("Port taken.\n```sh\nkill 4242\n```".into()),
        request: None,
    });
    s.session.terms.sent.clear();
    s.insert_assist_command("pty-1", "kill 4242");
    s.insert_assist_command("pty-1", "ls\u{202e}");
    s.insert_assist_command("pty-1", "ls\u{9b}");
    let writes: Vec<String> = s
        .session.terms
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { kind: WebTerminalRequestType::Write, payload, .. } => payload["data"].as_str().map(str::to_owned),
            _ => None,
        })
        .collect();
    assert_eq!(writes, ["kill 4242"], "no Return, and bidi or C1 text is refused");
}

#[test]
fn restart_puts_a_new_shell_in_the_tab_and_kills_the_old_one() {
    let mut s = showing();
    live(&mut s, "pty-1", 41);
    s.reap_closed_tabs();
    s.session.terms.names.insert("pty-1".into(), "Terminal 1".into());
    s.session.terms.sent.clear();
    s.restart_terminal("pty-1");
    let spawn = s.session.terms.sent.iter().find_map(|c| match c {
        Command::Call { call, kind: WebTerminalRequestType::Spawn, .. } => Some(*call),
        _ => None,
    });
    let call = spawn.expect("a new shell was asked for");
    s.terminal_output(Output::Reply {
        call,
        result: Ok(json!({ "id": "pty-2", "shell": "bash", "cwd": "/a", "pid": 11, "cols": 80, "rows": 24, "claim": "d" })),
    });
    assert_eq!(terminal_tabs(&s), ["pty-2"], "the tab moved to the new PTY");
    assert_eq!(s.session.terms.names.get("pty-2").map(String::as_str), Some("Terminal 1"), "and kept its name");
    s.reap_closed_tabs();
    assert!(kinds(&s).contains(&(WebTerminalRequestType::Kill, "pty-1".into())), "{:?}", kinds(&s));
}

#[test]
fn a_second_restart_waits_and_a_tab_closed_before_its_shell_starts_frees_the_shell() {
    let mut s = showing();
    live(&mut s, "pty-1", 41);
    s.reap_closed_tabs();
    s.session.terms.sent.clear();
    s.restart_terminal("pty-1");
    s.restart_terminal("pty-1");
    let spawns: Vec<u64> = s
        .session.terms
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { call, kind: WebTerminalRequestType::Spawn, .. } => Some(*call),
            _ => None,
        })
        .collect();
    assert_eq!(spawns.len(), 1, "one restart at a time");
    let pane = s.session.workspace.tree().active_pane_id.clone();
    let tab_id = model::workspace::leaves(s.session.workspace.root())
        .into_iter()
        .find(|l| l.id == pane)
        .and_then(|l| l.tabs.first().map(|t| t.id().to_owned()))
        .expect("the terminal tab");
    s.session.workspace.step(model::workspace::Event::CloseTab(pane, tab_id));
    s.reap_closed_tabs();
    s.terminal_output(Output::Reply {
        call: spawns[0],
        result: Ok(json!({ "id": "pty-2", "shell": "bash", "cwd": "/a", "pid": 11, "cols": 80, "rows": 24, "claim": "d" })),
    });
    assert!(terminal_tabs(&s).is_empty(), "no tab comes back");
    assert!(s.session.terms.sessions.get("pty-2").is_none(), "the new shell is not held");
    assert!(kinds(&s).contains(&(WebTerminalRequestType::Kill, "pty-2".into())), "{:?}", kinds(&s));
}

/// Terminal `pty-1`'s session in `cwd`, as a spawn reply leaves it.
fn pty(cwd: &str) -> model::terminal::Session {
    model::terminal::Session {
        id: "pty-1".into(),
        project_id: "p-a".into(),
        shell: "bash".into(),
        cwd: cwd.into(),
        pid: 10,
        cols: 80,
        rows: 24,
        claim: "c".into(),
        status: model::terminal::Status::Live,
        title: String::new(),
        last_exit_code: None,
    }
}

/// The selected `gemini` config, with `agent-1` connected for `/a`.
fn agent_ready(s: &mut State) {
    let acp = &mut s.session.chat.acp;
    acp.agent_configs = vec![json!({ "id": "gemini", "name": "Gemini", "command": "g" }).as_object().cloned().expect("an object")];
    acp.selected_agent_config_id = Some("gemini".into());
    acp.config_to_live_agent.insert("gemini\u{0}/a".into(), json!("agent-1"));
    acp.agent_status.insert("agent-1".into(), json!("connected"));
    acp.agents.insert("agent-1".into(), json!({ "id": "agent-1", "capabilities": {} }));
}

fn ws_calls(s: &State, kind: WsRequestType) -> Vec<(u64, serde_json::Value)> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            WsCommand::Call { call, kind: k, payload, .. } if *k == kind => Some((*call, payload.clone())),
            _ => None,
        })
        .collect()
}

fn reply(s: &mut State, call: u64, value: serde_json::Value) {
    s.apply(client::ws::Output::Reply { call, result: Ok(Some(value)) });
    s.flush_chat();
}

/// Selects the screen's output and asks for a fix, with an agent ready.
fn asked() -> rune::Runtime<State> {
    let mut rt = shown(b"Error: EADDRINUSE");
    rt.update_if(|s, _| {
        s.session.terms.sessions.sessions.insert("pty-1".into(), pty("/a"));
        s.session.terms.sessions.exit_code_changed("pty-1", 1);
        agent_ready(s);
        s.terminal_select_all("pty-1");
        s.terminal_assist("pty-1", AssistKind::Fix);
        true
    });
    rt
}

#[test]
fn an_assist_runs_once_on_the_selected_agent_and_its_card_shows_the_reply() {
    let mut rt = asked();
    assert_eq!(rt.state.session.terms.assist.as_ref().map(|a| a.status.clone()), Some(AssistStatus::Loading));
    let (create, payload) = ws_calls(&rt.state, WsRequestType::CreateSession).pop().expect("a temporary session");
    assert_eq!((payload["cwd"].as_str(), payload["ephemeral"].as_bool()), (Some("/a"), Some(true)));
    reply(&mut rt.state, create, json!({ "sessionId": "tmp-1" }));

    // The temporary session is followed before its prompt goes, so its reply reaches the run.
    let order: Vec<&str> = rt
        .state
        .session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            WsCommand::Subscribe { session_id, .. } if session_id == "tmp-1" => Some("subscribe"),
            WsCommand::Call { kind: WsRequestType::SendPrompt, .. } => Some("prompt"),
            _ => None,
        })
        .collect();
    assert_eq!(order, ["subscribe", "prompt"]);
    let (send, prompt) = ws_calls(&rt.state, WsRequestType::SendPrompt).pop().expect("the prompt");
    let text = prompt["content"][0]["text"].as_str().unwrap_or_default().to_owned();
    assert!(text.starts_with("A shell command failed in the user's terminal."), "{text}");
    for line in ["cwd=\"/a\"", "exitCode=1", "terminalSelection=\"Error: EADDRINUSE\""] {
        assert!(text.lines().any(|l| l == line), "{line} in {text}");
    }
    let turn = prompt["turnId"].as_str().expect("a turn id").to_owned();
    reply(&mut rt.state, send, json!({}));

    let answer = "Port taken.\n```sh\nkill 4242\n```";
    for event in [
        json!({ "_onMessageChunk": [{ "sessionId": "tmp-1", "role": "agent", "content": { "type": "text", "text": answer } }] }),
        json!({ "_onPromptComplete": [{ "agentId": "agent-1", "sessionId": "tmp-1", "turnId": turn, "stopReason": "end_turn" }] }),
    ] {
        rt.state.acp_step(serde_json::from_value(event).expect("an event"));
        rt.state.flush_chat();
    }
    let (dispose, _) = ws_calls(&rt.state, WsRequestType::DisposeEphemeralSession).pop().expect("the session is disposed");
    reply(&mut rt.state, dispose, serde_json::Value::Null);
    assert!(
        rt.state.session.sync.sent.iter().any(|c| matches!(c, WsCommand::Unsubscribe { session_id } if session_id == "tmp-1")),
        "and no longer followed"
    );
    assert!(!rt.state.session.chat.loaded.contains("tmp-1"));
    assert_eq!(rt.state.session.terms.assist.as_ref().map(|a| a.status.clone()), Some(AssistStatus::Done(answer.into())));
    assert!(rt.state.toasts.visible().is_empty(), "{:?}", rt.state.toasts.visible());
    assert!(rt.state.session.chat.acp.sessions.get("tmp-1").is_none(), "no chat is left behind");
    rt.frame(0.2);
    assert!(present(&rt, "terminal-assist-command-pty-1-0"), "the suggested command is offered");
}

#[test]
fn with_an_agent_configured_and_none_saved_the_assist_runs_on_it() {
    let mut rt = shown(b"Error: EADDRINUSE");
    rt.update_if(|s, _| {
        s.session.terms.sessions.sessions.insert("pty-1".into(), pty("/a"));
        s.agents_loaded(Some(json!([{ "id": "gemini", "name": "Gemini", "command": "g" }])));
        s.last_agent_loaded(None);
        let acp = &mut s.session.chat.acp;
        acp.config_to_live_agent.insert("gemini\u{0}/a".into(), json!("agent-1"));
        acp.agent_status.insert("agent-1".into(), json!("connected"));
        acp.agents.insert("agent-1".into(), json!({ "id": "agent-1", "capabilities": {} }));
        s.terminal_select_all("pty-1");
        s.terminal_assist("pty-1", AssistKind::Explain);
        true
    });
    assert_eq!(rt.state.session.terms.assist.as_ref().map(|a| a.status.clone()), Some(AssistStatus::Loading));
    assert_eq!(ws_calls(&rt.state, WsRequestType::CreateSession).len(), 1, "a temporary session on the agent");
}

#[test]
fn an_assist_that_outlasts_its_time_says_so() {
    let mut rt = asked();
    let now = rt.state.now;
    let (fired, due) = rt.state.fire_retries(now + 89.0);
    assert!(!fired);
    assert_eq!(due, Some(now + 90.0), "React's 90 s");
    let (fired, _) = rt.state.fire_retries(now + 90.0);
    assert!(fired);
    let status = rt.state.session.terms.assist.as_ref().map(|a| a.status.clone());
    assert_eq!(status, Some(AssistStatus::Error("Error: Terminal assist timed out".into())));
}

#[test]
fn a_late_answer_does_not_reopen_a_closed_card() {
    let mut rt = asked();
    let request = rt.state.session.terms.assist.as_ref().and_then(|a| a.request).expect("a run");
    assert!(rt.state.close_terminal_assist());
    rt.state.terminal_assist_settled(request, Ok(json!("too late")));
    assert!(rt.state.session.terms.assist.is_none());
}

#[test]
fn an_unknown_folder_gets_the_models_own_refusal() {
    let mut rt = shown(b"Error: EADDRINUSE");
    rt.update_if(|s, _| {
        agent_ready(s);
        s.terminal_select_all("pty-1");
        s.terminal_assist("pty-1", AssistKind::Explain);
        true
    });
    let status = rt.state.session.terms.assist.as_ref().map(|a| a.status.clone());
    assert_eq!(status, Some(AssistStatus::Error("Error: The terminal working directory is not known yet".into())));
}

/// The first run's temporary session `tmp-1` is open and its prompt went.
fn running() -> rune::Runtime<State> {
    let mut rt = asked();
    let (create, _) = ws_calls(&rt.state, WsRequestType::CreateSession).pop().expect("a temporary session");
    reply(&mut rt.state, create, json!({ "sessionId": "tmp-1" }));
    rt
}

fn disposed(s: &State) -> Vec<String> {
    ws_calls(s, WsRequestType::DisposeEphemeralSession).into_iter().filter_map(|(_, p)| p["sessionId"].as_str().map(str::to_owned)).collect()
}

#[test]
fn closing_the_card_calls_its_run_off() {
    let mut rt = running();
    assert!(rt.state.close_terminal_assist());
    assert_eq!(disposed(&rt.state), ["tmp-1"], "the temporary session goes");
    assert!(ws_calls(&rt.state, WsRequestType::CancelPrompt).iter().any(|(_, p)| p["sessionId"] == "tmp-1"));
    // Nothing else ever runs there, so the user never hears of a lost connection.
    let again = |c: &WsCommand| matches!(c, WsCommand::Call { kind: WsRequestType::CancelPrompt, ledgered: true, .. });
    assert!(rt.state.session.sync.sent.iter().any(again), "it goes out again after a lost connection");
    let (dispose, _) = ws_calls(&rt.state, WsRequestType::DisposeEphemeralSession).pop().expect("the dispose");
    reply(&mut rt.state, dispose, serde_json::Value::Null);
    assert!(rt.state.session.terms.assist.is_none(), "the cancelled answer reopens nothing");
    assert!(rt.state.toasts.visible().is_empty());
}

#[test]
fn asking_again_calls_the_replaced_run_off() {
    let mut rt = running();
    rt.update_if(|s, _| {
        s.terminal_assist("pty-1", AssistKind::Explain);
        true
    });
    assert_eq!(disposed(&rt.state), ["tmp-1"]);
    let (dispose, _) = ws_calls(&rt.state, WsRequestType::DisposeEphemeralSession).pop().expect("the dispose");
    reply(&mut rt.state, dispose, serde_json::Value::Null);
    let assist = rt.state.session.terms.assist.clone().expect("the new card");
    assert_eq!((assist.kind, assist.status), (AssistKind::Explain, AssistStatus::Loading), "the new run is untouched");
}
