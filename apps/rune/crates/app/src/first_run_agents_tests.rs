//! Onboarding's "Check your agents" against `AgentsStep.tsx:104-135` and `AgentSetupRow.tsx`.

use client::ws::Command;
use model::settings::accounts::Provider;
use model::setup::{PRIVACY_STEP, PROJECT_STEP};
use rune::{Env, Runtime};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

use crate::tests::{present, tap};
use crate::{State, view};

fn catalog() -> Value {
    json!({
        "host": { "os": "linux", "arch": "x86_64", "runtimes": {} },
        "agents": [
            { "id": "codex-acp", "name": "Codex", "status": "install-required",
              "distribution": { "binary": { "linux-x86_64": { "archive": "https://example.com/codex.tar.gz", "cmd": "codex-acp" } } } },
            { "id": "claude-acp", "name": "Claude Agent", "status": "ready",
              "installed": { "command": "/bin/claude", "args": [], "version": "0.9.0" },
              "distribution": { "npx": { "package": "@anthropic/claude-agent" } } },
            { "id": "gemini", "name": "Gemini CLI", "status": "needs-runtime",
              "distribution": { "npx": { "package": "@google/gemini-cli" } } },
            { "id": "cursor", "name": "Cursor", "status": "manual-install",
              "distribution": { "binary": { "linux-x86_64": { "cmd": "cursor-agent" } } } },
            { "id": "opencode", "name": "OpenCode", "status": "unavailable", "distribution": {} },
            { "id": "pi-other", "name": "Other Agent", "status": "ready",
              "distribution": { "npx": { "package": "other-agent" } } },
        ],
    })
}

fn signed_out_claude() -> Value {
    json!({ "defaultAccountId": "a1", "accounts": [{ "id": "a1", "name": "Work", "signedIn": false }] })
}

/// Onboarding on its agents step, with the catalog out (`checking`) and nothing listed yet.
fn on_agents_step() -> State {
    let mut s = crate::tests::connected();
    s.first_run.latched = Some(model::setup::Decision::Show);
    s.onboarding_step(1);
    s.first_run.agents_step.checking = true;
    s
}

fn texts(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect()
}

fn shows(rt: &Runtime<State>, words: &str) -> bool {
    texts(rt).iter().any(|t| t == words)
}

fn runtime(s: State) -> Runtime<State> {
    let mut rt = Runtime::new(s, view, (1280.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    rt
}

#[test]
fn the_step_says_it_is_looking_until_the_catalog_answers() {
    let rt = runtime(on_agents_step());
    assert!(present(&rt, "onboarding-agents"), "the agents step shows");
    assert!(shows(&rt, "Looking for agents…"));
    assert!(shows(&rt, "Looking for agents on this computer"));
    assert!(shows(&rt, "Checking…"));
    assert!(!shows(&rt, "Set up later"), "no Set up later while checking");
    let mut s = on_agents_step();
    s.acp_catalog_fetched(Ok(catalog()));
    assert!(!s.first_run.agents_step.checking);
}

#[test]
fn the_footer_stays_inside_a_phone() {
    // No agent is ready, so the footer also says why Continue is off.
    let mut none_ready = catalog();
    none_ready["agents"].as_array_mut().expect("agents").retain(|a| a["status"] != "ready");
    let mut s = on_agents_step();
    s.acp_catalog_fetched(Ok(none_ready));
    let mut rt = Runtime::new(s, view, (390.0, 844.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    assert!(shows(&rt, "Install or sign in to one agent to continue"));
    for key in ["onboarding-back", "onboarding-later", "onboarding-continue"] {
        let [x, _, w, _] = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).expect(key).rect;
        assert!(x >= 24.0 && x + w <= 366.0, "{key} spans {x}..{} in a 390 px window with 24 px padding", x + w);
    }
}

#[test]
fn every_agent_that_is_not_ready_shows_its_status_and_action() {
    let mut s = on_agents_step();
    s.acp_catalog_fetched(Ok(catalog()));
    s.account_group_mut(Provider::Claude).snapshot = Some(signed_out_claude());
    let mut rt = runtime(s);
    let words = texts(&rt);
    for expected in [
        "Found 1 ready on this computer",
        "Check again",
        // Codex: the host installs it.
        "Not installed",
        "Troupe downloads and installs it",
        "Install",
        // Claude: installed, signed out.
        "Needs sign-in",
        "Installed · Not signed in",
        "Sign in",
        // Gemini: no Node.js.
        "Needs Node.js",
        "Install Node.js, then restart Troupe",
        "Get Node.js",
        // Cursor: the user installs it.
        "Install it yourself, then check again",
        "How to install",
        // OpenCode.
        "Not available here",
        "Not offered for this system",
        "Show all 6 agents",
    ] {
        assert!(words.iter().any(|w| w == expected), "missing {expected:?} in {words:?}");
    }
    assert!(!present(&rt, "agent-pi-other"), "an agent off the short list waits behind Show all");
    tap(&mut rt, "onboarding-agent-action-cursor");
    assert!(shows(&rt, "Install Cursor from its vendor, then make sure `cursor-agent` is on your PATH."));
    tap(&mut rt, "onboarding-show-all");
    assert!(present(&rt, "agent-pi-other"));
    assert!(shows(&rt, "Show fewer agents"));
    assert!(shows(&rt, "Continue with Other Agent"), "the ready agent is the pick");
}

#[test]
fn sign_in_opens_the_accounts_sign_in_for_the_default_account() {
    let mut s = on_agents_step();
    s.acp_catalog_fetched(Ok(catalog()));
    s.account_group_mut(Provider::Codex).snapshot = Some(json!({ "defaultAccountId": "c1", "accounts": [{ "id": "c1", "name": "Home", "signedIn": false }] }));
    s.account_group_mut(Provider::Claude).snapshot = Some(signed_out_claude());
    let mut rt = runtime(s);
    tap(&mut rt, "onboarding-agent-action-claude-acp");
    let add = rt.state.accounts_ui.add.as_ref().expect("Claude signs in through the link step");
    assert_eq!(add.account.as_ref().map(|a| a.id.as_str()), Some("a1"));
}

#[test]
fn install_runs_on_the_host_and_reads_the_catalog_again() {
    let mut s = on_agents_step();
    s.acp_catalog_fetched(Ok(catalog()));
    let mut rt = runtime(s);
    tap(&mut rt, "onboarding-agent-action-codex-acp");
    assert!(shows(&rt, "Installing…"));
    assert!(!present(&rt, "onboarding-agent-action-codex-acp"), "Install hides while it runs");
    let sent = rt.state.session.sync.sent.iter().filter(|c| matches!(c, Command::Call { kind: WsRequestType::InstallAcpAgent, payload, .. } if payload["agentId"] == "codex-acp")).count();
    assert_eq!(sent, 1);
    rt.update_if(|s, _| {
        s.onboarding_installed("codex-acp", Err(WsError { code: "install_failed".into(), message: "disk full".into(), details: None }));
        true
    });
    rt.frame(0.05);
    assert!(rt.state.first_run.agents_step.busy.is_empty());
    assert!(present(&rt, "onboarding-agent-action-codex-acp"), "Install comes back after a failure");
    assert!(rt.state.toasts.visible().iter().any(|t| t.title == "Could not install Codex: disk full"));
    // `App.tsx` mounts the Toaster outside the router, so the toast draws over onboarding.
    assert!(present(&rt, "toaster"), "the toaster draws over the onboarding screen");
    assert!(shows(&rt, "Could not install Codex: disk full"));
}

#[test]
fn check_again_reads_every_account_list() {
    let mut s = on_agents_step();
    s.acp_catalog_fetched(Ok(catalog()));
    s.session.sync.sent.clear();
    let mut rt = runtime(s);
    tap(&mut rt, "onboarding-check-again");
    let lists = rt
        .state
        .session.sync
        .sent
        .iter()
        .filter(|c| matches!(c, Command::Call { kind: WsRequestType::ListClaudeAccounts | WsRequestType::ListCodexAccounts | WsRequestType::ListAntigravityAccounts, .. }))
        .count();
    assert_eq!(lists, 3);
}

#[test]
fn with_no_ready_agent_the_step_offers_set_up_later() {
    let mut s = on_agents_step();
    let mut only_codex = catalog();
    only_codex["agents"].as_array_mut().unwrap().truncate(1);
    s.acp_catalog_fetched(Ok(only_codex));
    let mut rt = runtime(s);
    assert!(shows(&rt, "Found 0 ready on this computer"));
    assert!(shows(&rt, "Install or sign in to one agent to continue"));
    assert!(shows(&rt, "Continue"));
    assert!(!present(&rt, "onboarding-show-all"), "no toggle when every agent is on the short list");
    tap(&mut rt, "onboarding-later");
    assert_eq!(rt.state.first_run.step, PRIVACY_STEP);
    assert_eq!(rt.state.first_run.agent, None);
}

/// The saved agent list read back empty, so the step may write it.
fn agents_read_empty(s: &mut State) {
    s.call(WsRequestType::StoreRead, json!({ "key": "shared/lww/acp/agents" }), crate::sync::Pending::ReadAgents(None));
    let read = s
        .session.sync
        .sent
        .iter()
        .rev()
        .find_map(|c| match c {
            Command::Call { call, kind: WsRequestType::StoreRead, payload, .. } if payload["key"] == "shared/lww/acp/agents" => Some(*call),
            _ => None,
        })
        .expect("the configs are read");
    s.apply(client::ws::Output::Reply { call: read, result: Ok(Some(json!({ "revision": 1, "value": { "_version": 1, "data": [] } }))) });
}

fn agent_writes(s: &State) -> Vec<Value> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { kind: WsRequestType::StoreWrite, payload, .. } if payload["key"] == "shared/lww/acp/agents" => Some(payload.clone()),
            _ => None,
        })
        .collect()
}

fn codex_ready_catalog() -> Value {
    json!({
        "host": { "os": "linux", "arch": "x86_64", "runtimes": {} },
        "agents": [{ "id": "codex-acp", "name": "Codex", "status": "ready",
                     "distribution": { "npx": { "package": "@zed-industries/codex-acp" } } }],
    })
}

/// `AgentSetupRow.tsx:152`: Codex and Antigravity sign in through their saved launch config,
/// so a catalog-only Codex is saved before its sign-in dialog opens.
#[test]
fn sign_in_saves_a_catalog_only_codex_before_its_dialog_opens() {
    let mut s = on_agents_step();
    agents_read_empty(&mut s);
    s.acp_catalog_fetched(Ok(codex_ready_catalog()));
    s.account_group_mut(Provider::Codex).snapshot = Some(json!({ "defaultAccountId": "c1", "accounts": [{ "id": "c1", "name": "Home", "signedIn": false }] }));
    let mut rt = runtime(s);
    assert!(rt.state.session.composer.agents.is_empty());
    tap(&mut rt, "onboarding-agent-action-codex-acp");
    assert!(rt.state.session.composer.agents.iter().any(|a| a.id == "acp-registry:codex-acp"), "the config is saved first");
    assert_eq!(agent_writes(&rt.state).len(), 1);
    assert!(rt.state.accounts_ui.sign_in.is_none(), "the dialog waits for the write, as React awaits the save");
    let call = agent_write_call(&rt.state);
    reply_to(&mut rt, call, Ok(json!({ "revision": 2 })));
    assert!(rt.state.accounts_ui.sign_in.is_some(), "then the Codex sign-in opens");
}

/// A failed save keeps the sign-in closed: `AgentSetupRow` toasts "Could not start sign-in".
#[test]
fn a_failed_save_keeps_the_codex_sign_in_closed() {
    let mut s = on_agents_step();
    agents_read_empty(&mut s);
    s.acp_catalog_fetched(Ok(codex_ready_catalog()));
    s.account_group_mut(Provider::Codex).snapshot = Some(json!({ "defaultAccountId": "c1", "accounts": [{ "id": "c1", "name": "Home", "signedIn": false }] }));
    let mut rt = runtime(s);
    tap(&mut rt, "onboarding-agent-action-codex-acp");
    let call = agent_write_call(&rt.state);
    reply_to(&mut rt, call, Err(WsError { code: "IO".into(), message: "disk full".into(), details: None }));
    assert!(rt.state.accounts_ui.sign_in.is_none(), "no sign-in without its saved config");
    assert!(rt.state.session.composer.agents.is_empty(), "the optimistic config rolls back");
    assert!(rt.state.toasts.visible().iter().any(|t| t.title == "Could not start sign-in: disk full"));
}

fn agent_write_call(s: &State) -> u64 {
    s.session.sync
        .sent
        .iter()
        .rev()
        .find_map(|c| match c {
            Command::Call { call, kind: WsRequestType::StoreWrite, payload, .. } if payload["key"] == "shared/lww/acp/agents" => Some(*call),
            _ => None,
        })
        .expect("an acp/agents write")
}

fn reply_to(rt: &mut Runtime<State>, call: u64, result: Result<Value, WsError>) {
    rt.update_if(move |s, _| {
        s.apply(client::ws::Output::Reply { call, result: result.map(Some) });
        true
    });
    rt.frame(0.05);
}

/// `land-onboarding.ts`: the chosen agent is saved and remembered before the launcher opens.
#[test]
fn landing_saves_and_remembers_a_catalog_only_pick() {
    let mut s = on_agents_step();
    agents_read_empty(&mut s);
    s.acp_catalog_fetched(Ok(codex_ready_catalog()));
    let codex = s.account_group_mut(Provider::Codex);
    codex.loading = false;
    codex.snapshot = Some(json!({ "defaultAccountId": "c1", "accounts": [{ "id": "c1", "name": "Home", "signedIn": true }] }));
    let mut rt = runtime(s);
    assert!(shows(&rt, "Continue with Codex"));
    tap(&mut rt, "onboarding-continue");
    assert_eq!(rt.state.first_run.step, PRIVACY_STEP);
    rt.update_if(|s, _| {
        s.finish_onboarding(None);
        true
    });
    assert!(rt.state.session.composer.agents.iter().any(|a| a.id == "acp-registry:codex-acp"), "the pick is saved");
    assert_eq!(rt.state.session.composer.picked, None, "remembered only once the save lands, as React awaits it");
    let call = agent_write_call(&rt.state);
    reply_to(&mut rt, call, Ok(json!({ "revision": 2 })));
    assert_eq!(rt.state.session.composer.picked.as_deref(), Some("acp-registry:codex-acp"), "and remembered for new chats");
    let remembered = rt.state.session.sync.sent.iter().any(|c| {
        matches!(c, Command::Call { kind: WsRequestType::StoreWrite, payload, .. }
            if payload["key"].as_str().is_some_and(|k| k.ends_with("agents/last-selected")) && payload.to_string().contains("acp-registry:codex-acp"))
    });
    assert!(remembered, "agents/last-selected names the pick");
}

/// A Codex sign-in started from the agents step can ask for a browser or device-code step;
/// that prompt draws over onboarding, as `BrowserAuthDialogHost` does outside the router.
#[test]
fn an_agent_sign_in_prompt_draws_over_onboarding() {
    let mut s = on_agents_step();
    s.session.chat.acp.pending_sign_in.insert("agent-1".into(), json!({ "kind": "browser", "url": "https://login.example/a" }));
    let rt = runtime(s);
    assert!(present(&rt, "onboarding-agents"));
    assert!(present(&rt, "browser-body"), "the sign-in prompt shows over the step");
}

/// `landOnboarding`: a failed save is logged, onboarding still finishes, and nothing is
/// remembered, so new chats do not point at a config that was rolled back.
#[test]
fn a_failed_landing_save_remembers_nothing_and_still_finishes() {
    let mut s = on_agents_step();
    agents_read_empty(&mut s);
    s.acp_catalog_fetched(Ok(codex_ready_catalog()));
    let codex = s.account_group_mut(Provider::Codex);
    codex.loading = false;
    codex.snapshot = Some(json!({ "defaultAccountId": "c1", "accounts": [{ "id": "c1", "name": "Home", "signedIn": true }] }));
    let mut rt = runtime(s);
    tap(&mut rt, "onboarding-continue");
    rt.update_if(|s, _| {
        s.finish_onboarding(None);
        true
    });
    let call = agent_write_call(&rt.state);
    reply_to(&mut rt, call, Err(WsError { code: "IO".into(), message: "disk full".into(), details: None }));
    assert!(!rt.state.onboarding_shown(), "onboarding still finishes");
    assert!(rt.state.session.composer.agents.is_empty(), "the config rolls back");
    assert_eq!(rt.state.session.composer.picked, None, "and no rolled-back agent is remembered");
    let remembered = rt.state.session.sync.sent.iter().any(|c| {
        matches!(c, Command::Call { kind: WsRequestType::StoreWrite, payload, .. }
            if payload["key"].as_str().is_some_and(|k| k.ends_with("agents/last-selected")))
    });
    assert!(!remembered, "agents/last-selected is not written");
}

/// A second Sign in while the save is out must not open the dialog early through the
/// optimistic config; a failed write then leaves it closed.
#[test]
fn a_second_sign_in_click_waits_for_the_same_save() {
    let mut s = on_agents_step();
    agents_read_empty(&mut s);
    s.acp_catalog_fetched(Ok(codex_ready_catalog()));
    s.account_group_mut(Provider::Codex).snapshot = Some(json!({ "defaultAccountId": "c1", "accounts": [{ "id": "c1", "name": "Home", "signedIn": false }] }));
    let mut rt = runtime(s);
    tap(&mut rt, "onboarding-agent-action-codex-acp");
    tap(&mut rt, "onboarding-agent-action-codex-acp");
    assert!(rt.state.accounts_ui.sign_in.is_none(), "the second click waits too");
    assert_eq!(agent_writes(&rt.state).len(), 1, "one save");
    let call = agent_write_call(&rt.state);
    reply_to(&mut rt, call, Err(WsError { code: "IO".into(), message: "disk full".into(), details: None }));
    assert!(rt.state.accounts_ui.sign_in.is_none(), "no sign-in without its saved config");
}

/// `landOnboarding` awaits the save before it leaves onboarding, so the launcher never opens
/// on another agent while the chosen one is still being saved.
#[test]
fn landing_waits_for_the_save_before_opening_the_launcher() {
    let mut s = on_agents_step();
    agents_read_empty(&mut s);
    // An agent the user already had: the launcher would start it if it opened too early.
    s.agents_loaded(Some(json!([{ "id": "older", "name": "Older", "command": "older" }])));
    s.session.composer.picked = Some("older".into());
    s.acp_catalog_fetched(Ok(codex_ready_catalog()));
    let codex = s.account_group_mut(Provider::Codex);
    codex.loading = false;
    codex.snapshot = Some(json!({ "defaultAccountId": "c1", "accounts": [{ "id": "c1", "name": "Home", "signedIn": true }] }));
    let mut rt = runtime(s);
    rt.update_if(|s, _| {
        s.first_run.agent = Some("acp-registry:codex-acp".into());
        s.onboarding_step(PROJECT_STEP);
        s.finish_onboarding(None);
        true
    });
    assert!(rt.state.onboarding_shown(), "onboarding stays until the save answers");
    assert!(rt.state.first_run.landing, "its buttons are off meanwhile");
    assert_eq!(rt.state.session.composer.picked.as_deref(), Some("older"));
    let call = agent_write_call(&rt.state);
    reply_to(&mut rt, call, Ok(json!({ "revision": 2 })));
    assert!(!rt.state.onboarding_shown(), "then it lands");
    assert_eq!(rt.state.session.composer.picked.as_deref(), Some("acp-registry:codex-acp"), "on the chosen agent");
}

/// `ProjectStep.tsx`: Back is off while landing (`disabled={busy}`), so the pick cannot change
/// while its save is out.
#[test]
fn back_is_off_while_the_landing_waits_for_its_save() {
    let mut s = on_agents_step();
    agents_read_empty(&mut s);
    s.acp_catalog_fetched(Ok(codex_ready_catalog()));
    let codex = s.account_group_mut(Provider::Codex);
    codex.loading = false;
    codex.snapshot = Some(json!({ "defaultAccountId": "c1", "accounts": [{ "id": "c1", "name": "Home", "signedIn": true }] }));
    let mut rt = runtime(s);
    tap(&mut rt, "onboarding-continue");
    rt.update_if(|s, _| {
        s.onboarding_step(PROJECT_STEP);
        s.finish_onboarding(None);
        true
    });
    rt.frame(0.05);
    tap(&mut rt, "onboarding-back");
    assert_eq!(rt.state.first_run.step, PROJECT_STEP, "Back does nothing while landing");
    let call = agent_write_call(&rt.state);
    reply_to(&mut rt, call, Ok(json!({ "revision": 2 })));
    assert!(!rt.state.onboarding_shown());
    assert_eq!(rt.state.session.composer.picked.as_deref(), Some("acp-registry:codex-acp"));
}

const PI_COMMAND: &str = "npm install -g --ignore-scripts @earendil-works/pi-coding-agent";

fn pi_catalog(status: &str) -> Value {
    json!({ "host": { "os": "linux", "arch": "x86_64", "runtimes": {} }, "agents": [
        { "id": "pi-acp", "name": "pi ACP", "version": "0.0.36", "status": status, "distribution": { "npx": { "package": "pi-acp@0.0.36" } } }
    ]})
}

#[test]
fn pi_without_its_cli_shows_how_to_install_it_and_checks_again() {
    let mut s = on_agents_step();
    s.session.host = Some(crate::host::Host::quiet());
    s.acp_catalog_fetched(Ok(pi_catalog("manual-install")));
    let mut rt = runtime(s);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    assert!(shows(&rt, "Needs Pi 0.99 or later"));
    assert!(!present(&rt, "onboarding-guide-pi-acp"));
    crate::tests::tap_settled(&mut rt, "onboarding-agent-action-pi-acp");
    assert!(texts(&rt).iter().any(|t| t.contains(PI_COMMAND) && t.contains("https://pi.dev")));
    tap(&mut rt, "onboarding-guide-pi-acp-copy");
    assert_eq!(clipboard.text().as_deref().map(String::as_str), Some(PI_COMMAND));
    tap(&mut rt, "onboarding-guide-pi-acp-link");
    assert!(rt.take_url_requests().iter().any(|url| url.starts_with("https://pi.dev")));
    rt.update_if(|s, _| {
        s.session.sync.sent.clear();
        true
    });
    tap(&mut rt, "onboarding-check-again");
    assert!(rt.state.session.sync.sent.iter().any(|c| matches!(c, Command::Call { kind: WsRequestType::ListAcpCatalog, payload, .. } if *payload == json!({ "refresh": true }))));
    assert!(rt.state.first_run.agents_step.checking);
    rt.update_if(|s, _| {
        s.acp_catalog_fetched(Ok(pi_catalog("ready")));
        true
    });
    rt.frame(0.05);
    assert!(shows(&rt, "Continue with pi ACP"));
    assert!(!present(&rt, "onboarding-guide-pi-acp"));
}
