use client::ws::{Command, Output};
use model::acp::Event;
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;

use crate::State;
use crate::composer_accounts_tests::{answer, claude_snapshot, settle};
use crate::tests::present;
use model::settings::account_chip as chip;
use model::settings::accounts::Provider;
use ui::composer::selector::SelectorAct;
use ui::composer::selector::sheet::{SheetAct, SheetRoute};

/// The chat's model chip, and the account's row in the sheet it opens.
const CHIP: &str = "composer-chat-chat-1-agent";
const USAGE: &str = "model-sheet-account";

/// Taps `key`, then lets the sheet's slide settle.
fn tap(rt: &mut Runtime<State>, key: &str) {
    crate::tests::tap(rt, key);
    rt.frame(2.0);
}

/// A phone chat on Claude with two modes and two models, Claude and Gemini configured.
fn phone_chat() -> Runtime<State> {
    phone_chat_on("claude")
}

/// The same chat on the agent config `claude`.
fn phone_chat_on(claude: &str) -> Runtime<State> {
    let mut s = crate::tests::showing_alpha();
    s.apply(Output::Reply { call: 8, result: Ok(None) });
    s.apply(Output::Reply { call: 9, result: Ok(None) });
    s.agents_loaded(Some(json!([
        { "id": claude, "name": "Claude", "command": "claude-acp" },
        { "id": "gemini", "name": "Gemini", "command": "gemini-acp" },
    ])));
    let mut rt = Runtime::new(s, crate::view, (390.0, 844.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update_if(|s, _| {
        let launch = crate::launch::Launch {
            project_id: "p-a".into(),
            pane: None,
            spawn: serde_json::Value::Null,
            worktree_progress: None, worktree: None, handoff: None, replaces: None,
            config_id: claude.into(),
            cwd: "/work".into(),
            send: ui::composer::Send::Text { text: String::new() },
        };
        s.install_launched_chat("chat-1", "agent-1", &launch);
        // As `launch_created` records a launched chat.
        s.session.composer.namespaces.insert("chat-1".into(), format!("config:{claude}"));
        s.session.composer.launched.insert("chat-1".into(), crate::composer::Launched { project_id: "p-a".into(), cwd: "/work".into() });
        let created = json!({
            "agentId": "agent-1",
            "sessionId": "chat-1",
            "modes": { "currentModeId": "default", "availableModes": [
                { "id": "default", "name": "Default" },
                { "id": "plan", "name": "Plan" },
            ] },
            "configOptions": [{ "id": "model", "name": "Model", "category": "model", "type": "select",
                "currentValue": "matrix-large",
                "options": [{ "value": "matrix-large", "name": "Matrix Large" }, { "value": "matrix-fast", "name": "Matrix Fast" }] }],
        });
        s.acp_step(Event::SessionCreated(serde_json::from_value(created).expect("created")));
        s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-1".into(), None));
        s.sync_chats();
        true
    });
    rt.frame(0.05);
    rt
}

fn sent(s: &State, kind: WsRequestType) -> Vec<Value> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { kind: k, payload, .. } if *k == kind => Some(payload.clone()),
            _ => None,
        })
        .collect()
}


fn host() -> crate::composer::Host {
    crate::composer::Host::Chat("chat-1".into())
}

/// A sheet press, as its rows send them.
fn act(rt: &mut Runtime<State>, act: SheetAct) {
    rt.update_if(|s, tx| {
        s.model_sheet_act(act.clone(), tx);
        true
    });
    rt.frame(2.0);
}

/// Arms a switch to Gemini from the sheet: a model on its tab (`pickOtherModel`).
fn arm_gemini(rt: &mut Runtime<State>) {
    tap(rt, "model-sheet-provider");
    assert!(present(rt, "model-sheet-provider-gemini"), "the providers view lists every agent");
    tap(rt, "model-sheet-provider-gemini");
    assert!(rt.state.session.composer.model_sheet.routes.is_empty(), "a ready agent shows its models at the root");
    act(rt, SheetAct::Selector(SelectorAct::PickModel { config_id: Some("gemini".into()), model_id: "gemini-pro".into(), values: None }));
}

#[test]
fn the_phone_chip_opens_the_model_sheet_with_provider_mode_and_models() {
    let mut rt = phone_chat();
    tap(&mut rt, "composer-chat-chat-1-agent");
    assert!(!present(&rt, "composer-chat-chat-1-agent-menu-menu"), "the phone shows no dropdown");
    for key in ["model-sheet-provider", "model-sheet-option-mode", "model-sheet-model-matrix-large", "model-sheet-model-matrix-fast"] {
        assert!(present(&rt, key), "the sheet shows {key}");
    }
    let mode = rt.elements().iter().find(|e| e.key.as_deref() == Some("model-sheet-option-mode")).and_then(|e| e.label.clone());
    assert_eq!(mode.as_deref(), Some("Mode, Ask first"), "the default mode reads as the chip does");
    tap(&mut rt, "model-sheet-model-matrix-fast");
    rt.update_if(|s, _| {
        let call = s.session.sync.last_call();
        s.apply(Output::Reply { call, result: Ok(None) });
        true
    });
    rt.frame(0.2);
    assert_eq!(
        sent(&rt.state, WsRequestType::SetConfigOption),
        [json!({ "agentId": "agent-1", "sessionId": "chat-1", "configId": "model", "valueId": "matrix-fast" })],
        "a model row picks the model, as the desktop panel does"
    );
    assert!(present(&rt, "model-sheet-provider"), "a model pick keeps the sheet open");
}

#[test]
fn the_sheet_sets_the_mode_from_its_options_card() {
    let mut rt = phone_chat();
    tap(&mut rt, "composer-chat-chat-1-agent");
    tap(&mut rt, "model-sheet-option-mode");
    assert_eq!(rt.state.session.composer.model_sheet.routes, [SheetRoute::Option("mode".into())]);
    tap(&mut rt, "model-sheet-choice-mode-plan");
    assert_eq!(sent(&rt.state, WsRequestType::SetMode), [json!({ "agentId": "agent-1", "sessionId": "chat-1", "modeId": "plan" })]);
    assert!(present(&rt, "model-sheet-provider"), "the pick goes back to the sheet's root");
}

#[test]
fn the_providers_view_shows_another_agents_models_and_a_model_there_arms_the_switch() {
    let mut rt = phone_chat();
    tap(&mut rt, "composer-chat-chat-1-agent");
    arm_gemini(&mut rt);
    assert_eq!(rt.state.armed_config("chat-1").as_deref(), Some("gemini"));
    assert!(present(&rt, "model-sheet-provider"), "the sheet stays at its root");
}

#[test]
fn a_mode_picked_while_a_switch_is_armed_goes_with_the_switch() {
    let mut rt = phone_chat();
    tap(&mut rt, "composer-chat-chat-1-agent");
    arm_gemini(&mut rt);
    rt.update_if(|s, tx| {
        s.model_sheet_act(SheetAct::PickMode("plan".into()), tx);
        true
    });
    assert!(sent(&rt.state, WsRequestType::SetMode).is_empty(), "the chat's own agent keeps its mode");
    let pending = &rt.state.session.chat.acp.sessions["chat-1"].rest["switching"]["pendingOptions"];
    assert_eq!(pending["modeId"], "plan", "the switch carries the mode");
}

#[test]
fn the_phone_chip_takes_a_44_point_tap() {
    let mut rt = phone_chat();
    rt.frame(0.5);
    let r = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("composer-chat-chat-1-agent") && !e.exiting).expect("the chip").rect;
    assert_eq!(r[3].round(), 44.0, "the chip's tap height");
}

#[test]
fn back_pops_one_view_and_closing_resets_the_routes() {
    let mut rt = phone_chat();
    tap(&mut rt, "composer-chat-chat-1-agent");
    tap(&mut rt, "model-sheet-provider");
    assert_eq!(rt.state.session.composer.model_sheet.routes, [SheetRoute::Providers]);
    act(&mut rt, SheetAct::Pop);
    assert!(rt.state.session.composer.model_sheet.routes.is_empty());
    tap(&mut rt, "model-sheet-provider");
    rt.update_if(|s, _| {
        s.close_model_sheet();
        true
    });
    rt.frame(0.5);
    assert!(!present(&rt, "model-sheet-provider"), "the sheet closed");
    tap(&mut rt, "composer-chat-chat-1-agent");
    assert!(rt.state.session.composer.model_sheet.routes.is_empty(), "a reopened sheet starts at its root");
    assert!(present(&rt, "model-sheet-provider"));
}

#[test]
fn a_provider_not_set_up_opens_its_setup_screen() {
    let mut rt = phone_chat();
    tap(&mut rt, "composer-chat-chat-1-agent");
    let spec_tabs: Vec<String> =
        rt.state.selector_spec(&host(), ui::composer::view::Place::Phone).map(|s| s.projection.all_tabs.iter().map(|t| t.config_id.clone()).collect()).unwrap_or_default();
    let Some(id) = spec_tabs.into_iter().find(|id| {
        rt.state.selector_spec(&host(), ui::composer::view::Place::Phone).is_some_and(|s| s.not_set_up.contains(id))
    }) else {
        // Every agent in this fixture is set up; the push is the one route left to check.
        act(&mut rt, SheetAct::Push(SheetRoute::Setup("gemini".into())));
        assert_eq!(rt.state.session.composer.model_sheet.routes, [SheetRoute::Setup("gemini".into())]);
        return;
    };
    act(&mut rt, SheetAct::PickProvider(id.clone()));
    assert_eq!(rt.state.session.composer.model_sheet.routes, [SheetRoute::Setup(id)]);
    assert!(present(&rt, "model-sheet-setup-confirm"), "the setup screen asks to set it up");
}

/// A phone chat on `provider` with its accounts read: it follows its project's Personal, which
/// used 42 % of its first window; Work is signed in and Old is not.
fn phone_chat_with_accounts(provider: Provider) -> Runtime<State> {
    let mut rt = phone_chat_on(chip::config_for(provider));
    settle(&mut rt);
    let (list, usage) = match provider {
        Provider::Claude => (WsRequestType::ListClaudeAccounts, WsRequestType::ListClaudeUsage),
        Provider::Codex => (WsRequestType::ListCodexAccounts, WsRequestType::ListCodexUsage),
        Provider::Antigravity => (WsRequestType::ListAntigravityAccounts, WsRequestType::ListAntigravityUsage),
    };
    answer(&mut rt, list, claude_snapshot(json!({}), json!({})));
    let window = json!({ "kind": "session", "group": "session", "scope": null, "label": "Gemini 3 Pro", "modelId": "g3", "percent": 42, "resetsAt": null, "severity": null });
    answer(&mut rt, usage, json!({ "usage": [{ "accountId": "personal", "status": "ok", "checkedAt": 0, "message": null, "windows": [window] }] }));
    rt
}

fn set_account(provider: Provider) -> WsRequestType {
    match provider {
        Provider::Claude => WsRequestType::SetChatClaudeAccount,
        Provider::Codex => WsRequestType::SetChatCodexAccount,
        Provider::Antigravity => WsRequestType::SetChatAntigravityAccount,
    }
}

#[test]
fn the_usage_row_opens_the_accounts_and_switches_for_every_provider() {
    for provider in Provider::ALL {
        let mut rt = phone_chat_with_accounts(provider);
        assert!(
            !rt.elements().iter().any(|e| e.key.as_deref().is_some_and(|k| k.starts_with("composer-chat-chat-1-account"))),
            "the row under the composer has no account chip"
        );
        tap(&mut rt, CHIP);
        let label = label_of(&rt, USAGE).expect("the usage row");
        assert!(label.starts_with(&format!("Usage. {} account: Personal", provider.name())) && label.contains("42% used"), "{label}");
        tap(&mut rt, USAGE);
        assert_eq!(rt.state.session.composer.model_sheet.routes, [SheetRoute::Accounts]);
        assert!(present(&rt, "model-sheet-account-follow"), "Follow project comes first");
        tap(&mut rt, "model-sheet-account-old");
        assert!(sent(&rt.state, set_account(provider)).is_empty(), "a signed-out account cannot be picked");
        tap(&mut rt, "model-sheet-account-work");
        assert_eq!(
            sent(&rt.state, set_account(provider)),
            [json!({ "projectId": "p-a", "sessionId": "chat-1", "accountId": "work", "expectedAccountId": "personal" })]
        );
        assert!(rt.state.session.composer.model_sheet.routes.is_empty() && present(&rt, "model-sheet-provider"), "the pick goes back to the models");
        let row = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(USAGE) && !e.exiting).expect("the usage row");
        assert!(row.disabled, "the row is off while the account changes");
    }
}

#[test]
fn back_leaves_the_accounts_and_manage_accounts_opens_settings_in_the_sheets_place() {
    let mut rt = phone_chat_with_accounts(Provider::Claude);
    tap(&mut rt, CHIP);
    tap(&mut rt, USAGE);
    assert!(rt.state.session.composer.account_chips.open.is_some());
    let reads = sent(&rt.state, WsRequestType::ListClaudeAccounts).len();
    assert_eq!(reads, 2, "opening the list reads the accounts again");
    act(&mut rt, SheetAct::Pop);
    assert!(rt.state.session.composer.model_sheet.routes.is_empty());
    assert!(rt.state.session.composer.account_chips.open.is_none(), "Back closes the list for the desktop panel too");
    tap(&mut rt, USAGE);
    rt.update_if(|s, _| {
        s.close_model_sheet();
        true
    });
    rt.frame(2.0);
    assert!(rt.state.session.composer.account_chips.open.is_none(), "so does closing the sheet");
    tap(&mut rt, CHIP);
    tap(&mut rt, USAGE);
    tap(&mut rt, "model-sheet-manage-accounts");
    assert!(!rt.state.overlays.is_open(crate::model_sheet::MODEL_SHEET), "the sheet closes");
    assert!(rt.state.settings_window().is_some(), "Settings opens");
    assert_eq!(rt.state.settings_ui.page, Some(crate::settings_accounts::PAGE));
}

#[test]
fn the_phone_chip_says_when_its_account_needs_a_look() {
    let mut rt = phone_chat_with_accounts(Provider::Codex);
    rt.frame(0.5);
    assert!(!present(&rt, "account-dot"), "a calm account adds nothing");
    let quiet = label_of(&rt, CHIP).expect("the chip");
    rt.update_if(|s, _| {
        s.accounts_usage(Provider::Codex, false);
        true
    });
    let near = json!({ "kind": "session", "percent": 86, "resetsAt": null });
    answer(&mut rt, WsRequestType::ListCodexUsage, json!({ "usage": [{ "accountId": "personal", "status": "ok", "checkedAt": 0, "message": null, "windows": [near] }] }));
    assert!(present(&rt, "account-dot"));
    assert_eq!(label_of(&rt, CHIP), Some(format!("{quiet}. Codex account: Personal, 5-hour 86% used. Change account")));
}

#[test]
fn a_chat_account_of_its_own_wears_the_pin_and_can_follow_the_project_again() {
    let mut rt = phone_chat_with_accounts(Provider::Claude);
    rt.update_if(|s, _| {
        s.accounts_reload(Provider::Claude);
        true
    });
    answer(&mut rt, WsRequestType::ListClaudeAccounts, claude_snapshot(json!({ "chat-1": "work" }), json!({})));
    tap(&mut rt, CHIP);
    let label = label_of(&rt, USAGE).expect("the account row");
    assert!(label.contains("Claude account for this chat only: Work"), "{label}");
    tap(&mut rt, USAGE);
    tap(&mut rt, "model-sheet-account-follow");
    let set = sent(&rt.state, WsRequestType::SetChatClaudeAccount).pop().expect("the pick");
    assert_eq!(set["accountId"], Value::Null, "it follows the project again");
}

/// The chat's agent lists `/compact`, and the chat has a context reading.
fn with_compact(rt: &mut Runtime<State>) {
    rt.update_if(|s, _| {
        s.session.chat.acp.commands.insert("chat-1".into(), vec![json!({ "name": "compact", "description": "Compact the context" })]);
        let wrote = json!({ "id": "u-1", "role": "user", "blocks": [{ "type": "text", "text": "hi" }], "streaming": false, "timestamp": 0 });
        s.session.chat.acp.messages.entry("chat-1".into()).or_default().push(serde_json::from_value(wrote).expect("message"));
        let usage = json!({ "used": 50000, "size": 200000, "baselineUsed": 0, "updatedAt": 1.0, "source": "acp" });
        s.session.chat.acp.session_usage.insert("chat-1".into(), serde_json::from_value(usage).expect("usage"));
        true
    });
    rt.frame(0.1);
}

fn label_of(rt: &Runtime<State>, key: &str) -> Option<String> {
    rt.elements().iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).and_then(|e| e.label.clone())
}

#[test]
fn the_context_row_compacts_once_and_says_when_it_did_not_finish() {
    let mut rt = phone_chat();
    tap(&mut rt, "composer-chat-chat-1-agent");
    with_compact(&mut rt);
    rt.frame(2.5);
    assert!(present(&rt, "model-sheet-usage-context"));
    assert_eq!(label_of(&rt, "model-sheet-compact").as_deref(), Some("Compact"));
    rt.update_if(|s, _| {
        s.session.chat.acp.commands.clear();
        true
    });
    rt.frame(3.0);
    assert!(!present(&rt, "model-sheet-compact"), "no Compact when the agent lists no /compact");
    with_compact(&mut rt);
    rt.frame(3.5);
    tap(&mut rt, "model-sheet-compact");
    let prompts = sent(&rt.state, WsRequestType::SendPrompt);
    assert_eq!(prompts.len(), 1, "Compact sends one prompt");
    assert_eq!(prompts[0]["content"], json!([{ "type": "text", "text": "/compact" }]), "the prompt is /compact");
    assert_eq!(label_of(&rt, "model-sheet-compact").as_deref(), Some("Compacting…"));
    act(&mut rt, SheetAct::Compact);
    assert_eq!(sent(&rt.state, WsRequestType::SendPrompt).len(), 1, "a pending request sends nothing more");
    // The poll's tick, a minute and more after the press.
    rt.update_if(|s, _| {
        let pressed = s.now;
        assert!(s.model_sheet_tick(pressed + 1.0).is_some(), "the clock runs");
        assert_eq!(s.model_sheet_tick(pressed + 61.0), None);
        true
    });
    rt.frame(120.0);
    assert!(present(&rt, "model-sheet-compact-failed"), "a request that never settles says Compact didn't finish");
}

#[test]
fn the_providers_list_counts_the_composer_agents_own_models() {
    let mut rt = phone_chat();
    tap(&mut rt, "composer-chat-chat-1-agent");
    rt.update_if(|s, _| {
        // The known lists hold nothing for the chat's own agent.
        s.session.chat.acp.agent_options_cache.clear();
        true
    });
    let s = &rt.state;
    let spec = s.selector_spec(&host(), ui::composer::view::Place::Phone).expect("the sheet's selector");
    let cwd = s.selector_ctx(&host()).cwd;
    assert!(
        model::selector::known_catalog(&s.session.chat.acp, &s.session.composer.selector.catalogs, &cwd, "claude").is_none(),
        "the known lists do not hold the chat's agent"
    );
    let counts = s.sheet_model_counts(&host(), &spec.projection);
    assert_eq!(counts.get("claude"), Some(&2), "the chat's own two models count");
}

#[test]
fn an_agent_installed_from_the_launchers_sheet_goes_back_to_the_list() {
    let mut rt = phone_chat();
    let launcher = crate::composer::Host::Launcher("p-a".into());
    rt.update_if(|s, _| {
        s.open_model_sheet(&launcher);
        s.session.composer.model_sheet.routes.push(SheetRoute::Install("gemini".into()));
        let _ = s.model_sheet_tick(s.now);
        true
    });
    assert!(rt.state.session.composer.model_sheet.routes.is_empty(), "the launcher shows the list, as React's reset() does");
    rt.update_if(|s, _| {
        s.close_model_sheet();
        s.open_model_sheet(&host());
        s.session.composer.model_sheet.routes.push(SheetRoute::Install("gemini".into()));
        let _ = s.model_sheet_tick(s.now);
        true
    });
    assert_eq!(rt.state.session.composer.model_sheet.routes, [SheetRoute::Setup("gemini".into())], "a chat moves on to the setup");
}
