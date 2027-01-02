use serde_json::json;

use super::*;
use crate::selector::StoredConfig;

fn entry(id: &str, status: AgentStatus) -> SupportedEntry {
    SupportedEntry {
        id: id.to_owned(),
        config_id: format!("acp-registry:{id}"),
        agent_name: format!("Agent {id}"),
        version: String::new(),
        description: String::new(),
        config: None,
        status,
        installable: status == AgentStatus::InstallRequired,
        runtime_launcher: None,
        unavailable_reason: None,
        installed_version: None,
        external_version: None,
    }
}

fn config(id: &str) -> StoredConfig {
    serde_json::from_value(json!({ "id": id, "name": id })).unwrap()
}

#[test]
fn each_status_reads_as_the_react_word() {
    // `ONBOARDING_AGENT_STATUS` in `AgentSetupRow.tsx`.
    let label = |s| word(s).label;
    assert_eq!(label(Status::Ready), "Ready");
    assert_eq!(word(Status::Ready).tone, Tone::Success);
    assert_eq!(word(Status::CheckingSignIn), Word { label: "Checking…".into(), tone: Tone::Muted, pending: true });
    assert_eq!(word(Status::NeedsSignIn), Word { label: "Needs sign-in".into(), tone: Tone::Warning, pending: false });
    assert_eq!(label(Status::Installable), "Not installed");
    assert_eq!(label(Status::ManualInstall), "Not installed");
    assert_eq!(label(Status::NeedsRuntime(Runtime::Npx)), "Needs Node.js");
    assert_eq!(label(Status::NeedsRuntime(Runtime::Uvx)), "Needs uv");
    assert_eq!(word(Status::NeedsRuntime(Runtime::Uvx)).tone, Tone::Warning);
    assert_eq!(word(Status::Unavailable), Word { label: "Not available here".into(), tone: Tone::Muted, pending: false });
}

#[test]
fn the_host_status_and_the_sign_in_read_make_the_setup_status() {
    let ready = entry("claude-acp", AgentStatus::Ready);
    assert_eq!(status(&ready, None), Status::Ready);
    assert_eq!(status(&ready, Some(SignIn::Unconfirmed)), Status::Ready, "unknown is not signed out");
    assert_eq!(status(&ready, Some(SignIn::SignedOut)), Status::NeedsSignIn);
    assert_eq!(status(&ready, Some(SignIn::Checking)), Status::CheckingSignIn);
    assert_eq!(status(&entry("a", AgentStatus::InstallRequired), None), Status::Installable);
    let mut manual = entry("a", AgentStatus::InstallRequired);
    manual.installable = false;
    assert_eq!(status(&manual, None), Status::ManualInstall);
    assert_eq!(status(&entry("a", AgentStatus::ManualInstall), None), Status::ManualInstall);
    assert_eq!(status(&entry("a", AgentStatus::NeedsRuntime), None), Status::NeedsRuntime(Runtime::Npx));
    let mut uv = entry("a", AgentStatus::NeedsRuntime);
    uv.runtime_launcher = Some("uvx".into());
    assert_eq!(status(&uv, None), Status::NeedsRuntime(Runtime::Uvx));
    assert_eq!(status(&entry("a", AgentStatus::Unavailable), None), Status::Unavailable);
}

#[test]
fn the_detail_line_matches_detail_for() {
    let mut e = entry("gemini", AgentStatus::Ready);
    assert_eq!(detail(&e, Status::Ready), "Found on this computer");
    e.runtime_launcher = Some("npx".into());
    assert_eq!(detail(&e, Status::Ready), "Runs with npx");
    e.installed_version = Some("1.2.3".into());
    assert_eq!(detail(&e, Status::Ready), "v1.2.3");
    assert_eq!(detail(&e, Status::CheckingSignIn), "Checking sign-in");
    assert_eq!(detail(&e, Status::NeedsSignIn), "Installed · Not signed in");
    assert_eq!(detail(&e, Status::Installable), "Troupe downloads and installs it");
    assert_eq!(detail(&entry("claude-acp", AgentStatus::InstallRequired), Status::Installable), "Troupe installs it with npm");
    assert_eq!(detail(&e, Status::ManualInstall), "Install it yourself, then check again");
    assert_eq!(detail(&e, Status::NeedsRuntime(Runtime::Npx)), "Install Node.js, then restart Troupe");
    assert_eq!(detail(&e, Status::NeedsRuntime(Runtime::Uvx)), "Install uv, then restart Troupe");
    assert_eq!(detail(&e, Status::Unavailable), "Not offered for this system");
}

#[test]
fn each_status_but_ready_carries_its_one_action() {
    assert_eq!(action(Status::Installable, false, false), Some(Action::Install));
    assert_eq!(action(Status::Installable, true, false), None, "Install hides while the install runs");
    assert_eq!(action(Status::NeedsSignIn, false, true), Some(Action::SignIn));
    assert_eq!(action(Status::NeedsSignIn, false, false), None, "no default account to sign in");
    assert_eq!(action(Status::NeedsRuntime(Runtime::Npx), false, false), Some(Action::GetRuntime(Runtime::Npx)));
    assert_eq!(action(Status::ManualInstall, false, false), Some(Action::HowToInstall));
    assert_eq!(action(Status::Ready, false, true), None);
    assert_eq!(action(Status::Unavailable, false, true), None);
    assert_eq!(Action::Install.label(), "Install");
    assert_eq!(Action::SignIn.label(), "Sign in");
    assert_eq!(Action::GetRuntime(Runtime::Npx).label(), "Get Node.js");
    assert_eq!(Action::GetRuntime(Runtime::Uvx).label(), "Get uv");
    assert_eq!(Action::HowToInstall.label(), "How to install");
    assert_eq!(Runtime::Npx.help_url(), "https://nodejs.org/en/download");
    assert_eq!(Runtime::Uvx.help_url(), "https://docs.astral.sh/uv/getting-started/installation/");
}

#[test]
fn the_manual_install_guide_names_the_command_or_claudes_reason() {
    let e = entry("cursor", AgentStatus::ManualInstall);
    assert_eq!(manual_guide(&e, Some("cursor-agent")), "Install Agent cursor from its vendor, then make sure `cursor-agent` is on your PATH.");
    assert_eq!(manual_guide(&e, None), "Install Agent cursor from its vendor, then check again.");
    let mut claude = entry("claude-acp", AgentStatus::ManualInstall);
    claude.unavailable_reason = Some("Install Claude Code CLI from Anthropic.".into());
    assert_eq!(manual_guide(&claude, Some("claude")), "Install Claude Code CLI from Anthropic.");
    let catalog = json!({
        "host": { "os": "linux", "arch": "x86_64" },
        "agents": [{ "id": "cursor", "distribution": { "binary": { "linux-x86_64": { "cmd": "cursor-agent", "args": ["acp"] } } } }],
    });
    assert_eq!(manual_command(&e, Some(&catalog)).as_deref(), Some("cursor-agent"));
    assert_eq!(manual_command(&e, None), None);
}

#[test]
fn the_short_list_is_the_preferred_agents_then_owned_ready_ones() {
    let mut owned = entry("zeta", AgentStatus::Ready);
    owned.installed_version = Some("1".into());
    let mut saved = entry("saved", AgentStatus::Ready);
    saved.config = Some(config("acp-registry:saved"));
    let mut custom = entry("mine", AgentStatus::Ready);
    custom.config = Some(config("my-agent"));
    let entries = vec![
        entry("other", AgentStatus::Ready),
        owned,
        entry("claude-acp", AgentStatus::InstallRequired),
        saved,
        entry("codex-acp", AgentStatus::Ready),
        custom,
    ];
    let (first, rest) = featured(&entries, &["acp-registry:saved".to_owned()]);
    let ids = |ix: &[usize]| ix.iter().map(|&i| entries[i].id.as_str()).collect::<Vec<_>>();
    assert_eq!(ids(&first), ["codex-acp", "claude-acp", "zeta", "saved", "mine"]);
    assert_eq!(ids(&rest), ["other"]);
    assert_eq!(toggle_label(false, entries.len()), "Show all 6 agents");
    assert_eq!(toggle_label(true, entries.len()), "Show fewer agents");
}

#[test]
fn the_pick_falls_back_to_the_preferred_ready_agent() {
    let entries = [entry("other", AgentStatus::Ready), entry("claude-acp", AgentStatus::Ready)];
    let ready: Vec<&SupportedEntry> = entries.iter().collect();
    assert_eq!(chosen(&ready, None).map(|e| e.id.as_str()), Some("claude-acp"));
    assert_eq!(chosen(&ready, Some("acp-registry:other")).map(|e| e.id.as_str()), Some("other"));
    assert_eq!(chosen(&ready, Some("acp-registry:gone")).map(|e| e.id.as_str()), Some("claude-acp"));
    assert_eq!(chosen(&[], Some("acp-registry:other")), None);
    assert_eq!(heading(true, 0), "Looking for agents…");
    assert_eq!(heading(false, 2), "Found 2 ready on this computer");
}

#[test]
fn crew_calls_an_ai_ready_only_when_its_sign_in_was_read() {
    let label = |status, sign_in| crew_word(status, sign_in).map(|w| w.label);
    assert_eq!(label(Status::Ready, Some(SignIn::Ready)).as_deref(), Some("Ready"));
    for unread in [None, Some(SignIn::Unconfirmed)] {
        assert_eq!(label(Status::Ready, unread), None);
        let detail = crew_detail("codex-acp", Status::Ready, unread, Some("dina@kopiarunika.id"));
        assert_eq!(detail.as_deref(), Some("Troupe can't see if you're signed in"));
    }
    assert_eq!(label(Status::NeedsSignIn, Some(SignIn::SignedOut)).as_deref(), Some("Needs sign-in"));
    for missing in [Status::Installable, Status::ManualInstall, Status::NeedsRuntime(Runtime::Npx), Status::Unavailable] {
        assert_eq!(label(missing, None).as_deref(), Some("Not set up"));
    }
}

#[test]
fn a_crew_row_says_who_is_signed_in_or_which_plan_it_uses() {
    let ready = |account| crew_detail("claude-acp", Status::Ready, Some(SignIn::Ready), account);
    assert_eq!(ready(Some("dina@kopiarunika.id")).as_deref(), Some("dina@kopiarunika.id"));
    assert_eq!(ready(Some("Default")).as_deref(), Some("Uses your Claude plan"));
    assert_eq!(crew_detail("codex-acp", Status::Installable, None, None).as_deref(), Some("Uses your ChatGPT plan"));
    assert_eq!(crew_detail("opencode", Status::Installable, None, None), None);
}

#[test]
fn why_is_there_only_when_troupe_cannot_do_it() {
    assert_eq!(
        crew_why("Gemini", Status::NeedsRuntime(Runtime::Npx)).as_deref(),
        Some("Gemini needs Node.js, which is free. Install it on your computer, then restart Troupe.")
    );
    assert!(crew_why("Cursor", Status::ManualInstall).is_some_and(|why| why.contains("press Check again")));
    assert!(crew_why("Cursor", Status::Unavailable).is_some());
    for fine in [Status::Ready, Status::CheckingSignIn, Status::NeedsSignIn, Status::Installable] {
        assert_eq!(crew_why("Claude", fine), None);
    }
}

#[test]
fn crews_list_is_the_users_own_then_three_then_the_rest() {
    let entries = [
        entry("amp", AgentStatus::ManualInstall),
        entry("codex-acp", AgentStatus::Ready),
        entry("gemini", AgentStatus::InstallRequired),
        entry("claude-acp", AgentStatus::InstallRequired),
        entry("opencode", AgentStatus::InstallRequired),
        entry("saved", AgentStatus::Ready),
    ];
    let ids = |ix: &[usize]| ix.iter().map(|&i| entries[i].id.clone()).collect::<Vec<_>>();
    let yours = |e: &SupportedEntry| ["codex-acp", "saved"].contains(&e.id.as_str());
    let list = crew_list(&entries, yours, |e| e.id == "saved");
    assert_eq!(ids(&list.yours), ["saved", "codex-acp"], "the one signed in for sure is first");
    assert_eq!(ids(&list.suggested), ["claude-acp", "gemini"]);
    assert_eq!(ids(&list.other), ["opencode", "amp"], "what Troupe can set up is first");
    let nobody = crew_list(&entries, |_| false, |_| false);
    assert_eq!(ids(&nobody.suggested), ["claude-acp", "codex-acp", "gemini"]);
}

#[test]
fn the_crew_starts_on_the_pick_or_the_first_of_the_users_own() {
    let entries = [entry("codex-acp", AgentStatus::Ready), entry("claude-acp", AgentStatus::Ready)];
    let ready: Vec<&SupportedEntry> = entries.iter().collect();
    let id = |e: Option<&SupportedEntry>| e.map(|e| e.id.clone());
    assert_eq!(id(crew_chosen(&ready, Some(ready[1]), None)).as_deref(), Some("claude-acp"));
    assert_eq!(id(crew_chosen(&ready, Some(ready[1]), Some("acp-registry:codex-acp"))).as_deref(), Some("codex-acp"), "the user's pick wins");
    assert_eq!(id(crew_chosen(&ready[1..], Some(ready[1]), Some("acp-registry:codex-acp"))).as_deref(), Some("claude-acp"), "not while it is not ready");
    assert_eq!(id(crew_chosen(&ready, None, None)), None);
}

#[test]
fn crew_calls_an_ai_by_the_name_people_know() {
    assert_eq!(crew_name("acp-registry:claude-acp", "Claude Agent"), "Claude");
    assert_eq!(crew_name("codex-acp", "Codex CLI"), "ChatGPT");
    assert_eq!(crew_name("acp-registry:gemini", "Gemini CLI"), "Gemini");
    assert_eq!(crew_name("custom:mine", "Fake Longrun"), "Fake Longrun");
}

#[test]
fn pi_without_its_cli_says_how_to_install_it() {
    let catalog = json!({ "host": { "os": "linux", "arch": "x86_64" }, "agents": [
        { "id": "pi-acp", "name": "pi ACP", "status": "manual-install", "distribution": { "npx": { "package": "pi-acp@0.0.36" } } }
    ]});
    let entries = crate::selector::resolve_catalog_entries(Some(&catalog), &[]);
    let e = &entries[0];
    assert_eq!(status(e, None), Status::ManualInstall);
    assert_eq!(action(status(e, None), false, false), Some(Action::HowToInstall));
    assert_eq!(detail(e, Status::ManualInstall), "Needs Pi 0.99 or later");
    assert_eq!(manual_command(e, Some(&catalog)), None);
    assert_eq!(manual_guide(e, None), install_guide(e).unwrap().text);
    assert_eq!(featured(&entries, &[]), (vec![0], vec![]));
}

#[test]
fn a_detected_cli_without_a_version_is_featured() {
    let catalog = json!({ "host": { "os": "linux", "arch": "x86_64", "runtimes": {} }, "agents": [
        { "id": "antigravity-acp", "name": "Antigravity", "status": "ready", "version": "1.6.2",
          "installed": { "command": "/usr/local/bin/agy", "args": ["acp"] }, "distribution": { "binary": {} } },
        { "id": "runner", "name": "Runner", "status": "ready", "distribution": { "npx": { "package": "runner" } } },
        { "id": "python", "name": "Python", "status": "ready", "distribution": { "uvx": { "package": "python" } } },
        { "id": "absent", "name": "Absent", "status": "install-required", "distribution": { "binary": {} } },
    ] });
    let entries = crate::selector::resolve_catalog_entries(Some(&catalog), &[]);
    let (first, rest) = featured(&entries, &[]);
    let ids = |ix: &[usize]| ix.iter().map(|&i| entries[i].id.as_str()).collect::<Vec<_>>();
    assert_eq!(ids(&first), ["antigravity-acp"]);
    assert_eq!(ids(&rest), ["runner", "python", "absent"], "agents that only run through a package runner stay hidden");
}
