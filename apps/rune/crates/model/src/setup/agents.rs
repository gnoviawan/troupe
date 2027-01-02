//! Onboarding's "Check your agents" step (`onboarding/AgentsStep.tsx`, `AgentSetupRow.tsx` and
//! `lib/agents/agent-setup.ts`): what each catalog agent still needs before a chat can start on
//! it, the word and the line of detail its row shows, the one action that moves it toward
//! ready, and the short list the step shows before "Show all". Pure: the app reads the catalog
//! and the account lists and draws.

use serde_json::Value;

use crate::selector::entries::install_guide;
use crate::selector::{AgentStatus, SupportedEntry};
use crate::settings::agents::{Derived, RegistryAgent, derive_agent_config, is_custom, platform_arch};

/// `PREFERRED_DEFAULT_ACP_AGENT_IDS`: the featured agents, in order.
pub const PREFERRED: [&str; 6] = ["codex-acp", "claude-acp", "gemini", "cursor", "opencode", "pi-acp"];

/// `AgentSignIn`: the default account's login for the agents whose login is readable without
/// spawning them. `None` (no account list, or a list that failed) is not signed out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignIn {
    Checking,
    Ready,
    SignedOut,
    Unconfirmed,
}

/// The package runner a `needs-runtime` agent is missing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Runtime {
    Npx,
    Uvx,
}

impl Runtime {
    /// `runtimeName`.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Npx => "Node.js",
            Self::Uvx => "uv",
        }
    }

    /// `RUNTIME_HELP_URLS`.
    #[must_use]
    pub fn help_url(self) -> &'static str {
        match self {
            Self::Npx => "https://nodejs.org/en/download",
            Self::Uvx => "https://docs.astral.sh/uv/getting-started/installation/",
        }
    }
}

/// `AgentSetupStatus`: only `Ready` can be picked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Ready,
    CheckingSignIn,
    NeedsSignIn,
    /// The host can install it: the Install action works.
    Installable,
    /// The user installs it from the vendor.
    ManualInstall,
    NeedsRuntime(Runtime),
    Unavailable,
}

/// `agentSetupStatus`: the host status plus the sign-in read. `Unconfirmed` counts as ready.
#[must_use]
pub fn status(entry: &SupportedEntry, sign_in: Option<SignIn>) -> Status {
    match entry.status {
        AgentStatus::Ready => match sign_in {
            Some(SignIn::SignedOut) => Status::NeedsSignIn,
            Some(SignIn::Checking) => Status::CheckingSignIn,
            _ => Status::Ready,
        },
        AgentStatus::InstallRequired if entry.installable => Status::Installable,
        AgentStatus::InstallRequired | AgentStatus::ManualInstall => Status::ManualInstall,
        // A managed npm agent such as Claude reports no launcher and needs Node.js.
        AgentStatus::NeedsRuntime => Status::NeedsRuntime(if entry.runtime_launcher.as_deref() == Some("uvx") { Runtime::Uvx } else { Runtime::Npx }),
        AgentStatus::Unavailable => Status::Unavailable,
    }
}

/// `StatusTone` for the row's status word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Success,
    Warning,
    Muted,
}

/// The status word: its label, tone and whether it spins.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Word {
    pub label: String,
    pub tone: Tone,
    pub pending: bool,
}

impl Word {
    fn new(label: &str, tone: Tone) -> Self {
        Self { label: label.to_owned(), tone, pending: false }
    }

    /// A row's own run (`Installing…`, `Waiting for browser…`) in place of its status.
    #[must_use]
    pub fn busy(label: &str) -> Self {
        Self { label: label.to_owned(), tone: Tone::Muted, pending: true }
    }
}

/// `ONBOARDING_AGENT_STATUS`.
#[must_use]
pub fn word(status: Status) -> Word {
    match status {
        Status::Ready => Word::new("Ready", Tone::Success),
        Status::CheckingSignIn => Word { pending: true, ..Word::new("Checking…", Tone::Muted) },
        Status::NeedsSignIn => Word::new("Needs sign-in", Tone::Warning),
        Status::Installable | Status::ManualInstall => Word::new("Not installed", Tone::Muted),
        Status::NeedsRuntime(Runtime::Uvx) => Word::new("Needs uv", Tone::Warning),
        Status::NeedsRuntime(Runtime::Npx) => Word::new("Needs Node.js", Tone::Warning),
        Status::Unavailable => Word::new("Not available here", Tone::Muted),
    }
}

/// The AIs Crew offers to somebody who has none yet, in order.
pub const SUGGESTED: [&str; 3] = ["claude-acp", "codex-acp", "gemini"];

/// The word on Crew's row: "Ready", "Needs sign-in" or "Not set up". An AI whose sign-in the
/// host cannot read has none, and its line says so ([`crew_detail`]).
#[must_use]
pub fn crew_word(status: Status, sign_in: Option<SignIn>) -> Option<Word> {
    match status {
        Status::Ready if sign_in != Some(SignIn::Ready) => None,
        Status::Ready | Status::CheckingSignIn | Status::NeedsSignIn => Some(word(status)),
        _ => Some(Word::new("Not set up", Tone::Muted)),
    }
}

/// The line under the name on Crew's row: who is signed in, or which plan it uses.
#[must_use]
pub fn crew_detail(id: &str, status: Status, sign_in: Option<SignIn>, account: Option<&str>) -> Option<String> {
    if status == Status::Ready {
        if sign_in != Some(SignIn::Ready) {
            return Some("Troupe can't see if you're signed in".to_owned());
        }
        // The host's own first account has no name that says whose it is.
        if let Some(name) = account.filter(|name| !name.is_empty() && *name != "Default") {
            return Some(name.to_owned());
        }
    }
    let plan = match id {
        "claude-acp" => "Uses your Claude plan",
        "codex-acp" => "Uses your ChatGPT plan",
        "gemini" => "Uses your Google account",
        _ => return None,
    };
    Some(plan.to_owned())
}

/// What "Why?" opens on a row that Troupe cannot set up by itself.
#[must_use]
pub fn crew_why(name: &str, status: Status) -> Option<String> {
    match status {
        Status::NeedsRuntime(runtime) => {
            Some(format!("{name} needs {}, which is free. Install it on your computer, then restart Troupe.", runtime.name()))
        }
        Status::ManualInstall => Some(format!("Troupe can't install {name} for you. Install it on your computer, then press Check again.")),
        Status::Unavailable => Some(format!("{name} isn't made for this kind of computer.")),
        _ => None,
    }
}

/// What Crew calls an AI: the name its user knows, not the program that runs it.
#[must_use]
pub fn crew_name(id: &str, name: &str) -> String {
    let name = match id.rsplit(':').next() {
        Some("claude-acp") => "Claude",
        Some("codex-acp") => "ChatGPT",
        Some("gemini") => "Gemini",
        _ => name,
    };
    name.to_owned()
}

/// `ManagedNpmInstallPolicy`: the host installs Claude from a pinned npm package.
fn managed_npm(id: &str) -> bool {
    id == "claude-acp"
}

/// `detailFor`: the row's one line of detail.
#[must_use]
pub fn detail(entry: &SupportedEntry, status: Status) -> String {
    match status {
        Status::Ready if entry.external_version.as_ref().is_some_and(|v| !v.is_empty()) => {
            format!("v{} · Found on this computer", entry.external_version.as_deref().unwrap_or_default())
        }
        Status::Ready => match (&entry.installed_version, &entry.runtime_launcher) {
            (Some(version), _) => format!("v{version}"),
            (None, Some(launcher)) => format!("Runs with {launcher}"),
            (None, None) => "Found on this computer".to_owned(),
        },
        Status::CheckingSignIn => "Checking sign-in".to_owned(),
        Status::NeedsSignIn => "Installed · Not signed in".to_owned(),
        Status::Installable
            if managed_npm(&entry.id) && entry.runtime_launcher.as_deref() != Some(crate::settings::agents::STANDALONE_LAUNCHER) =>
        {
            "Troupe installs it with npm".to_owned()
        }
        Status::Installable => "Troupe downloads and installs it".to_owned(),
        Status::ManualInstall if let Some(guide) = install_guide(entry) => guide.detail.to_owned(),
        Status::ManualInstall => "Install it yourself, then check again".to_owned(),
        Status::NeedsRuntime(runtime) => format!("Install {}, then restart Troupe", runtime.name()),
        Status::Unavailable => "Not offered for this system".to_owned(),
    }
}

/// The binary a manual install should put on the PATH, from the host's catalog.
#[must_use]
pub fn manual_command(entry: &SupportedEntry, catalog: Option<&Value>) -> Option<String> {
    let catalog = catalog?;
    let agent = catalog.get("agents")?.as_array()?.iter().find(|a| a.get("id").and_then(Value::as_str) == Some(entry.id.as_str()))?;
    let distribution = agent.get("distribution")?.as_object()?.clone();
    let registry = RegistryAgent { id: entry.id.clone(), name: entry.agent_name.clone(), version: String::new(), description: String::new(), distribution };
    match derive_agent_config(&registry, &platform_arch(catalog)?) {
        Derived::NeedsInstall { cmd, .. } => Some(cmd),
        _ => None,
    }
}

/// `manualInstallGuide`: the text "How to install" opens. Claude's own reason wins, and Pi's
/// says how to install its CLI.
#[must_use]
pub fn manual_guide(entry: &SupportedEntry, command: Option<&str>) -> String {
    if let Some(guide) = install_guide(entry) {
        return guide.text.to_owned();
    }
    if entry.id == "claude-acp"
        && let Some(reason) = &entry.unavailable_reason
    {
        return reason.clone();
    }
    match command {
        Some(cmd) => format!("Install {} from its vendor, then make sure `{cmd}` is on your PATH.", entry.agent_name),
        None => format!("Install {} from its vendor, then check again.", entry.agent_name),
    }
}

/// The one action a row that is not ready carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Install,
    SignIn,
    GetRuntime(Runtime),
    HowToInstall,
}

impl Action {
    #[must_use]
    pub fn label(self) -> String {
        match self {
            Self::Install => "Install".to_owned(),
            Self::SignIn => "Sign in".to_owned(),
            Self::GetRuntime(runtime) => format!("Get {}", runtime.name()),
            Self::HowToInstall => "How to install".to_owned(),
        }
    }
}

/// The row's action: Install and Sign in hide while the row runs; Sign in needs an account.
#[must_use]
pub fn action(status: Status, busy: bool, has_account: bool) -> Option<Action> {
    match status {
        Status::Installable if !busy => Some(Action::Install),
        Status::NeedsSignIn if !busy && has_account => Some(Action::SignIn),
        Status::NeedsRuntime(runtime) => Some(Action::GetRuntime(runtime)),
        Status::ManualInstall => Some(Action::HowToInstall),
        _ => None,
    }
}

/// `entryServesConfigId`, for the ids onboarding keeps: the entry's config id or its saved
/// config's id.
#[must_use]
pub fn serves(entry: &SupportedEntry, config_id: &str) -> bool {
    entry.config_id == config_id || entry.config.as_ref().is_some_and(|c| c.id == config_id)
}

/// Whether the catalog has an install of the agent. A CLI found on this computer has no
/// version. An unsaved catalog config comes from an install or from a package runner, so one
/// that does not start through that runner is an install.
fn installed(e: &SupportedEntry) -> bool {
    e.installed_version.is_some()
        || e.external_version.is_some()
        || e.config.as_ref().is_some_and(|c| !c.command.is_empty() && e.runtime_launcher.as_deref() != Some(c.command.as_str()))
}

/// Ready on a config the user owns: saved, installed by the host or their own.
#[must_use]
pub fn owned(entry: &SupportedEntry, saved: &[String]) -> bool {
    entry.status == AgentStatus::Ready
        && (is_custom(entry) || installed(entry) || entry.config.as_ref().is_some_and(|c| saved.contains(&c.id)))
}

/// `featuredAgents`: the preferred agents in their order, then any other agent ready on a
/// config the user owns (saved, installed or custom); the rest sit behind "Show all".
/// Returns indexes into `entries`.
#[must_use]
pub fn featured(entries: &[SupportedEntry], saved: &[String]) -> (Vec<usize>, Vec<usize>) {
    let mut first: Vec<usize> = PREFERRED.iter().flat_map(|id| entries.iter().enumerate().filter(move |(_, e)| e.id == *id).map(|(i, _)| i)).collect();
    let preferred = first.clone();
    first.extend(entries.iter().enumerate().filter(|(i, e)| !preferred.contains(i) && owned(e, saved)).map(|(i, _)| i));
    let rest = (0..entries.len()).filter(|i| !first.contains(i)).collect();
    (first, rest)
}

/// `pickDefaultSupportedAgent` over the ready entries: the first preferred one, else the first.
#[must_use]
pub fn default_pick<'a>(ready: &[&'a SupportedEntry]) -> Option<&'a SupportedEntry> {
    PREFERRED.iter().find_map(|id| ready.iter().find(|e| e.id == *id).copied()).or_else(|| ready.first().copied())
}

/// The chosen agent, derived every render: a pick that stops being ready falls back to the
/// default.
#[must_use]
pub fn chosen<'a>(ready: &[&'a SupportedEntry], picked: Option<&str>) -> Option<&'a SupportedEntry> {
    picked.and_then(|id| ready.iter().find(|e| serves(e, id)).copied()).or_else(|| default_pick(ready))
}

/// Crew's list, as indexes into the entries.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CrewList {
    /// The user has these: the ones signed in for sure come first.
    pub yours: Vec<usize>,
    /// The rest of [`SUGGESTED`].
    pub suggested: Vec<usize>,
    /// Everything else, behind "Other AI". What Troupe can set up comes first.
    pub other: Vec<usize>,
}

/// `yours` says which entries the user has, `signed_in` which of those are signed in for sure.
#[must_use]
pub fn crew_list(entries: &[SupportedEntry], yours: impl Fn(&SupportedEntry) -> bool, signed_in: impl Fn(&SupportedEntry) -> bool) -> CrewList {
    let place = |e: &SupportedEntry| SUGGESTED.iter().position(|id| e.id == *id).unwrap_or(SUGGESTED.len());
    let mut list = CrewList::default();
    for (i, e) in entries.iter().enumerate() {
        if yours(e) {
            list.yours.push(i);
        } else if place(e) < SUGGESTED.len() {
            list.suggested.push(i);
        } else {
            list.other.push(i);
        }
    }
    list.yours.sort_by_key(|&i| (!signed_in(&entries[i]), place(&entries[i])));
    list.suggested.sort_by_key(|&i| place(&entries[i]));
    list.other.sort_by_key(|&i| entries[i].status != AgentStatus::Ready && !entries[i].installable);
    list
}

/// The AI the crew starts on: the user's pick while it is ready, else the first of their own.
#[must_use]
pub fn crew_chosen<'a>(ready: &[&'a SupportedEntry], yours: Option<&'a SupportedEntry>, picked: Option<&str>) -> Option<&'a SupportedEntry> {
    picked.and_then(|id| ready.iter().find(|e| serves(e, id)).copied()).or(yours)
}

/// The group's title.
#[must_use]
pub fn heading(loading: bool, ready: usize) -> String {
    if loading { "Looking for agents…".to_owned() } else { format!("Found {ready} ready on this computer") }
}

/// The footnote's toggle, shown only when some agents sit behind it.
#[must_use]
pub fn toggle_label(show_all: bool, total: usize) -> String {
    if show_all { "Show fewer agents".to_owned() } else { format!("Show all {total} agents") }
}

#[cfg(test)]
#[path = "agents_tests.rs"]
mod tests;
