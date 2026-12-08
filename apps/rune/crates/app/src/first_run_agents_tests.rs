//! Onboarding's "Check your agents" against `AgentsStep.tsx:104-135` and `AgentSetupRow.tsx`.

use client::ws::Command;
use model::settings::accounts::Provider;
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
    let sent = rt.state.sync.sent.iter().filter(|c| matches!(c, Command::Call { kind: WsRequestType::InstallAcpAgent, payload, .. } if payload["agentId"] == "codex-acp")).count();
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
    s.sync.sent.clear();
    let mut rt = runtime(s);
    tap(&mut rt, "onboarding-check-again");
    let lists = rt
        .state
        .sync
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
    assert_eq!(rt.state.first_run.step, 2);
    assert_eq!(rt.state.first_run.agent, None);
}
