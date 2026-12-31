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
use ui::composer::account_chip::AccountAct;
use ui::composer::selector::{MODE_OPTION, SelectorAct};

/// The chat's model chip, and the account in the sheet it opens.
const CHIP: &str = "composer-chat-chat-1-agent";
const ACCOUNT: &str = "model-sheet-account";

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
            saved: None,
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
fn act(rt: &mut Runtime<State>, act: SelectorAct) {
    rt.update_if(|s, tx| {
        s.model_sheet_act(act.clone(), tx);
        true
    });
    rt.frame(2.0);
}

/// What the sheet's list shows.
fn view(rt: &Runtime<State>) -> model::selector::PanelView {
    rt.state.selector_projection(&host(), &rt.state.selector_ctx(&host())).view
}

/// Arms a switch to Gemini from the sheet: a model on its tab (`pickOtherModel`).
fn arm_gemini(rt: &mut Runtime<State>) {
    tap(rt, "model-sheet-tab-gemini");
    assert!(!present(rt, "model-sheet-model-matrix-large"), "Gemini's models take the place of Claude's");
    act(rt, SelectorAct::PickModel { config_id: Some("gemini".into()), model_id: "gemini-pro".into(), values: None });
}

#[test]
fn the_phone_chip_opens_the_model_sheet_with_providers_models_and_options() {
    let mut rt = phone_chat();
    tap(&mut rt, CHIP);
    assert!(!present(&rt, "composer-chat-chat-1-agent-menu-menu"), "the phone shows no dropdown");
    for key in ["model-sheet-tab-favorites", "model-sheet-tab-claude", "model-sheet-tab-gemini", "model-sheet-model-matrix-large", "model-sheet-model-matrix-fast", "model-sheet-options-more"] {
        assert!(present(&rt, key), "the sheet shows {key}");
    }
    tap(&mut rt, "model-sheet-model-matrix-fast-btn");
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
    assert!(present(&rt, "model-sheet-tab-claude"), "a model pick keeps the sheet open");
}

#[test]
fn the_sheet_sets_the_mode_from_its_options() {
    let mut rt = phone_chat();
    tap(&mut rt, CHIP);
    tap(&mut rt, "model-sheet-options-more");
    assert_eq!(label_of(&rt, "model-sheet-opt-mode").as_deref(), Some("Mode: Ask first"), "the default mode reads as the chip does");
    tap(&mut rt, "model-sheet-opt-mode");
    tap(&mut rt, "model-sheet-opt-flyout-mode-mode-plan");
    assert_eq!(sent(&rt.state, WsRequestType::SetMode), [json!({ "agentId": "agent-1", "sessionId": "chat-1", "modeId": "plan" })]);
    assert!(!present(&rt, "model-sheet-opt-flyout-mode-sheet"), "the pick closes the modes");
    tap(&mut rt, "model-sheet-options-back");
    assert!(present(&rt, "model-sheet-model-matrix-large"));
}

#[test]
fn another_provider_shows_its_models_and_a_model_there_arms_the_switch() {
    let mut rt = phone_chat();
    tap(&mut rt, CHIP);
    let tile = |rt: &Runtime<State>| rt.elements().into_iter().find(|e| e.key.as_deref() == Some("model-sheet-tab-gemini") && !e.exiting).expect("Gemini's tile").rect;
    let before = tile(&rt);
    arm_gemini(&mut rt);
    assert_eq!(rt.state.armed_config("chat-1").as_deref(), Some("gemini"));
    assert_eq!(tile(&rt), before, "the sheet stays open and its providers in place");
}

#[test]
fn a_mode_picked_while_a_switch_is_armed_goes_with_the_switch() {
    let mut rt = phone_chat();
    tap(&mut rt, CHIP);
    arm_gemini(&mut rt);
    act(&mut rt, SelectorAct::SetOption { option_id: MODE_OPTION.into(), value: "plan".into() });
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
fn a_reopened_sheet_starts_on_the_chats_own_models() {
    let mut rt = phone_chat();
    tap(&mut rt, CHIP);
    tap(&mut rt, "model-sheet-tab-favorites");
    assert!(matches!(view(&rt), model::selector::PanelView::Favorites { .. }));
    rt.update_if(|s, _| {
        s.close_model_sheet();
        true
    });
    rt.frame(0.5);
    assert!(!present(&rt, "model-sheet-tab-favorites"), "the sheet closed");
    tap(&mut rt, CHIP);
    assert!(present(&rt, "model-sheet-model-matrix-large"));
}

#[test]
fn a_setup_takes_the_lists_place_and_back_returns_to_it() {
    let mut rt = phone_chat();
    tap(&mut rt, CHIP);
    act(&mut rt, SelectorAct::OpenSetup("gemini".into()));
    assert!(present(&rt, "model-sheet-selector-setup") && !present(&rt, "model-sheet-selector-list"));
    assert!(present(&rt, "model-sheet-tab-gemini") && present(&rt, "model-sheet-selector-strip"), "the providers and the strip stay");
    act(&mut rt, SelectorAct::SetupBack);
    assert!(present(&rt, "model-sheet-model-matrix-large"));

    act(&mut rt, SelectorAct::OpenSetup("gemini".into()));
    tap(&mut rt, "model-sheet-options-more");
    assert!(present(&rt, "model-sheet-opt-mode"), "the options take the setup's place");
    tap(&mut rt, "model-sheet-options-back");
    assert!(present(&rt, "model-sheet-model-matrix-large"));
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
fn the_account_opens_the_accounts_and_switches_for_every_provider() {
    for provider in Provider::ALL {
        let mut rt = phone_chat_with_accounts(provider);
        assert!(
            !rt.elements().iter().any(|e| e.key.as_deref().is_some_and(|k| k.starts_with("composer-chat-chat-1-account"))),
            "the row under the composer has no account chip"
        );
        tap(&mut rt, CHIP);
        let label = label_of(&rt, ACCOUNT).expect("the account");
        assert!(label.starts_with(&format!("{} account: Personal", provider.name())) && label.contains("42% used"), "{label}");
        tap(&mut rt, ACCOUNT);
        assert!(present(&rt, "model-sheet-account-row-follow"), "Follow project comes first");
        tap(&mut rt, "model-sheet-account-row-old");
        assert!(sent(&rt.state, set_account(provider)).is_empty(), "a signed-out account cannot be picked");
        tap(&mut rt, "model-sheet-account-row-work");
        assert_eq!(
            sent(&rt.state, set_account(provider)),
            [json!({ "projectId": "p-a", "sessionId": "chat-1", "accountId": "work", "expectedAccountId": "personal" })]
        );
        assert!(present(&rt, "model-sheet-model-matrix-large"), "the pick goes back to the models");
        assert!(label_of(&rt, ACCOUNT).is_some_and(|l| l.ends_with("Changing account")), "the button waits while the account changes");
        tap(&mut rt, ACCOUNT);
        assert!(!present(&rt, "model-sheet-account-list"));
    }
}

#[test]
fn back_leaves_the_accounts_and_manage_accounts_opens_settings_in_the_sheets_place() {
    let mut rt = phone_chat_with_accounts(Provider::Claude);
    tap(&mut rt, CHIP);
    tap(&mut rt, ACCOUNT);
    assert!(rt.state.session.composer.account_chips.open.is_some());
    let reads = sent(&rt.state, WsRequestType::ListClaudeAccounts).len();
    assert_eq!(reads, 2, "opening the list reads the accounts again");
    act(&mut rt, SelectorAct::Account { provider: "claude", act: AccountAct::Open(false) });
    assert!(rt.state.session.composer.account_chips.open.is_none(), "Back closes the list for the desktop panel too");
    tap(&mut rt, ACCOUNT);
    rt.update_if(|s, _| {
        s.close_model_sheet();
        true
    });
    rt.frame(2.0);
    assert!(rt.state.session.composer.account_chips.open.is_none(), "so does closing the sheet");
    tap(&mut rt, CHIP);
    tap(&mut rt, ACCOUNT);
    tap(&mut rt, "model-sheet-account-manage");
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
    let label = label_of(&rt, ACCOUNT).expect("the account");
    assert!(label.contains("Claude account for this chat only: Work"), "{label}");
    tap(&mut rt, ACCOUNT);
    tap(&mut rt, "model-sheet-account-row-follow");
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
    with_compact(&mut rt);
    tap(&mut rt, CHIP);
    tap(&mut rt, "model-sheet-options-more");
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
    tap(&mut rt, "model-sheet-compact");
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
fn a_finger_on_a_provider_raises_no_keyboard() {
    let mut rt = phone_chat();
    tap(&mut rt, CHIP);
    tap(&mut rt, "model-sheet-tab-gemini");
    assert!(!rt.elements().iter().any(|e| e.focused && e.role == "textbox"), "the search waits for its own tap");
}

/// Opening the sheet to pick a model must not bring the keyboard up over half of it.
#[test]
fn opening_the_sheet_raises_no_keyboard() {
    let mut rt = phone_chat();
    tap(&mut rt, CHIP);
    let fields: Vec<_> = rt.elements().into_iter().filter(|e| e.role == "textbox" && !e.exiting).collect();
    assert!(fields.iter().any(|e| e.key.as_deref().is_some_and(|k| k.starts_with("model-sheet"))), "the sheet has its search field");
    let focused: Vec<_> = fields.iter().filter(|e| e.focused).map(|e| &e.key).collect();
    assert!(focused.is_empty(), "no text field has the focus: {focused:?}");
}

/// Some agents offer Fast mode as a plain yes or no. It is the Fast switch all the same, and the agent gets a real true
/// or false, not a word it would refuse.
#[test]
fn a_yes_or_no_fast_option_is_the_fast_switch_and_sends_true_or_false() {
    for on in [false, true] {
        let mut rt = phone_chat();
        rt.update_if(|s, _| {
            let options = s.session.chat.acp.sessions.get_mut("chat-1").expect("the chat").rest.get_mut("configOptions").expect("options");
            options.as_array_mut().expect("a list").push(json!({ "id": "fast", "name": "Fast mode", "type": "boolean", "currentValue": on }));
            true
        });
        rt.frame(0.1);
        let spec = rt.state.selector_spec(&host(), ui::composer::view::Place::Phone).expect("a selector");
        let section = spec.edit_sections.iter().chain(&spec.rest_sections).find(|s| s.id() == "fast").expect("the Fast option");
        let model::selector::ChoiceSection::Toggle { checked, .. } = section else { panic!("a switch, not {section:?}") };
        assert_eq!(*checked, on, "the switch shows the agent's value");
        tap(&mut rt, CHIP);
        act(&mut rt, SelectorAct::ToggleOption { option_id: "fast".into(), checked: !on });
        assert_eq!(
            sent(&rt.state, WsRequestType::SetConfigOption),
            [json!({ "agentId": "agent-1", "sessionId": "chat-1", "configId": "fast", "valueId": !on })],
            "from {on}"
        );
    }
}
