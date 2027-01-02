//! Settings → Agents (`AcpAgentsSettings.tsx`) and the agent updates behind it: the bundled
//! registry and its remote snapshot (`acp-registry.ts`, `use-acp-registry-catalog.ts`), the
//! per-agent version drift (`agent-update-utils.ts`), and the update orchestration of #1964
//! (`agent-update-orchestration.ts`) as a step machine the app drives over the wire.
//!
//! The rules are pure. The app sends what a [`Step`] asks for and feeds each answer back.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde_json::{Map, Value, json};

use crate::selector::aliases::{REGISTRY_PREFIX, is_legacy_agent_id, registry_config_id};
use crate::selector::{AgentStatus, StoredConfig, SupportedEntry};

pub type Object = Map<String, Value>;

/// The Settings page's id (`ai-agents`).
pub const PAGE: &str = "ai-agents";

/// A background check runs at most this often (`MIN_CHECK_INTERVAL_MS`).
pub const MIN_CHECK_INTERVAL_S: f64 = 30.0 * 60.0;
/// And again this long after the last one while the app runs (`CHECK_INTERVAL_MS`).
pub const CHECK_INTERVAL_S: f64 = 24.0 * 60.0 * 60.0;

/// When the next background check may run. A check that succeeded throttles the next for
/// `MIN_CHECK_INTERVAL_S`; failed ones back off from a minute, doubling up to the same cap,
/// so a flaky link that reconnects often does not ask the host (and log a failure) each time.
#[must_use]
pub fn background_check_allowed_at(last_ok: Option<f64>, last_attempt: Option<f64>, failures: u32) -> f64 {
    let after_ok = last_ok.map_or(f64::NEG_INFINITY, |at| at + MIN_CHECK_INTERVAL_S);
    let after_failure = match last_attempt {
        Some(at) if failures > 0 => at + (60.0 * f64::from(1_u32 << (failures - 1).min(5))).min(MIN_CHECK_INTERVAL_S),
        _ => f64::NEG_INFINITY,
    };
    after_ok.max(after_failure)
}

/// `RegistryAgent`: one agent of a registry snapshot.
#[derive(Clone, Debug, PartialEq)]
pub struct RegistryAgent {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub distribution: Object,
}

/// `normalizeRegistrySnapshot`: well-formed agents, first of each id, legacy ids dropped.
#[must_use]
pub fn normalize_snapshot(raw: &Value) -> Vec<RegistryAgent> {
    let Some(list) = raw.as_array() else {
        return Vec::new();
    };
    let mut out: Vec<RegistryAgent> = Vec::new();
    for entry in list {
        let Some(e) = entry.as_object() else { continue };
        let id = e.get("id").and_then(Value::as_str).unwrap_or_default();
        if id.is_empty() || out.iter().any(|a| a.id == id) || is_legacy_agent_id(id) {
            continue;
        }
        let Some(distribution) = e.get("distribution").and_then(Value::as_object) else { continue };
        let text = |key: &str| e.get(key).and_then(Value::as_str).unwrap_or_default().to_owned();
        let name = text("name");
        out.push(RegistryAgent {
            id: id.to_owned(),
            name: if name.is_empty() { id.to_owned() } else { name },
            version: text("version"),
            description: text("description"),
            distribution: distribution.clone(),
        });
    }
    out
}

/// `REGISTRY_AGENTS`: the bundled snapshot plus Troupe's overlay agents.
#[must_use]
pub fn bundled_registry() -> &'static [RegistryAgent] {
    static BUNDLED: OnceLock<Vec<RegistryAgent>> = OnceLock::new();
    BUNDLED.get_or_init(|| {
        let mut all: Vec<Value> = serde_json::from_str(include_str!("../../../../../../src/renderer/assets/agent-icons/acp/agents.json"))
            .expect("agents.json is a JSON array");
        let overlay: Value = serde_json::from_str(include_str!("../../../../../../src/renderer/assets/agent-icons/acp/troupe.json"))
            .expect("troupe.json is a JSON object");
        all.extend(overlay.get("agents").and_then(Value::as_array).cloned().unwrap_or_default());
        normalize_snapshot(&Value::Array(all))
    })
}

/// `compareRegistryVersions`: how many agents differ between two registries, and which are new.
#[must_use]
pub fn compare_registry_versions(bundled: &[RegistryAgent], remote: &[RegistryAgent]) -> (usize, Vec<String>) {
    let listed = |agents: &[RegistryAgent]| agents.iter().filter(|a| !is_legacy_agent_id(&a.id)).cloned().collect::<Vec<_>>();
    let (bundled, remote) = (listed(bundled), listed(remote));
    let mut new_ids = Vec::new();
    let mut updated = 0;
    for agent in &remote {
        match bundled.iter().find(|b| b.id == agent.id) {
            None => {
                new_ids.push(agent.id.clone());
                updated += 1;
            }
            Some(b) if b.version != agent.version => updated += 1,
            Some(_) => {}
        }
    }
    updated += bundled.iter().filter(|b| !remote.iter().any(|r| r.id == b.id)).count();
    (updated, new_ids)
}

/// `RegistryUpdateSummary`.
#[derive(Clone, Debug, PartialEq)]
pub struct Summary {
    pub updated_count: usize,
    pub new_agent_ids: Vec<String>,
    pub fetched_at: Option<String>,
    pub source: String,
    /// A manual check could not reach the registry and fell back to the host cache.
    pub registry_unreachable: bool,
}

/// Who asked for a registry check (`RegistryCheckReason`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckReason {
    Manual,
    Background,
}

impl CheckReason {
    #[must_use]
    pub const fn wire(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Background => "background",
        }
    }
}

/// The registry state `useAcpRegistryCatalog` shares across its callers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Registry {
    /// The fetched remote snapshot: advisory, for the drift display only.
    pub advisory: Option<Vec<RegistryAgent>>,
    /// The user applied the remote snapshot (the host persists the opt-in).
    pub active_remote: bool,
    pub summary: Option<Summary>,
    pub last_checked_at: Option<String>,
    /// A manual check on the wire.
    pub checking: bool,
}

impl Registry {
    /// `checkForUpdates`' answer: `None` when the snapshot held no agents (nothing changes).
    pub fn on_snapshot(&mut self, reason: CheckReason, snapshot: &Value) -> Option<Summary> {
        let normalized = normalize_snapshot(snapshot.get("agents").unwrap_or(&Value::Null));
        if normalized.is_empty() {
            return None;
        }
        let (updated_count, new_agent_ids) = compare_registry_versions(bundled_registry(), &normalized);
        let source = snapshot.get("source").and_then(Value::as_str).unwrap_or_default().to_owned();
        let fetched_at = snapshot.get("fetchedAt").and_then(Value::as_str).map(str::to_owned);
        let summary = Summary {
            updated_count,
            new_agent_ids,
            fetched_at: fetched_at.clone(),
            registry_unreachable: reason == CheckReason::Manual && source == "cache",
            source,
        };
        self.advisory = Some(normalized);
        self.summary = Some(summary.clone());
        self.last_checked_at = fetched_at;
        Some(summary)
    }

    /// `applyRemoteRegistry`'s guard: the error when there is no snapshot to apply.
    pub fn can_apply(&self) -> Result<(), String> {
        if self.advisory.is_none() {
            return Err("No remote registry snapshot has been fetched. Check for updates before applying.".to_owned());
        }
        Ok(())
    }

    /// The host persisted the opt-in.
    pub fn applied(&mut self) {
        self.active_remote = true;
    }

    /// `getActiveAcpRegistry`: the bundled registry unless the remote one was applied.
    #[must_use]
    pub fn active(&self) -> &[RegistryAgent] {
        match (&self.advisory, self.active_remote) {
            (Some(remote), true) => remote,
            _ => bundled_registry(),
        }
    }

    /// The registry drift is measured against: the applied one, else the advisory snapshot
    /// (empty before the first check).
    #[must_use]
    pub fn target(&self) -> &[RegistryAgent] {
        if self.active_remote { self.active() } else { self.advisory.as_deref().unwrap_or(&[]) }
    }

    #[must_use]
    pub fn remote_available(&self) -> bool {
        self.advisory.is_some() && !self.active_remote
    }

    /// The group's meta line before the date: `N agent updates available` or `All agents up to date`.
    #[must_use]
    pub fn meta(&self, checked: &str) -> Option<String> {
        self.last_checked_at.as_ref()?;
        let count = self.summary.as_ref().map_or(0, |s| s.updated_count);
        let head = if self.remote_available() && count > 0 { format!("{} available", updates_label(count)) } else { "All agents up to date".to_owned() };
        Some(format!("{head} · Checked {checked}"))
    }
}

/// `agentUpdatesLabel`.
#[must_use]
pub fn updates_label(count: usize) -> String {
    format!("{count} agent update{}", if count == 1 { "" } else { "s" })
}

/// The toast a manual check ends with (`handleCheckUpdates`): (is a warning, title, description).
#[must_use]
pub fn check_toast(summary: Option<&Summary>, format_date: impl Fn(&str) -> String) -> (ToastTone, String, Option<String>) {
    let Some(summary) = summary else {
        return (ToastTone::Error, "Could not check for agent updates.".to_owned(), None);
    };
    if summary.registry_unreachable {
        let cached_at = summary.fetched_at.as_deref().map(|at| format!(" from {}", format_date(at))).unwrap_or_default();
        let found = if summary.updated_count == 0 { "no updates".to_owned() } else { updates_label(summary.updated_count) };
        return (ToastTone::Warning, "Couldn't reach the agent registry.".to_owned(), Some(format!("Cached results{cached_at} show {found}.")));
    }
    if summary.updated_count == 0 {
        return (ToastTone::Success, "All agents are up to date.".to_owned(), None);
    }
    (ToastTone::Success, format!("{} available.", updates_label(summary.updated_count)), None)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastTone {
    Success,
    Warning,
    Error,
}

// ----- drift -----

/// `AgentUpdate`: one actionable version drift.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentUpdate {
    pub agent_id: String,
    pub config_id: String,
    pub from_version: String,
    pub to_version: String,
}

/// `pinnedVersionFromLauncherArgs`: `['-y', 'droid@0.218.1']` → `0.218.1`.
#[must_use]
pub fn pinned_version(command: &str, args: &[String]) -> Option<String> {
    let package = match command {
        "npx" => args.get(1),
        "uvx" => args.first(),
        _ => None,
    }?;
    let at = package.rfind('@')?;
    if at == 0 {
        return None;
    }
    let version = &package[at + 1..];
    (!version.is_empty()).then(|| version.to_owned())
}

/// `AgentSpawnBasis`: the version an agent's next spawn launches.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpawnBasis {
    pub agent_id: String,
    /// The config id when it is not the canonical `acp-registry:<agentId>`.
    pub config_id: Option<String>,
    pub spawn_version: String,
}

/// `deriveSpawnBasis`: the pin of an npx/uvx config, else the host-installed version.
/// Custom agents and agents with no saved launch are left out.
#[must_use]
pub fn spawn_basis(entries: &[SupportedEntry]) -> Vec<SpawnBasis> {
    entries
        .iter()
        .filter(|e| e.config_id.starts_with(REGISTRY_PREFIX) && e.external_version.is_none())
        .filter_map(|e| {
            let config = e.config.as_ref()?;
            let version = pinned_version(&config.command, &config.args).or_else(|| e.installed_version.clone())?;
            let canonical = registry_config_id(&e.id);
            Some(SpawnBasis { agent_id: e.id.clone(), config_id: (e.config_id != canonical).then(|| e.config_id.clone()), spawn_version: version })
        })
        .collect()
}

/// `deriveAgentUpdates`: an agent whose spawn version differs from the registry's.
#[must_use]
pub fn agent_updates(registry: &[RegistryAgent], basis: &[SpawnBasis]) -> Vec<AgentUpdate> {
    basis
        .iter()
        .filter_map(|b| {
            let agent = registry.iter().find(|a| a.id == b.agent_id)?;
            (agent.version != b.spawn_version).then(|| AgentUpdate {
                agent_id: b.agent_id.clone(),
                config_id: b.config_id.clone().unwrap_or_else(|| registry_config_id(&b.agent_id)),
                from_version: b.spawn_version.clone(),
                to_version: agent.version.clone(),
            })
        })
        .collect()
}

/// Each config's drift, and the configs a check found current ("Latest").
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Drift {
    pub updates: BTreeMap<String, AgentUpdate>,
    pub latest: Vec<String>,
}

/// The rows' drift against the registry's target, as `AcpAgentsSettings` and the launcher
/// compute it.
#[must_use]
pub fn drift(registry: &Registry, entries: &[SupportedEntry]) -> Drift {
    let target = registry.target();
    if target.is_empty() {
        return Drift::default();
    }
    let basis = spawn_basis(entries);
    let updates: BTreeMap<String, AgentUpdate> = agent_updates(target, &basis).into_iter().map(|u| (u.config_id.clone(), u)).collect();
    let latest = basis
        .iter()
        .map(|b| b.config_id.clone().unwrap_or_else(|| registry_config_id(&b.agent_id)))
        .filter(|id| !updates.contains_key(id))
        .collect();
    Drift { updates, latest }
}

impl Drift {
    /// An applied update the catalog has not caught up with yet: the config's pending
    /// restart is the drift's target, so it is not drift (Update must not come back
    /// before the catalog refresh lands).
    #[must_use]
    pub fn without_applied(mut self, pending_restart: impl Fn(&str) -> Option<String>) -> Self {
        self.updates.retain(|config_id, update| pending_restart(config_id).as_deref() != Some(update.to_version.as_str()));
        self
    }
}

// ----- the page's rows -----

/// `filterSupportedAcpAgents`: name, id or description holds the query.
#[must_use]
pub fn filter<'a>(entries: &'a [SupportedEntry], query: &str) -> Vec<&'a SupportedEntry> {
    let q = crate::js_trim(query).to_lowercase();
    entries
        .iter()
        .filter(|e| q.is_empty() || e.agent_name.to_lowercase().contains(&q) || e.id.to_lowercase().contains(&q) || e.description.to_lowercase().contains(&q))
        .collect()
}

/// `isCustomAgentEntry`.
#[must_use]
pub fn is_custom(entry: &SupportedEntry) -> bool {
    entry.config.as_ref().is_some_and(|c| !c.id.starts_with(REGISTRY_PREFIX))
}

/// `useConfigWarmState`'s rollup over the acp state, by config.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WarmState {
    pub connected: bool,
    pub warming: bool,
    pub session_ready: bool,
    pub warming_session: bool,
}

/// `selectConfigWarmState`.
#[must_use]
pub fn warm_state(acp: &crate::acp::State, config_id: &str) -> WarmState {
    use crate::acp::queries::config_id_from_reuse_key as config_of;
    let connected = acp.config_to_live_agent.iter().any(|(key, agent)| {
        config_of(key) == config_id && agent.as_str().and_then(|a| acp.agent_status.get(a)).and_then(Value::as_str) == Some("connected")
    });
    WarmState {
        connected,
        warming: acp.warming_configs.keys().any(|k| config_of(k) == config_id),
        session_ready: acp.prepared_sessions.keys().any(|k| config_of(k) == config_id),
        warming_session: acp.preparing_chat_keys.keys().any(|k| config_of(k) == config_id),
    }
}

/// `StatusWord`'s tone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Success,
    Warning,
    Muted,
}

/// The row's status word: the warm state first, then the catalog's status.
#[must_use]
pub fn status(warm: WarmState, entry: &SupportedEntry) -> (&'static str, Tone, bool) {
    if warm.session_ready {
        return ("Session ready", Tone::Success, false);
    }
    if warm.warming || warm.warming_session {
        return ("Warming…", Tone::Muted, true);
    }
    if warm.connected {
        return ("Warm", Tone::Success, false);
    }
    match entry.status {
        AgentStatus::Ready => ("Available", Tone::Success, false),
        AgentStatus::InstallRequired => ("Needs install", Tone::Warning, false),
        AgentStatus::NeedsRuntime if entry.runtime_launcher.as_deref() == Some("uvx") => ("Needs uv", Tone::Warning, false),
        AgentStatus::NeedsRuntime => ("Needs Node.js", Tone::Warning, false),
        AgentStatus::ManualInstall => ("Manual install", Tone::Warning, false),
        AgentStatus::Unavailable => ("Unavailable", Tone::Muted, false),
    }
}

/// `ManagedNpmInstallPolicy`: the agents whose install is a pinned npm package the host
/// manages (only Claude Agent today).
struct ManagedNpm {
    manual_install_reason: &'static str,
}

fn managed_npm(agent_id: &str) -> Option<ManagedNpm> {
    (agent_id == "claude-acp").then_some(ManagedNpm {
        manual_install_reason: "Install Claude Code CLI from Anthropic, then run `claude auth login` in a terminal.",
    })
}

/// `runtime_launcher` of a Claude entry the host installs as its standalone executable.
pub const STANDALONE_LAUNCHER: &str = "standalone";

/// Whether the host offers Claude as the standalone executable: it lists a binary and asks
/// for no runtime.
#[must_use]
pub fn is_standalone_claude(agent: &Value) -> bool {
    agent.get("id").and_then(Value::as_str).is_some_and(is_managed_npm)
        && agent.get("runtimeRequirements").and_then(Value::as_array).is_some_and(Vec::is_empty)
        && agent.pointer("/distribution/binary").is_some_and(Value::is_object)
}

/// Whether the host installs `agent_id` via its pinned managed-npm flow rather than an archive target.
#[must_use]
pub fn is_managed_npm(agent_id: &str) -> bool {
    managed_npm(agent_id).is_some()
}

/// `registryOsFromHostOs`.
#[must_use]
pub fn registry_os(host_os: &str) -> &str {
    if host_os == "macos" { "darwin" } else { host_os }
}

/// The host's `platform-arch` from its catalog (`darwin-aarch64`), when it says.
#[must_use]
pub fn platform_arch(catalog: &Value) -> Option<String> {
    let os = catalog.pointer("/host/os").and_then(Value::as_str)?;
    let arch = catalog.pointer("/host/arch").and_then(Value::as_str)?;
    Some(format!("{}-{arch}", registry_os(os)))
}

/// The warning line under a row that is not ready.
#[must_use]
pub fn warning_line(entry: &SupportedEntry, catalog: Option<&Value>) -> Option<String> {
    match entry.status {
        AgentStatus::Ready => None,
        AgentStatus::InstallRequired => Some(match managed_package(entry, catalog) {
            Some(package) => format!("Open Agent Chat to install the pinned {package} package."),
            None => "Open Agent Chat and choose Install before first use.".to_owned(),
        }),
        AgentStatus::ManualInstall if let Some(guide) = crate::selector::entries::install_guide(entry) => Some(guide.text.to_owned()),
        AgentStatus::ManualInstall => Some(managed_npm(&entry.id).map_or_else(
            || "Open Agent Chat and save the path to your installed binary.".to_owned(),
            |policy| policy.manual_install_reason.to_owned(),
        )),
        _ => entry.unavailable_reason.clone(),
    }
}

fn catalog_agent<'a>(catalog: Option<&'a Value>, id: &str) -> Option<&'a Value> {
    catalog?.get("agents")?.as_array()?.iter().find(|a| a.get("id").and_then(Value::as_str) == Some(id))
}

/// The pinned npm package a managed install takes.
fn managed_package(entry: &SupportedEntry, catalog: Option<&Value>) -> Option<String> {
    managed_npm(&entry.id)?;
    if catalog_agent(catalog, &entry.id).is_some_and(is_standalone_claude) {
        return None;
    }
    catalog_agent(catalog, &entry.id)?.pointer("/distribution/npx/package").and_then(Value::as_str).map(str::to_owned)
}

/// `Expected: cmd args` under a manual-install row: the host platform's binary target.
#[must_use]
pub fn manual_expected(entry: &SupportedEntry, catalog: Option<&Value>) -> Option<String> {
    if entry.status != AgentStatus::ManualInstall {
        return None;
    }
    let catalog = catalog?;
    let agent = catalog_agent(Some(catalog), &entry.id)?;
    let distribution = agent.get("distribution")?.as_object()?;
    let registry = RegistryAgent { id: entry.id.clone(), name: entry.agent_name.clone(), version: String::new(), description: String::new(), distribution: distribution.clone() };
    match derive_agent_config(&registry, &platform_arch(catalog)?) {
        Derived::NeedsInstall { cmd, args, .. } => Some(if args.is_empty() { format!("Expected: {cmd}") } else { format!("Expected: {cmd} {}", args.join(" ")) }),
        _ => None,
    }
}

/// The path editor shows for a ready saved config that is not a package-manager launcher.
#[must_use]
pub fn shows_path_editor(entry: &SupportedEntry) -> bool {
    entry.status == AgentStatus::Ready && entry.config.as_ref().is_some_and(|c| c.command != "npx" && c.command != "uvx")
}

/// `savePath`: the config with its command replaced; a launcher-backed one drops its args.
pub fn with_path(config: &StoredConfig, path: &str) -> Result<Value, &'static str> {
    let command = crate::js_trim(path);
    if command.is_empty() {
        return Err("Enter the path to the ACP binary.");
    }
    let launcher = config.command == "npx" || config.command == "uvx";
    let mut value = config.to_save_value();
    let obj = value.as_object_mut().expect("a saved config is an object");
    obj.insert("command".into(), json!(command));
    if launcher {
        obj.insert("args".into(), json!([]));
    }
    Ok(value)
}

/// `exportAgentConfig`: the shareable JSON of a custom agent.
pub fn export_config(config: &StoredConfig) -> Result<String, String> {
    let config_id = config.config_id.as_deref().map(crate::js_trim).unwrap_or_default();
    if config_id.is_empty() {
        return Err(format!("cannot export agent \"{}\": configId missing; the saved config is corrupt", config.name));
    }
    let mut out = Object::new();
    out.insert("configId".into(), json!(config.config_id));
    out.insert("name".into(), json!(config.name));
    out.insert("command".into(), json!(config.command));
    out.insert("args".into(), json!(config.args));
    out.insert("env".into(), json!(config.env));
    out.insert("allowTerminal".into(), json!(config.allow_terminal));
    if let Some(icon) = config.icon.as_ref().filter(|i| !i.is_empty()) {
        out.insert("icon".into(), json!(icon));
    }
    Ok(serde_json::to_string_pretty(&Value::Object(out)).unwrap_or_default())
}

/// The saved list with `config` put in place of the one with its id, or appended
/// (`saveAgentConfig`).
#[must_use]
pub fn upsert(list: &[Value], config: Value) -> Vec<Value> {
    let id = config.get("id").cloned();
    let mut next = list.to_vec();
    match next.iter_mut().find(|c| c.get("id") == id.as_ref()) {
        Some(slot) => *slot = config,
        None => next.push(config),
    }
    next
}

/// The saved list without the config of this id (`deleteAgentConfig`).
#[must_use]
pub fn without(list: &[Value], id: &str) -> Vec<Value> {
    list.iter().filter(|c| c.get("id").and_then(Value::as_str) != Some(id)).cloned().collect()
}

// ----- deriving a launch from a registry agent -----

/// `DeriveResult`.
#[derive(Clone, Debug, PartialEq)]
pub enum Derived {
    Runnable { name: String, command: String, args: Vec<String>, env: Object },
    NeedsInstall { cmd: String, args: Vec<String>, env: Object, archive_url: Option<String> },
    Unavailable,
}

fn strings(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array).map(|a| a.iter().filter_map(|s| s.as_str().map(str::to_owned)).collect()).unwrap_or_default()
}

fn env_of(v: Option<&Value>) -> Object {
    v.and_then(Value::as_object).cloned().unwrap_or_default()
}

/// `supportedArchiveUrl`: an https `.zip`, `.tar.gz` or `.tgz`, or the agent's own
/// executable, whose file name is exactly `cmd`.
fn archive_url(archive: Option<&str>, cmd: &str) -> Option<String> {
    let archive = archive.filter(|a| a.starts_with("https://"))?;
    let path = archive.split(['?', '#']).next().unwrap_or_default();
    let lower = path.to_lowercase();
    let packed = lower.ends_with(".zip") || lower.ends_with(".tar.gz") || lower.ends_with(".tgz");
    let cmd = crate::js_trim(cmd);
    let cmd = cmd.strip_prefix("./").or_else(|| cmd.strip_prefix(".\\")).unwrap_or(cmd);
    let file_name = path.rsplit('/').next().unwrap_or_default();
    (packed || (!file_name.is_empty() && file_name == cmd)).then(|| archive.to_owned())
}

/// `deriveAgentConfig`: npx, then uvx, then the platform's binary.
#[must_use]
pub fn derive_agent_config(agent: &RegistryAgent, platform_arch: &str) -> Derived {
    let dist = &agent.distribution;
    let launcher = |key: &str| {
        let l = dist.get(key)?.as_object()?;
        let package = l.get("package")?.as_str().filter(|p| !p.is_empty() && !p.starts_with('-'))?;
        Some((package.to_owned(), strings(l.get("args")), env_of(l.get("env"))))
    };
    if let Some((package, extra, env)) = launcher("npx") {
        let mut args = vec!["-y".to_owned(), package];
        args.extend(extra);
        return Derived::Runnable { name: agent.name.clone(), command: "npx".to_owned(), args, env };
    }
    if let Some((package, extra, env)) = launcher("uvx") {
        let mut args = vec![package];
        args.extend(extra);
        return Derived::Runnable { name: agent.name.clone(), command: "uvx".to_owned(), args, env };
    }
    if let Some(target) = dist.get("binary").and_then(|b| b.get(platform_arch)).and_then(Value::as_object) {
        let cmd = target.get("cmd").and_then(Value::as_str).unwrap_or_default();
        return Derived::NeedsInstall {
            cmd: cmd.to_owned(),
            args: strings(target.get("args")),
            env: env_of(target.get("env")),
            archive_url: archive_url(target.get("archive").and_then(Value::as_str), cmd),
        };
    }
    Derived::Unavailable
}

// ----- the update orchestration (#1964) -----

/// Where an update was asked for; each says its own success.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Settings,
    Launcher,
}

/// What an update run needs next.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// `set_catalog_opt_in { enabled: true }` for this config's run: the click is the opt-in.
    OptIn(String),
    /// The host catalog, for its platform (`listCatalog`).
    ReadCatalog,
    /// `install_acp_agent { agentId }` for this config's run.
    Install { config_id: String, agent_id: String },
    /// Save the update onto the config as `acp/agents` holds it now.
    Save(Patch),
    /// Saved: tear the config's warm state down and record the restart.
    Applied { config_id: String, version: String, name: String, origin: Origin },
    Failed { config_id: String, name: String, message: String, origin: Origin },
}

/// What an update writes over the saved config. It applies to the config as saved when
/// the write goes out, not as it was when the run started, so a change made meanwhile
/// (a path, another field) stays.
#[derive(Clone, Debug, PartialEq)]
pub struct Patch {
    pub config_id: String,
    name: String,
    command: String,
    args: Value,
    /// The registry's env; the saved values win over it (ADR-0002).
    env: Object,
    /// Claude's old templates carried an inline API key; auth is host-only now.
    drop_inline_key: bool,
    allow_terminal: Option<bool>,
}

impl Patch {
    /// The saved config with the update on it; `None` when the config is gone.
    #[must_use]
    pub fn apply(&self, current: Option<&Value>) -> Option<Value> {
        let mut config = current?.clone();
        let obj = config.as_object_mut()?;
        let mut env = merge_env(&self.env, obj.get("env"));
        if self.drop_inline_key {
            env.remove("ANTHROPIC_API_KEY");
        }
        obj.insert("name".into(), json!(self.name));
        obj.insert("command".into(), json!(self.command));
        obj.insert("args".into(), self.args.clone());
        obj.insert("env".into(), Value::Object(env));
        if let Some(allow) = self.allow_terminal {
            obj.insert("allowTerminal".into(), json!(allow));
        }
        Some(config)
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Stage {
    OptingIn,
    Catalog,
    Installing { managed: bool, env: Object },
    Saving,
}

#[derive(Clone, Debug, PartialEq)]
struct Run {
    agent: RegistryAgent,
    origin: Origin,
    stage: Stage,
}

/// The update runs in flight, one per config (`inFlightAgentUpdates`): a second click joins
/// the first, and a settled run leaves so a later update starts fresh (#1964).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Updates {
    runs: BTreeMap<String, Run>,
}

impl Updates {
    #[must_use]
    pub fn running(&self, config_id: &str) -> bool {
        self.runs.contains_key(config_id)
    }

    /// The version a running update installs.
    #[must_use]
    pub fn target(&self, config_id: &str) -> Option<&RegistryAgent> {
        self.runs.get(config_id).map(|r| &r.agent)
    }

    /// `applyAgentUpdate`. `existing` is the saved config (none: nothing to update);
    /// `opted_in` whether the remote registry is applied already. `None` joins a run.
    pub fn start(&mut self, config_id: &str, agent: RegistryAgent, existing: Option<&Value>, opted_in: bool, origin: Origin) -> Option<Step> {
        if self.runs.contains_key(config_id) {
            return None;
        }
        existing?;
        let stage = if opted_in { Stage::Catalog } else { Stage::OptingIn };
        let step = if opted_in { Step::ReadCatalog } else { Step::OptIn(config_id.to_owned()) };
        self.runs.insert(config_id.to_owned(), Run { agent, origin, stage });
        Some(step)
    }

    fn fail(&mut self, config_id: &str, message: String) -> Option<Step> {
        let run = self.runs.remove(config_id)?;
        Some(Step::Failed { config_id: config_id.to_owned(), name: run.agent.name, message, origin: run.origin })
    }

    /// The opt-in's answer.
    pub fn opted_in(&mut self, config_id: &str, result: Result<(), String>) -> Option<Step> {
        let run = self.runs.get_mut(config_id).filter(|r| r.stage == Stage::OptingIn)?;
        match result {
            Ok(()) => {
                run.stage = Stage::Catalog;
                Some(Step::ReadCatalog)
            }
            Err(message) => self.fail(config_id, message),
        }
    }

    /// Every run waiting on the catalog gets it.
    pub fn catalog_read(&mut self, result: &Result<Value, String>) -> Vec<Step> {
        let waiting: Vec<String> = self.runs.iter().filter(|(_, r)| r.stage == Stage::Catalog).map(|(id, _)| id.clone()).collect();
        waiting.into_iter().filter_map(|id| self.on_catalog(&id, result)).collect()
    }

    fn on_catalog(&mut self, config_id: &str, result: &Result<Value, String>) -> Option<Step> {
        let catalog = match result {
            Ok(catalog) => catalog,
            Err(message) => return self.fail(config_id, if message.is_empty() { "Could not resolve the host catalog".to_owned() } else { message.clone() }),
        };
        let Some(platform) = platform_arch(catalog) else {
            return self.fail(config_id, "Could not resolve the host catalog".to_owned());
        };
        let run = self.runs.get_mut(config_id)?;
        let agent = run.agent.clone();
        if catalog_agent(Some(catalog), &agent.id).is_some_and(crate::selector::external::is_external) {
            return self.fail(config_id, format!("{} runs from your own install. Update it outside Troupe.", agent.name));
        }
        if managed_npm(&agent.id).is_some() {
            run.stage = Stage::Installing { managed: true, env: Object::new() };
            return Some(Step::Install { config_id: config_id.to_owned(), agent_id: agent.id });
        }
        match derive_agent_config(&agent, &platform) {
            Derived::NeedsInstall { archive_url: None, .. } => {
                self.fail(config_id, format!("Agent {} requires a manual install; update it outside Troupe", agent.id))
            }
            Derived::NeedsInstall { env, .. } => {
                run.stage = Stage::Installing { managed: false, env };
                Some(Step::Install { config_id: config_id.to_owned(), agent_id: agent.id })
            }
            Derived::Unavailable => self.fail(config_id, format!("Agent {} has no runnable distribution on this platform", agent.id)),
            Derived::Runnable { name, command, args, env } => {
                run.stage = Stage::Saving;
                Some(Step::Save(Patch {
                    config_id: config_id.to_owned(),
                    name,
                    command,
                    args: json!(args),
                    env,
                    drop_inline_key: false,
                    allow_terminal: Some(false),
                }))
            }
        }
    }

    /// The install's answer: `{ command, args }`. A reply without a command fails the run
    /// rather than save a config nothing can start.
    pub fn installed(&mut self, config_id: &str, result: Result<Option<Value>, String>) -> Option<Step> {
        let run = self.runs.get_mut(config_id)?;
        let Stage::Installing { managed, env } = run.stage.clone() else { return None };
        let outcome = match result {
            Ok(outcome) => outcome,
            Err(message) => return self.fail(config_id, message),
        };
        let command = outcome.as_ref().and_then(|o| o.get("command")).and_then(Value::as_str).filter(|c| !c.trim().is_empty());
        let Some(command) = command.map(str::to_owned) else {
            let message = format!("The install of {} did not return a command to run.", run.agent.name);
            return self.fail(config_id, message);
        };
        let args = outcome.as_ref().and_then(|o| o.get("args")).filter(|a| a.is_array()).cloned().unwrap_or_else(|| json!([]));
        let name = run.agent.name.clone();
        run.stage = Stage::Saving;
        Some(Step::Save(Patch { config_id: config_id.to_owned(), name, command, args, env, drop_inline_key: managed, allow_terminal: None }))
    }

    /// The `acp/agents` write's answer.
    pub fn saved(&mut self, config_id: &str, result: Result<(), String>) -> Option<Step> {
        if self.runs.get(config_id)?.stage != Stage::Saving {
            return None;
        }
        if let Err(message) = result {
            return self.fail(config_id, message);
        }
        let run = self.runs.remove(config_id)?;
        Some(Step::Applied { config_id: config_id.to_owned(), version: run.agent.version, name: run.agent.name, origin: run.origin })
    }

}

/// ADR-0002's env merge: the saved values win, registry keys fill the gaps.
fn merge_env(registry: &Object, saved: Option<&Value>) -> Object {
    let mut out = registry.clone();
    if let Some(saved) = saved.and_then(Value::as_object) {
        out.extend(saved.clone());
    }
    out
}

/// The success toast of an applied update.
#[must_use]
pub fn applied_text(origin: Origin, name: &str, version: &str) -> String {
    match origin {
        Origin::Settings => format!("{name} updated to {version} — your next chat with this agent uses the new version."),
        Origin::Launcher => format!("{name} {version} is ready. Your next chat with this agent uses it; existing chats keep running."),
    }
}

/// `AgentUpdateCta`'s state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CtaStatus {
    Update,
    Updating,
    Restarting,
    Ready,
}

impl CtaStatus {
    #[must_use]
    pub fn of(updating: bool, restarting: bool, restart_available: bool) -> Self {
        if updating {
            Self::Updating
        } else if restarting {
            Self::Restarting
        } else if restart_available {
            Self::Ready
        } else {
            Self::Update
        }
    }

    /// The button's words.
    #[must_use]
    pub fn label(self, version: &str) -> String {
        match self {
            Self::Updating => "Updating…".to_owned(),
            Self::Restarting => "Restarting…".to_owned(),
            Self::Ready => "Restart".to_owned(),
            Self::Update => format!("Update to {version}"),
        }
    }

    /// Its accessible name.
    #[must_use]
    pub fn a11y(self, name: &str, version: &str) -> String {
        match self {
            Self::Updating => format!("Updating {name} to version {version}"),
            Self::Restarting => format!("Restarting {name} with version {version}"),
            Self::Ready => format!("Restart {name} with version {version}"),
            Self::Update => format!("Update {name} to version {version}"),
        }
    }

    /// The Restart tooltip.
    #[must_use]
    pub fn title(self, name: &str, version: &str) -> Option<String> {
        (self == Self::Ready).then(|| format!("Open a new {name} chat on {version}. Existing chats keep running their current version."))
    }

    #[must_use]
    pub fn busy(self) -> bool {
        matches!(self, Self::Updating | Self::Restarting)
    }
}

#[cfg(test)]
#[path = "agents_tests.rs"]
mod tests;
