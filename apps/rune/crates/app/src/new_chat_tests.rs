//! New chat (rail, `+` menu, shortcut, quick chat) and the `+` menu's new tabs. Composer-first:
//! nothing here starts an agent until the launcher's Send.

use client::ws::Command;
use rune::{Env, Runtime};
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;

use crate::State;
use crate::composer::Host;
use crate::new_chat::{QUICK, QuickView};
use crate::tests::{present, read_reply, showing_alpha, tap};

/// Alpha shown with `chat-1` open in its only pane, and two agents read.
fn alpha_with_a_tab() -> State {
    let mut s = showing_alpha();
    s.apply(read_reply(8, Value::Null));
    s.apply(read_reply(9, Value::Null));
    s.agents_loaded(Some(json!([{ "id": "cfg-a", "name": "A", "command": "a" }])));
    s.last_agent_loaded(Some(json!({ "agentId": "cfg-a", "mode": "acp" })));
    s.install_new_chat("chat-1", "agent-1");
    s.session.workspace
        .step(model::workspace::Event::AddAgentChatTab("chat-1".into(), None));
    s
}

fn shown(s: State) -> Runtime<State> {
    let mut rt = Runtime::new(s, crate::view, (1280.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    rt
}

fn pane(s: &State) -> String {
    s.session.workspace.tree().active_pane_id.clone()
}

fn calls(s: &State, kind: WsRequestType) -> Vec<Value> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { kind: k, payload, .. } if *k == kind => Some(payload.clone()),
            _ => None,
        })
        .collect()
}

fn started_nothing(s: &State) -> bool {
    calls(s, WsRequestType::SpawnAgent).is_empty() && calls(s, WsRequestType::CreateSession).is_empty()
}

/// Taps the topmost element labelled `label` (a menu item has no key of its own).
fn tap_label(rt: &mut Runtime<State>, label: &str) {
    let rect = rt
        .elements()
        .iter()
        .rev()
        .find(|e| e.label.as_deref() == Some(label) && !e.exiting)
        .map(|e| e.rect)
        .unwrap_or_else(|| panic!("nothing labelled {label}"));
    let (x, y) = (rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.05);
    poll(rt);
}

/// The app's poll step for the workspace's requests: it reports the change, so the frame
/// redraws with what the request put on screen.
fn poll(rt: &mut Runtime<State>) {
    if rt.state.run_workspace_requests() {
        rt.invalidate();
    }
    rt.frame(0.1);
    rt.frame(0.15);
}

#[test]
fn the_plus_menus_new_chat_opens_the_launcher_over_a_pane_with_tabs() {
    let mut rt = shown(alpha_with_a_tab());
    let pane = pane(&rt.state);
    let launcher = ui::workspace::launcher_key(&pane);
    assert!(!present(&rt, &launcher));
    tap(&mut rt, &format!("new-tab-{pane}"));
    tap_label(&mut rt, "New chat");
    assert!(present(&rt, &launcher), "the launcher covers the pane");
    assert_eq!(
        rt.state.new_chat.focus.as_deref(),
        Some(crate::new_chat::launcher_field("p-a").as_str()),
        "its composer takes the focus on the next poll"
    );
    assert!(started_nothing(&rt.state), "composer-first: no agent before Send");
    tap(&mut rt, &format!("agent-launcher-close-{pane}"));
    assert!(!present(&rt, &launcher), "its close control hides it");
}

#[test]
fn the_rail_new_chat_opens_the_launcher() {
    let mut rt = shown(alpha_with_a_tab());
    let pane = pane(&rt.state);
    tap(&mut rt, "rail-new-chat");
    assert!(present(&rt, &ui::workspace::launcher_key(&pane)));
    assert!(present(&rt, "launcher-glow-p-a"), "the launcher draws the ASCII glow");
    assert!(started_nothing(&rt.state));
}

#[test]
fn the_plus_menus_new_terminal_asks_for_a_shell_in_that_pane() {
    let mut rt = shown(alpha_with_a_tab());
    let pane = pane(&rt.state);
    tap(&mut rt, &format!("new-tab-{pane}"));
    tap_label(&mut rt, "New terminal");
    let panes: Vec<_> = rt.state.session.terms.sessions.spawning.values().map(|w| w.pane.clone()).collect();
    assert_eq!(panes, [Some(pane)], "one spawn, for that pane");
}

#[test]
fn the_shortcut_toggles_the_launcher_and_escape_closes_it() {
    let mut s = alpha_with_a_tab();
    let pane = pane(&s);
    s.fire("newTerminal", &mut rune::Tx::default());
    assert_eq!(s.session.workspace.launcher_pane(), Some(pane.as_str()));
    s.fire("newTerminal", &mut rune::Tx::default());
    assert_eq!(s.session.workspace.launcher_pane(), None, "the shortcut again closes it");
    s.fire("newTerminal", &mut rune::Tx::default());
    assert!(s.close_launcher_overlay());
    assert_eq!(s.session.workspace.launcher_pane(), None);
    assert!(started_nothing(&s));
}

#[test]
fn send_starts_the_agent_and_the_chat_lands_in_the_launchers_pane() {
    let mut s = alpha_with_a_tab();
    let pane = pane(&s);
    s.open_new_chat(None, None, "test");
    let host = Host::Launcher("p-a".into());
    s.draft_mut(&host).edit.insert("go");
    s.composer_send(&host);
    let spawned = calls(&s, WsRequestType::SpawnAgent);
    assert_eq!(spawned.len(), 1, "Send starts the agent");
    assert_eq!(spawned[0]["projectId"], "p-a");
    assert_eq!(s.session.composer.launching.as_ref().and_then(|l| l.pane.clone()), Some(pane.clone()));
    s.launch_spawned(Ok(Some(json!({ "agentId": "agent-9" }))));
    s.launch_created("agent-9".into(), Vec::new(), Ok(Some(json!({ "sessionId": "chat-9" }))));
    let leaf = model::workspace::find_leaf(s.session.workspace.root(), &pane).expect("the pane");
    assert_eq!(leaf.active_tab_id.as_deref(), Some("chat-chat-9"), "the chat's tab is active there");
    assert_eq!(s.session.workspace.launcher_pane(), None, "the tab replaces the launcher");
}

#[test]
fn a_quick_chat_launches_with_no_project_and_shows_in_the_quick_view() {
    let mut s = alpha_with_a_tab();
    s.open_new_quick_chat("test");
    assert_eq!(s.new_chat.quick, Some(QuickView::Launcher));
    let rt = shown(s);
    assert!(present(&rt, "quick-chat-main"));
    let mut s = rt.state;
    let host = Host::Launcher(QUICK.into());
    s.draft_mut(&host).edit.insert("hi");
    s.composer_send(&host);
    let spawned = calls(&s, WsRequestType::SpawnAgent);
    assert_eq!(spawned.len(), 1);
    assert!(spawned[0].get("projectId").is_none(), "a quick chat's agent has no project");
    s.launch_spawned(Ok(Some(json!({ "agentId": "agent-q" }))));
    let created = calls(&s, WsRequestType::CreateSession);
    assert_eq!(created[0], json!({ "agentId": "agent-q", "kind": "quick", "mcpServers": [] }));
    s.launch_created("agent-q".into(), Vec::new(), Ok(Some(json!({ "sessionId": "chat-q" }))));
    assert_eq!(s.new_chat.quick, Some(QuickView::Chat("chat-q".into())));
    s.select_project("p-b");
    assert_eq!(s.new_chat.quick, None, "a project leaves the quick view");
}

#[test]
fn new_chat_in_another_project_waits_for_it_to_show() {
    let mut s = alpha_with_a_tab();
    s.open_new_chat(Some("p-b"), None, "test");
    assert_eq!(s.new_chat.when_shown.as_deref(), Some("p-b"));
    assert_eq!(s.active_project().map(|p| p.id.as_str()), Some("p-b"));
    assert!(started_nothing(&s));
}

#[test]
fn a_new_chat_request_reports_a_change_so_the_frame_redraws() {
    let mut s = alpha_with_a_tab();
    let pane = pane(&s);
    s.session.workspace.new_tab(ui::workspace::Request::NewChat { pane: pane.clone() });
    assert!(s.run_workspace_requests(), "the poll redraws after a request");
    assert_eq!(s.session.workspace.launcher_pane(), Some(pane.as_str()));
    assert!(!s.run_workspace_requests(), "nothing asked, nothing to redraw");
}

#[test]
fn the_palette_opens_new_chat_and_new_quick_chat() {
    let mut s = alpha_with_a_tab();
    let pane = pane(&s);
    s.run_command("new-chat");
    assert_eq!(s.session.workspace.launcher_pane(), Some(pane.as_str()));
    s.run_command("new-quick-chat");
    assert_eq!(s.new_chat.quick, Some(QuickView::Launcher));
    assert_eq!(s.session.workspace.launcher_pane(), None, "the quick view drops the project launcher");
    assert!(started_nothing(&s));
}

/// The browser tab `open_browser_tab` focused, when it sits in `pane`.
fn browser_tab_in(s: &State, pane: &str) -> Option<String> {
    let tab = s.browser.focused.clone()?;
    let leaf = model::workspace::find_leaf(s.session.workspace.root(), pane)?;
    leaf.tabs
        .iter()
        .any(|t| matches!(t, model::workspace::Tab::Browser { browser_tab_id, .. } if *browser_tab_id == tab))
        .then_some(tab)
}

#[test]
fn the_plus_menus_new_browser_tab_opens_a_browser_tab_in_that_pane() {
    let mut rt = shown(alpha_with_a_tab());
    let pane = pane(&rt.state);
    tap(&mut rt, &format!("new-tab-{pane}"));
    tap_label(&mut rt, "New browser tab");
    let tab = browser_tab_in(&rt.state, &pane).expect("a browser tab in that pane");
    assert!(tab.starts_with("browser-"));
}

#[test]
fn ctrl_shift_n_opens_a_browser_tab_in_the_active_pane() {
    let mut s = alpha_with_a_tab();
    let pane = pane(&s);
    let mac = crate::keys::platform().mac;
    let ev = rune::KeyEvent {
        key: rune::Key::Command('n'),
        mods: rune::Mods { ctrl: !mac, cmd: true, shift: true, ..Default::default() },
    };
    assert!(crate::keys::on_key(&mut s, &ev, &mut rune::Tx::default()), "the shortcut is handled");
    assert!(browser_tab_in(&s, &pane).is_some(), "a browser tab in the active pane");
}

#[test]
fn new_tab_requests_wait_for_a_project_switch_to_settle() {
    use ui::workspace::Request;
    let mut s = alpha_with_a_tab();
    let pane = pane(&s);
    assert!(!s.new_tab_spec().switching);
    // Beta is selected, but its workspace has not come on screen yet.
    s.select_project("p-b");
    assert!(s.new_tab_spec().switching, "the tree on screen is still Alpha's");
    s.session.workspace.new_tab(Request::NewChat { pane: pane.clone() });
    s.session.workspace.new_tab(Request::NewTerminal { pane: pane.clone() });
    s.session.workspace.new_tab(Request::NewBrowser { pane: pane.clone() });
    s.run_workspace_requests();
    assert!(s.session.terms.sessions.spawning.is_empty(), "no terminal");
    assert_eq!(s.browser.focused, None, "no browser tab");
    assert_eq!(s.session.workspace.launcher_pane(), None, "no launcher");
}

/// The call id of the newest `kind` request sent.
fn last_call(s: &State, kind: WsRequestType) -> u64 {
    s.session.sync
        .sent
        .iter()
        .rev()
        .find_map(|c| match c {
            Command::Call { call, kind: k, .. } if *k == kind => Some(*call),
            _ => None,
        })
        .expect("a call of that kind")
}

/// The quick chat launcher open with "hi" sent: its agent is spawning.
fn quick_launch_spawning() -> State {
    let mut s = alpha_with_a_tab();
    s.open_new_quick_chat("test");
    let host = Host::Launcher(QUICK.into());
    s.draft_mut(&host).edit.insert("hi");
    s.composer_send(&host);
    assert!(s.session.composer.launching.is_some(), "Send starts the quick launch");
    crate::launch_claim_tests::no_saved_picks(&mut s, "cfg-a");
    s
}

#[test]
fn a_quick_chat_starts_on_the_agents_saved_model() {
    let mut s = alpha_with_a_tab();
    s.open_new_quick_chat("test");
    // A cold quick launcher: no launcher has read the agent's saved picks.
    s.session.chat.saved_picks.remove("cfg-a");
    let host = Host::Launcher(QUICK.into());
    s.draft_mut(&host).edit.insert("hi");
    let before = s.session.sync.sent.len();
    s.composer_send(&host);
    let read = s.session.sync.sent[before..]
        .iter()
        .find_map(|c| match c {
            Command::Call { call, kind: WsRequestType::StoreRead, payload, .. }
                if payload["key"].as_str().is_some_and(|k| k.ends_with("agents/composer-options/cfg-a")) =>
            {
                Some(*call)
            }
            _ => None,
        })
        .expect("the launch reads the agent's saved picks");
    s.apply(read_reply(read, json!({ "modelId": "opus" })));
    s.launch_spawned(Ok(Some(json!({ "agentId": "agent-q" }))));
    let models = json!({ "currentModelId": "sonnet", "availableModels": [
        { "modelId": "sonnet", "name": "Sonnet" }, { "modelId": "opus", "name": "Opus" }
    ]});
    s.launch_created("agent-q".into(), Vec::new(), Ok(Some(json!({ "sessionId": "chat-q", "models": models }))));
    s.flush_chat();
    let set = calls(&s, WsRequestType::SetModel);
    assert_eq!(set.last().map(|p| (p["sessionId"].clone(), p["modelId"].clone())), Some((json!("chat-q"), json!("opus"))));
    assert!(calls(&s, WsRequestType::SendPrompt).is_empty(), "the first prompt waits for the saved model");
}

#[test]
fn escape_closes_the_quick_chat_launcher_but_not_a_quick_chat() {
    let mut s = alpha_with_a_tab();
    s.open_new_quick_chat("test");
    assert!(s.close_launcher_overlay(), "Escape dismisses the quick launcher");
    assert_eq!(s.new_chat.quick, None);
    s.new_chat.quick = Some(QuickView::Chat("chat-q".into()));
    assert!(!s.close_launcher_overlay(), "a quick chat stays");
    assert_eq!(s.new_chat.quick, Some(QuickView::Chat("chat-q".into())));
}

fn reply(s: &mut State, call: u64, result: Value) {
    s.apply(client::ws::Output::Reply { call, result: Ok(Some(result)) });
}

/// The session ids of the prompts sent.
fn prompted(s: &State) -> Vec<Value> {
    calls(s, WsRequestType::SendPrompt).iter().map(|p| p["sessionId"].clone()).collect()
}

fn killed(s: &State) -> Vec<Value> {
    calls(s, WsRequestType::KillAgent).iter().map(|p| p["agentId"].clone()).collect()
}

#[test]
fn a_quick_launch_whose_session_fails_kills_its_agent_and_keeps_the_draft() {
    let mut s = quick_launch_spawning();
    let spawn = last_call(&s, WsRequestType::SpawnAgent);
    reply(&mut s, spawn, json!({ "agentId": "agent-q" }));
    let create = last_call(&s, WsRequestType::CreateSession);
    let error = troupe_protocol::ws::WsError { code: "CREATE_FAILED".into(), message: "no folder".into(), details: None };
    s.apply(client::ws::Output::Reply { call: create, result: Err(error) });
    assert_eq!(killed(&s), vec![json!("agent-q")], "the agent spawned for the chat is killed");
    assert!(s.session.composer.launching.is_none());
    // The chat stays in the quick view with its prompt and a Retry (`finalizeChatLaunch`'s catch).
    let failed = s.session.chat.acp.sessions.keys().find(|id| s.session.chat.acp.is_failed_launch(id)).cloned().expect("a failed launch");
    assert_eq!(s.new_chat.quick, Some(QuickView::Chat(failed.clone())), "the failed chat shows in the quick view");
    assert_eq!(s.draft(&Host::Launcher(QUICK.into())).map(|d| d.edit.text.clone()), Some(String::new()), "the draft went into the chat");
    let shown: Vec<_> = s.session.chat.acp.messages[&failed].iter().flat_map(|m| m.blocks.iter()).filter_map(|b| b["text"].as_str()).collect();
    assert_eq!(shown, ["hi"]);
    assert!(prompted(&s).is_empty());
}

#[test]
fn send_moves_the_quick_view_to_the_starting_chat() {
    let s = quick_launch_spawning();
    assert_eq!(s.new_chat.quick, Some(QuickView::Starting), "the placeholder chat shows on Send");
    let rt = shown(s);
    assert!(present(&rt, "quick-chat-main"));
}

#[test]
fn a_quick_launch_picked_away_from_during_its_spawn_still_sends_the_first_prompt() {
    let mut s = quick_launch_spawning();
    let spawn = last_call(&s, WsRequestType::SpawnAgent);
    s.select_project("p-b");
    assert_eq!(s.new_chat.quick, None, "a project leaves the quick view");
    assert!(s.session.composer.launching.is_some(), "the launch goes on");
    reply(&mut s, spawn, json!({ "agentId": "agent-q" }));
    assert_eq!(calls(&s, WsRequestType::CreateSession), vec![json!({ "agentId": "agent-q", "kind": "quick", "mcpServers": [] })]);
    let create = last_call(&s, WsRequestType::CreateSession);
    reply(&mut s, create, json!({ "sessionId": "chat-q" }));
    assert_eq!(prompted(&s), vec![json!("chat-q")], "the first prompt goes to the new quick chat");
    assert!(s.session.composer.launching.is_none());
    assert_eq!(s.new_chat.quick, None, "the chat opens from the rail, not over the project");
    assert!(killed(&s).is_empty(), "its agent keeps running");
    assert_eq!(s.draft(&Host::Launcher(QUICK.into())).map(|d| d.edit.text.clone()), Some(String::new()), "the draft was sent");
}

#[test]
fn a_quick_launch_whose_session_reply_lands_after_a_chat_switch_still_sends_the_first_prompt() {
    let mut s = quick_launch_spawning();
    let spawn = last_call(&s, WsRequestType::SpawnAgent);
    reply(&mut s, spawn, json!({ "agentId": "agent-q" }));
    let create = last_call(&s, WsRequestType::CreateSession);
    s.open_chat("chat-1");
    assert_eq!(s.new_chat.quick, None, "the opened chat is not hidden under the quick view");
    reply(&mut s, create, json!({ "sessionId": "chat-q" }));
    assert_eq!(prompted(&s), vec![json!("chat-q")], "the first prompt goes to the new quick chat");
    assert_eq!(s.new_chat.quick, None, "the chat the user opened stays on screen");
    assert!(killed(&s).is_empty());
}

#[test]
fn escape_over_a_starting_quick_chat_cancels_it_and_kills_the_spawned_agent() {
    let mut s = quick_launch_spawning();
    let spawn = last_call(&s, WsRequestType::SpawnAgent);
    assert!(s.close_launcher_overlay(), "Escape calls the starting chat off");
    assert_eq!(s.new_chat.quick, None);
    assert!(s.session.composer.launching.is_none(), "the quick launch is cancelled");
    reply(&mut s, spawn, json!({ "agentId": "agent-q" }));
    assert!(calls(&s, WsRequestType::CreateSession).is_empty(), "no chat is created");
    assert_eq!(killed(&s), vec![json!("agent-q")], "the agent it spawned is killed");
    assert_eq!(s.draft(&Host::Launcher(QUICK.into())).map(|d| d.edit.text.clone()), Some("hi".into()), "the draft stays");
}

#[test]
fn a_quick_chat_cancelled_while_its_session_is_created_kills_its_agent_and_sends_nothing() {
    let mut s = quick_launch_spawning();
    let spawn = last_call(&s, WsRequestType::SpawnAgent);
    reply(&mut s, spawn, json!({ "agentId": "agent-q" }));
    let create = last_call(&s, WsRequestType::CreateSession);
    assert!(s.close_launcher_overlay());
    reply(&mut s, create, json!({ "sessionId": "chat-q" }));
    assert!(prompted(&s).is_empty(), "no prompt goes out");
    assert_eq!(killed(&s), vec![json!("agent-q")], "the agent is killed with its session");
    assert_eq!(s.new_chat.quick, None);
}

#[test]
fn a_failed_quick_launch_goes_back_to_its_launcher_with_the_draft() {
    let mut s = quick_launch_spawning();
    let spawn = last_call(&s, WsRequestType::SpawnAgent);
    s.apply(client::ws::Output::Reply {
        call: spawn,
        result: Err(troupe_protocol::ws::WsError { code: "SPAWN_FAILED".into(), message: "no".into(), details: None }),
    });
    assert!(s.session.composer.launching.is_none());
    let failed = s.session.chat.acp.sessions.keys().find(|id| s.session.chat.acp.is_failed_launch(id)).cloned().expect("a failed launch");
    assert_eq!(s.new_chat.quick, Some(QuickView::Chat(failed)), "the failed chat stays in the quick view with its Retry");
    assert_eq!(s.draft(&Host::Launcher(QUICK.into())).map(|d| d.edit.text.clone()), Some(String::new()));
}

#[test]
fn a_session_reply_naming_no_session_kills_the_agent_and_restores_the_launcher() {
    let mut s = quick_launch_spawning();
    let spawn = last_call(&s, WsRequestType::SpawnAgent);
    reply(&mut s, spawn, json!({ "agentId": "agent-q" }));
    let create = last_call(&s, WsRequestType::CreateSession);
    reply(&mut s, create, json!({}));
    assert_eq!(killed(&s), vec![json!("agent-q")], "no agent runs without a chat");
    assert_eq!(s.new_chat.quick, Some(QuickView::Launcher));
    assert!(prompted(&s).is_empty());
}

#[test]
fn a_cancelled_quick_launchs_late_reply_does_not_start_the_next_launch() {
    let mut s = quick_launch_spawning();
    let stale = last_call(&s, WsRequestType::SpawnAgent);
    assert!(s.close_launcher_overlay(), "Escape closes the starting chat and cancels the launch");
    assert!(s.session.composer.launching.is_none());
    s.open_new_quick_chat("again");
    s.composer_send(&Host::Launcher(QUICK.into()));
    let fresh = last_call(&s, WsRequestType::SpawnAgent);
    assert_ne!(stale, fresh);
    reply(&mut s, stale, json!({ "agentId": "agent-old" }));
    assert!(calls(&s, WsRequestType::CreateSession).is_empty(), "the stale reply is dropped");
    assert_eq!(killed(&s), vec![json!("agent-old")]);
    reply(&mut s, fresh, json!({ "agentId": "agent-new" }));
    let created = calls(&s, WsRequestType::CreateSession);
    assert_eq!(created, vec![json!({ "agentId": "agent-new", "kind": "quick", "mcpServers": [] })]);
}

#[test]
fn opening_a_chat_leaves_the_quick_chat_view() {
    let mut s = alpha_with_a_tab();
    s.open_new_quick_chat("test");
    s.open_chat("chat-1");
    assert_eq!(s.new_chat.quick, None, "the chat's tab is not hidden under the quick view");
}

fn label_of(rt: &Runtime<State>, key: &str) -> Option<String> {
    rt.elements().iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).and_then(|e| e.label.clone())
}

#[test]
fn the_phone_header_and_more_sheet_read_as_a_quick_chat() {
    let mut s = alpha_with_a_tab();
    s.open_new_quick_chat("test");
    let mut rt = Runtime::new(s, crate::view, (390.0, 844.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    assert_eq!(label_of(&rt, "phone-project-line").as_deref(), Some("Quick chat, no project, switch project"));
    tap(&mut rt, "phone-more-button");
    rt.frame(0.3);
    for key in ["more-git", "more-files", "more-terminal", "more-project-settings"] {
        assert!(!present(&rt, key), "a quick chat has no {key}");
    }
    rt.state.close(crate::phone::MORE);
    rt.state.leave_quick_view("test");
    rt.invalidate();
    rt.frame(0.6);
    rt.frame(0.9);
    assert_eq!(label_of(&rt, "phone-project-line").as_deref(), Some("alpha, switch project"), "a project not known to be git names no branch");
    tap(&mut rt, "phone-more-button");
    rt.frame(1.2);
    for key in ["more-git", "more-files", "more-terminal", "more-project-settings"] {
        assert!(present(&rt, key), "a project shows {key}");
    }
}

#[test]
fn onboarding_with_an_agent_and_no_project_lands_on_the_quick_chat_launcher() {
    let mut s = alpha_with_a_tab();
    let sent = s.session.sync.sent.len();
    s.first_run.agent = Some("cfg-a".into());
    s.finish_onboarding(None);
    assert_eq!(s.new_chat.quick, Some(QuickView::Launcher), "the quick chat launcher shows");
    assert!(calls(&s, WsRequestType::SpawnAgent).is_empty(), "no agent starts before Send");
    assert!(calls(&s, WsRequestType::CreateSession).is_empty(), "no empty chat");
    assert!(s.session.sync.sent.len() > sent, "completion is recorded");
}

#[test]
fn onboarding_with_a_project_lands_on_its_new_chat_launcher() {
    let mut s = alpha_with_a_tab();
    let project = s.session.workspace.project().expect("alpha shows").to_owned();
    s.first_run.agent = Some("cfg-a".into());
    s.finish_onboarding(Some(project));
    assert_eq!(s.new_chat.quick, None);
    assert_eq!(s.session.workspace.launcher_pane(), Some(pane(&s).as_str()), "the launcher covers the active pane");
    assert!(calls(&s, WsRequestType::SpawnAgent).is_empty(), "no agent starts before Send");
}

#[test]
fn a_new_chat_for_another_project_opens_there_and_takes_the_keyboard() {
    let mut rt = shown(alpha_with_a_tab());
    rt.update_if(|s, _| {
        s.session.host = Some(crate::host::Host::quiet());
        s.open_new_chat(Some("p-b"), None, "test");
        true
    });
    assert_eq!(rt.state.session.workspace.launcher_pane(), None, "the project does not show yet");
    rt.update_if(|s, _| {
        for _ in 0..2 {
            let call = s.session.sync.sent.iter().rev().find_map(|c| match c {
                Command::Call { call, kind: WsRequestType::StoreRead, .. } => Some(*call),
                _ => None,
            });
            s.apply(read_reply(call.expect("a record read"), Value::Null));
        }
        true
    });
    crate::tests::polled(&mut rt);
    crate::tests::polled(&mut rt);
    assert_eq!(rt.state.new_chat.when_shown, None);
    assert!(rt.state.session.workspace.tree().agent_launcher_pane_id.is_some());
    let mut focused = None;
    rt.update(|_, tx| focused = tx.focused().map(str::to_owned));
    assert_eq!(focused, Some(format!("{}-field", Host::Launcher("p-b".into()).key())));
}

#[test]
fn a_new_chat_without_a_project_is_a_quick_chat() {
    let mut s = crate::tests::loaded();
    s.session.projects.store.projects.clear();
    s.session.projects.store.active_project_id.clear();
    assert!(s.active_project().is_none());
    s.open_new_chat(None, None, "test");
    assert_eq!(s.new_chat.quick, Some(QuickView::Launcher));
}

#[test]
fn next_and_previous_tab_go_round_the_tabs_of_the_pane() {
    let mut s = alpha_with_a_tab();
    s.install_new_chat("chat-2", "agent-1");
    s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-2".into(), None));
    let mut seen = vec![crate::view::active_chat_session(&s)];
    for step in [1, 1, -1] {
        s.cycle_tab(step);
        seen.push(crate::view::active_chat_session(&s));
    }
    let [one, two] = [Some("chat-1".to_owned()), Some("chat-2".to_owned())];
    assert_eq!(seen, [two.clone(), one.clone(), two, one]);
}

/// Closing the last tab of the pane under the new chat screen closes that pane, and the screen with it. The app must not go
/// on as if the screen were still open: the close-tab key would do nothing, with no sign why.
#[test]
fn the_close_tab_key_works_after_the_pane_under_the_new_chat_screen_closed() {
    let mut s = alpha_with_a_tab();
    let chat = pane(&s);
    let note = model::workspace::Tab::Editor { id: "edit-/w/alpha/a.md".into(), file_path: "/w/alpha/a.md".into() };
    let left = Some(model::workspace::Position::Left);
    s.session.workspace.step(model::workspace::Event::SplitPane(chat.clone(), model::workspace::Direction::Horizontal, note, left, None));
    s.session.workspace.step(model::workspace::Event::AddEditorTab("/w/alpha/b.md".into(), None));
    let mut rt = shown(s);
    rt.on_key = Some(|s, ev, tx| crate::keys::on_key(s, ev, tx));
    tap(&mut rt, &format!("new-tab-{chat}"));
    tap_label(&mut rt, "New chat");
    assert!(present(&rt, &ui::workspace::launcher_key(&chat)), "the new chat screen covers the chat");
    tap(&mut rt, "tab-close-chat-chat-1");
    let tabs = |rt: &Runtime<State>| -> Vec<String> {
        let leaves = model::workspace::leaves(rt.state.session.workspace.root());
        leaves.into_iter().flat_map(|leaf| leaf.tabs.iter()).map(|tab| tab.id().to_owned()).collect()
    };
    assert_eq!(tabs(&rt), ["edit-/w/alpha/a.md", "edit-/w/alpha/b.md"], "the chat's pane is gone");
    let mac = crate::keys::platform().mac;
    let mods = rune::Mods { ctrl: !mac, cmd: true, ..rune::Mods::default() };
    rt.key(rune::KeyEvent { key: rune::Key::Command('w'), mods });
    rt.frame(1.0);
    assert_eq!(tabs(&rt), ["edit-/w/alpha/a.md"], "the key closes the active tab");
    assert_eq!(rt.state.session.workspace.tree().agent_launcher_pane_id, None, "no new chat screen is open");
}
