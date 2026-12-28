//! Onboarding's "Check your agents" step (`onboarding/AgentsStep.tsx`, `AgentSetupRow.tsx` and
//! `lib/agents/agent-setup.ts`): what each catalog agent still needs before a chat can start on
//! it, the word and the line of detail its row shows, the one action that moves it toward
//! ready, and the short list the step shows before "Show all". Pure: the app reads the catalog
//! and the account lists and draws.

use serde_json::Value;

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

/// The word on Crew's row. The whole crew runs on this pick, so an agent whose login the host
/// cannot read is not called ready there.
#[must_use]
pub fn crew_word(status: Status, sign_in: Option<SignIn>) -> Word {
    if status == Status::Ready && sign_in != Some(SignIn::Ready) {
        return Word::new("Can't check sign-in", Tone::Muted);
    }
    word(status)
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
        Status::Ready => match (&entry.installed_version, &entry.runtime_launcher) {
            (Some(version), _) => format!("v{version}"),
            (None, Some(launcher)) => format!("Runs with {launcher}"),
            (None, None) => "Found on this computer".to_owned(),
        },
        Status::CheckingSignIn => "Checking sign-in".to_owned(),
        Status::NeedsSignIn => "Installed · Not signed in".to_owned(),
        Status::Installable if managed_npm(&entry.id) => "Troupe installs it with npm".to_owned(),
        Status::Installable => "Troupe downloads and installs it".to_owned(),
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

/// `manualInstallGuide`: the text "How to install" opens. Claude's own reason wins.
#[must_use]
pub fn manual_guide(entry: &SupportedEntry, command: Option<&str>) -> String {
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

/// `featuredAgents`: the preferred agents in their order, then any other agent ready on a
/// config the user owns (saved, host installed or custom); the rest sit behind "Show all".
/// Returns indexes into `entries`.
#[must_use]
pub fn featured(entries: &[SupportedEntry], saved: &[String]) -> (Vec<usize>, Vec<usize>) {
    let owned = |e: &SupportedEntry| {
        e.status == AgentStatus::Ready && (is_custom(e) || e.installed_version.is_some() || e.config.as_ref().is_some_and(|c| saved.contains(&c.id)))
    };
    let mut first: Vec<usize> = PREFERRED.iter().flat_map(|id| entries.iter().enumerate().filter(move |(_, e)| e.id == *id).map(|(i, _)| i)).collect();
    let preferred = first.clone();
    first.extend(entries.iter().enumerate().filter(|(i, e)| !preferred.contains(i) && owned(e)).map(|(i, _)| i));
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

/// The agent the crew starts on: the user's pick, else one that is `signed_in` for sure, else
/// any `ready` one.
#[must_use]
pub fn crew_chosen<'a>(ready: &[&'a SupportedEntry], signed_in: &[&'a SupportedEntry], picked: Option<&str>) -> Option<&'a SupportedEntry> {
    picked
        .and_then(|id| ready.iter().find(|e| serves(e, id)).copied())
        .or_else(|| default_pick(signed_in))
        .or_else(|| default_pick(ready))
}

/// The group's title.
#[must_use]
pub fn heading(loading: bool, ready: usize) -> String {
    if loading { "Looking for agents…".to_owned() } else { format!("Found {ready} ready on this computer") }
}

/// Crew's title: `signed_in` of the `usable` agents are ready for sure.
#[must_use]
pub fn crew_heading(loading: bool, signed_in: usize, usable: usize) -> String {
    match usable {
        1 if !loading && signed_in == 0 => "1 agent can run on this computer".to_owned(),
        2.. if !loading && signed_in == 0 => format!("{usable} agents can run on this computer"),
        _ => heading(loading, signed_in),
    }
}

/// The footnote's toggle, shown only when some agents sit behind it.
#[must_use]
pub fn toggle_label(show_all: bool, total: usize) -> String {
    if show_all { "Show fewer agents".to_owned() } else { format!("Show all {total} agents") }
}

#[cfg(test)]
#[path = "agents_tests.rs"]
mod tests;
