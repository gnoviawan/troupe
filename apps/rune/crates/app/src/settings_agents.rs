//! Settings → Agents' "Available agents" (`AcpAgentsSettings.tsx`), the registry checks behind
//! it (`use-acp-registry-catalog.ts`, `use-acp-update-checks.ts`) and the agent updates of
//! #1964, which the launcher's `AgentUpdateCta` starts too. The rules are
//! `model::settings::agents`; this module sends what they ask for and draws the page.

use ui::overlay::FieldMenu as _;
use std::collections::{BTreeMap, BTreeSet};

use model::selector::{SupportedEntry, resolve_catalog_entries};
use model::settings::acp_v2;
use model::settings::agents::{self as rules, CheckReason, CtaStatus, Origin, Registry, Step, ToastTone, Updates};
use rune::{El, TextEdit, col, row, text};
use serde_json::{Value, json};
use theme::Tokens;
use troupe_protocol::ws::{WsError, WsRequestType};
use ui::overlay::{ConfirmDialog, ConfirmVariant, ToastKind};
use ui::settings::{StatusTone, card, described, filter, named_switch_row, status_word};
use ui::type_::{MONO_XS, TEXT_SM_MEDIUM, TEXT_XS};
use ui::{Button, ButtonSize, ButtonVariant, Input};

use crate::State;
use crate::composer::Host;
use crate::sync::{Pending, Shared};

const REMOVE_CONFIRM: &str = "remove-custom-agent";

/// An agent row's Copy JSON button in [`State::mark_copied`].
fn copy_json_key(entry: &str) -> String {
    format!("agent-json-{entry}")
}
/// How long after the link goes live the first background check waits.
const FIRST_CHECK_DELAY_S: f64 = 5.0;

/// A change this page wrote to `acp/agents`, settled by the write's answer.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Save {
    Update(String),
    Custom { name: String },
    Path { id: String, name: String },
    Clear { id: String, name: String },
    Remove { id: String, name: String },
    /// Onboarding saved a catalog-only agent: before its sign-in, or as the pick it lands on.
    Onboarding { name: String, sign_in: bool },
}

impl Save {
    /// The agent it changes, unless it is a new one.
    fn id(&self) -> Option<&str> {
        match self {
            Save::Update(id) | Save::Path { id, .. } | Save::Clear { id, .. } | Save::Remove { id, .. } => Some(id),
            Save::Custom { .. } | Save::Onboarding { .. } => None,
        }
    }
}

#[derive(Default)]
pub struct AgentsUi {
    pub registry: Registry,
    pub updates: Updates,
    pub filter: TextEdit,
    /// The path fields that were edited, by config id; an untouched field shows the saved command.
    pub paths: BTreeMap<String, TextEdit>,
    /// Configs whose path, clear or removal is being saved.
    pub busy: BTreeSet<String>,
    /// The custom agent the Remove confirm asks about: (config id, name).
    pub removing: Option<(String, String)>,
    /// When the last background check succeeded.
    checked_at: Option<f64>,
    /// When the last background check went out, and how many failed in a row since one
    /// succeeded: failures back off, so a flaky link does not check on every reconnect.
    attempted_at: Option<f64>,
    failures: u32,
    /// When the next background check is due.
    next_check: Option<f64>,
    background_out: bool,
    /// The page's writes not answered yet, and the list to restore if they fail.
    saves: Vec<Save>,
    before: Option<Vec<Value>>,
}

/// What an agents reply is for.
#[derive(Clone, Debug, PartialEq)]
pub enum AgentsCall {
    Snapshot(CheckReason),
    /// The registry opt-in an update's click carries, by config.
    OptIn(String),
    Install(String),
    /// An install from onboarding's agents step, by agent id.
    Onboarding(String),
}

/// `upsertAgentConfig` for the custom-agent dialog's append-or-replace write.
pub(crate) fn upsert_for_dialog(existing: &[Value], value: Value) -> Vec<Value> {
    rules::upsert(existing, value)
}

fn glyph(name: &str) -> &'static rune::Icon {
    theme::icons::named(name).expect("bundled icon")
}

impl State {
    /// The rows: the host catalog over the saved configs.
    pub(crate) fn agent_entries(&self) -> Vec<SupportedEntry> {
        resolve_catalog_entries(self.session.composer.selector.acp_catalog.as_ref(), &self.stored_configs())
    }

    pub(crate) fn raw_agents(&self) -> Vec<Value> {
        self.session.composer.agents.iter().map(|a| a.raw.clone()).collect()
    }

    /// The page opened: the configs and a fresh catalog.
    pub(crate) fn agents_page_opened(&mut self) {
        self.read_agents();
        self.refresh_acp_catalog();
    }

    // ----- registry checks -----

    /// The link is live: a background check soon after, unless one succeeded in the last 30
    /// minutes or failed recently (the tick throttles it). It waits a moment so the boot
    /// reads go first.
    pub(crate) fn agents_link_live(&mut self) {
        let soon = self.now + FIRST_CHECK_DELAY_S;
        self.agents_ui.next_check = Some(self.agents_ui.next_check.map_or(soon, |due| due.min(soon)));
    }

    /// The daily background check; returns when it is next due.
    pub(crate) fn agents_tick(&mut self, now: f64) -> Option<f64> {
        let due = self.agents_ui.next_check?;
        if due > now {
            return Some(due);
        }
        let ui = &mut self.agents_ui;
        ui.next_check = Some(now + rules::CHECK_INTERVAL_S);
        let allowed = rules::background_check_allowed_at(ui.checked_at, ui.attempted_at, ui.failures);
        if now >= allowed {
            self.agents_check(CheckReason::Background);
        } else if ui.failures > 0 {
            // Backing off after a failure: retry when the backoff ends.
            ui.next_check = Some(allowed.min(now + rules::CHECK_INTERVAL_S));
        }
        self.agents_ui.next_check
    }

    pub(crate) fn agents_check(&mut self, reason: CheckReason) {
        match reason {
            CheckReason::Manual if self.agents_ui.registry.checking => return,
            CheckReason::Manual => self.agents_ui.registry.checking = true,
            CheckReason::Background if self.agents_ui.background_out => return,
            CheckReason::Background => {
                self.agents_ui.background_out = true;
                self.agents_ui.attempted_at = Some(self.now);
            }
        }
        self.agents_ui.next_check.get_or_insert(self.now + rules::CHECK_INTERVAL_S);
        self.call(WsRequestType::FetchAcpRegistrySnapshot, json!({ "reason": reason.wire() }), Pending::Agents(AgentsCall::Snapshot(reason)));
    }

    pub(crate) fn agents_answered(&mut self, call: AgentsCall, result: Result<Option<Value>, WsError>) {
        match call {
            AgentsCall::Snapshot(reason) => self.agents_snapshot(reason, result),
            AgentsCall::OptIn(config_id) => {
                let result = result.map(|_| ()).map_err(|e| e.message);
                if result.is_ok() {
                    self.agents_ui.registry.applied();
                    // The opt-in changes what the catalog lists.
                    self.refresh_acp_catalog();
                }
                let step = self.agents_ui.updates.opted_in(&config_id, result);
                self.agents_run(step);
            }
            AgentsCall::Onboarding(agent_id) => self.onboarding_installed(&agent_id, result),
            AgentsCall::Install(config_id) => {
                let result = result.map_err(|e| e.message);
                let step = self.agents_ui.updates.installed(&config_id, result);
                self.agents_run(step);
            }
        }
    }

    fn agents_snapshot(&mut self, reason: CheckReason, result: Result<Option<Value>, WsError>) {
        let ui = &mut self.agents_ui;
        match reason {
            CheckReason::Manual => ui.registry.checking = false,
            CheckReason::Background => ui.background_out = false,
        }
        let snapshot = match result {
            Ok(snapshot) => snapshot.unwrap_or_default(),
            Err(e) => {
                if reason == CheckReason::Manual {
                    self.toasts.push(self.now, ToastKind::Error, e.message, None);
                } else {
                    self.agents_ui.failures = self.agents_ui.failures.saturating_add(1);
                    log::warn!("[useAcpUpdateChecks] Background registry update check failed: {}", e.message);
                }
                return;
            }
        };
        let summary = self.agents_ui.registry.on_snapshot(reason, &snapshot);
        if reason == CheckReason::Background {
            self.agents_ui.checked_at = Some(self.now);
            self.agents_ui.failures = 0;
            return;
        }
        let (tone, title, description) = rules::check_toast(summary.as_ref(), crate::mcp_catalog::local_time);
        let kind = match tone {
            ToastTone::Success => ToastKind::Success,
            ToastTone::Warning => ToastKind::Warning,
            ToastTone::Error => ToastKind::Error,
        };
        self.toasts.push(self.now, kind, title, description.as_deref());
    }

    // ----- updates -----

    /// `applyAgentUpdate` for a row or the launcher: the target registry's agent for the
    /// config's drift.
    pub(crate) fn agents_update(&mut self, config_id: &str, origin: Origin) {
        let entries = self.agent_entries();
        let drift = self.agents_drift(&entries);
        let Some(update) = drift.updates.get(config_id) else { return };
        let Some(agent) = self.agents_ui.registry.target().iter().find(|a| a.id == update.agent_id).cloned() else { return };
        let existing = self.session.composer.agents.iter().find(|a| a.id == config_id).map(|a| a.raw.clone());
        let opted_in = self.agents_ui.registry.active_remote;
        log::info!("[agents] updating {} to {}", agent.id, agent.version);
        let step = self.agents_ui.updates.start(config_id, agent, existing.as_ref(), opted_in, origin);
        self.agents_run(step);
    }

    /// The rows' drift, less updates applied and waiting on their restart: until the
    /// catalog refresh lands, the row still reports the old version.
    fn agents_drift(&self, entries: &[SupportedEntry]) -> rules::Drift {
        let acp = &self.session.chat.acp;
        rules::drift(&self.agents_ui.registry, entries).without_applied(|id| acp.pending_restart_version(id).map(str::to_owned))
    }

    fn agents_run(&mut self, step: Option<Step>) {
        let Some(step) = step else { return };
        match step {
            Step::OptIn(config_id) => {
                if let Err(message) = self.agents_ui.registry.can_apply() {
                    let step = self.agents_ui.updates.opted_in(&config_id, Err(message));
                    return self.agents_run(step);
                }
                self.call(WsRequestType::SetCatalogOptIn, json!({ "enabled": true }), Pending::Agents(AgentsCall::OptIn(config_id)));
            }
            Step::ReadCatalog => self.refresh_acp_catalog(),
            Step::Install { config_id, agent_id } => {
                self.command(WsRequestType::InstallAcpAgent, json!({ "agentId": agent_id }), Pending::Agents(AgentsCall::Install(config_id)));
            }
            Step::Save(patch) => {
                // Onto the config as saved now: a change made while the run went stays, and a
                // config removed meanwhile is not re-added.
                let id = patch.config_id.clone();
                let agents = self.raw_agents();
                let current = agents.iter().find(|a| a.get("id").and_then(Value::as_str) == Some(id.as_str()));
                let Some(config) = patch.apply(current) else {
                    let step = self.agents_ui.updates.saved(&id, Err("The agent was removed before its update was saved.".to_owned()));
                    return self.agents_run(step);
                };
                let next = rules::upsert(&agents, config);
                self.agents_save(Save::Update(id), next);
            }
            Step::Applied { config_id, version, name, origin } => {
                self.acp_step(model::acp::Event::AgentUpdateApplied(config_id, version.clone()));
                self.refresh_acp_catalog();
                self.toasts.push(self.now, ToastKind::Success, rules::applied_text(origin, &name, &version), None);
            }
            Step::Failed { config_id, name, message, origin } => {
                if origin == Origin::Launcher {
                    log::error!("[agentLauncher.updateSelectedAgent] Update failed for {config_id}: {message}");
                } else {
                    log::warn!("[agents] the update of {name} failed: {message}");
                }
                self.toasts.push(self.now, ToastKind::Error, message, None);
            }
        }
    }

    /// The catalog an update waits on answered.
    pub(crate) fn agents_catalog_read(&mut self, result: &Result<Value, String>) {
        for step in self.agents_ui.updates.catalog_read(result) {
            self.agents_run(Some(step));
        }
    }

    // ----- saved configs -----

    pub(crate) fn agents_save(&mut self, save: Save, next: Vec<Value>) {
        if !self.shared_read(Shared::AcpAgents) {
            return self.agents_settle(save, Err("The agent list was not read yet.".to_owned()));
        }
        if self.agents_ui.before.is_none() {
            self.agents_ui.before = Some(self.raw_agents());
        }
        self.agents_ui.saves.push(save);
        self.agents_edited(Some(Value::Array(next.clone())));
        self.write_shared(Shared::AcpAgents, Value::Array(next));
    }

    /// An `acp/agents` write answered. A write still on the wire carries this page's changes
    /// too, so they settle with the last one.
    pub(crate) fn agents_saved(&mut self, result: Result<(), String>) {
        if self.shared_writing(Shared::AcpAgents) {
            return;
        }
        if self.agents_ui.saves.is_empty() {
            self.session.sync.agents_superseded.clear();
            return;
        }
        let before = self.agents_ui.before.take().map(Value::Array);
        if result.is_err()
            && let Some(before) = self.session.sync.agreed.get(&Shared::AcpAgents).cloned().or(before)
        {
            // What the host is known to hold, with what another device changed meanwhile.
            self.agents_edited(Some(before));
        }
        for save in std::mem::take(&mut self.agents_ui.saves) {
            let kept = self.agent_kept_here(save.id());
            self.agents_settle(save, result.clone().and(kept));
        }
        self.session.sync.agents_superseded.clear();
    }

    fn agents_settle(&mut self, save: Save, result: Result<(), String>) {
        if let Save::Onboarding { name, sign_in } = &save {
            // `AgentSetupRow` toasts a sign-in that could not start; `landOnboarding` only logs.
            if let Err(message) = &result {
                log::warn!("[onboarding] Saving the chosen agent failed");
                if *sign_in {
                    self.toasts.push(self.now, ToastKind::Error, format!("Could not start sign-in: {message}"), None);
                }
            } else {
                log::info!("[onboarding] Saved {name}");
            }
            self.onboarding_saved(&result);
            return;
        }
        if let Save::Custom { name } = &save {
            if result.is_ok() {
                self.toasts.push(self.now, ToastKind::Success, format!("Agent \"{name}\" saved"), None);
            }
            self.custom_agent_saved(result);
            return;
        }
        let (ok, failed): (Option<String>, Option<String>) = match (&save, &result) {
            (Save::Custom { .. } | Save::Onboarding { .. }, _) => unreachable!("settled above"),
            (Save::Update(id), _) => {
                let step = self.agents_ui.updates.saved(id, result.clone());
                self.agents_run(step);
                return;
            }
            (Save::Path { name, .. }, Ok(())) => (Some(format!("{name} path updated")), None),
            (Save::Clear { name, .. }, Ok(())) => (Some(format!("{name} custom path cleared")), None),
            (Save::Remove { name, .. }, Ok(())) => (Some(format!("{name} removed")), None),
            (_, Err(message)) => (None, Some(message.clone())),
        };
        let id = match &save {
            Save::Path { id, .. } | Save::Clear { id, .. } | Save::Remove { id, .. } => id.clone(),
            Save::Update(_) | Save::Custom { .. } | Save::Onboarding { .. } => unreachable!("settled above"),
        };
        self.agents_ui.busy.remove(&id);
        if result.is_ok() {
            self.agents_ui.paths.remove(&id);
            if matches!(save, Save::Clear { .. } | Save::Remove { .. }) {
                self.acp_step(model::acp::Event::AgentConfigDeleted(id.clone()));
            }
            if matches!(save, Save::Remove { .. }) {
                self.agents_ui.removing = None;
            }
        }
        if let Some(message) = ok {
            self.toasts.push(self.now, ToastKind::Success, message, None);
        }
        if let Some(message) = failed {
            self.toasts.push(self.now, ToastKind::Error, message, None);
        }
    }

    fn agents_entry(&self, id: &str) -> Option<SupportedEntry> {
        self.agent_entries().into_iter().find(|e| e.id == id)
    }

    fn agents_save_path(&mut self, entry_id: &str) {
        let Some(entry) = self.agents_entry(entry_id) else { return };
        let Some(config) = entry.config.clone() else { return };
        let path = self.agents_ui.paths.get(&config.id).map_or_else(|| config.command.clone(), |e| e.text.clone());
        let value = match rules::with_path(&config, &path) {
            Ok(value) => value,
            Err(message) => {
                self.toasts.push(self.now, ToastKind::Error, message, None);
                return;
            }
        };
        self.agents_ui.busy.insert(config.id.clone());
        let next = rules::upsert(&self.raw_agents(), value);
        self.agents_save(Save::Path { id: config.id, name: entry.agent_name }, next);
    }

    /// Clear saved path and Remove: the saved config goes, by its stored id.
    fn agents_delete(&mut self, id: &str, name: &str, remove: bool) {
        self.agents_ui.busy.insert(id.to_owned());
        let next = rules::without(&self.raw_agents(), id);
        let save = if remove { Save::Remove { id: id.to_owned(), name: name.to_owned() } } else { Save::Clear { id: id.to_owned(), name: name.to_owned() } };
        self.agents_save(save, next);
    }

    fn agents_copy_json(&mut self, entry_id: &str, tx: &mut rune::Tx) {
        let Some(entry) = self.agents_entry(entry_id) else { return };
        let Some(config) = entry.config else {
            self.toasts.push(self.now, ToastKind::Error, "No saved config to copy.", None);
            return;
        };
        match rules::export_config(&config) {
            Ok(json) => {
                tx.copy(json);
                self.mark_copied(&copy_json_key(entry_id), tx);
            }
            Err(_) => {
                log::error!("[AcpAgentsSettings:copyJson] Failed to copy a custom agent config");
                self.toasts.push(self.now, ToastKind::Error, "Failed to copy JSON to clipboard.", None);
            }
        }
    }

    // ----- the launcher's update pill -----

    /// `AgentUpdateCta` for the launcher's agent: Update, then Updating… while the run goes.
    /// The composer-first launcher has no Restart: its next Send starts the new version.
    pub(crate) fn launcher_update_cta(&self, t: &'static Tokens, host: &Host, phone: bool) -> Option<El> {
        let Host::Launcher(_) = host else { return None };
        let picked = self.shown_agent_id(host)?;
        let entries = self.agent_entries();
        let entry = entries.iter().find(|e| e.config_id == picked || e.config.as_ref().is_some_and(|c| c.id == picked))?;
        let config_id = entry.config_id.clone();
        let running = self.agents_ui.updates.target(&config_id).map(|a| a.version.clone());
        let drift = self.agents_drift(&entries);
        let version = running.clone().or_else(|| drift.updates.get(&config_id).map(|u| u.to_version.clone()))?;
        let name = entry.config.as_ref().map_or(entry.agent_name.as_str(), |c| c.name.as_str());
        let status = CtaStatus::of(running.is_some(), false, false);
        Some(ui::chat::lifecycle::update_cta(
            t,
            format!("agent-update-cta-{}", host.key()),
            &status.label(&version),
            &status.a11y(name, &version),
            status.busy(),
            phone,
            move |s: &mut State| s.agents_update(&config_id, Origin::Launcher),
        ))
    }
}

// ----- the page -----

fn tone(t: rules::Tone) -> StatusTone {
    match t {
        rules::Tone::Success => StatusTone::Success,
        rules::Tone::Warning => StatusTone::Warning,
        rules::Tone::Muted => StatusTone::Muted,
    }
}

/// The "Available agents" group.
pub fn available(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) -> El {
    let ui = &s.agents_ui;
    let checking = ui.registry.checking;
    let check = Button::new("Check for updates")
        .variant(ButtonVariant::Secondary)
        .size(ButtonSize::Xs)
        .icon(glyph("RefreshCw"))
        .disabled(checking)
        .build(t)
        .key("check-updates")
        .on_press(|s: &mut State| s.agents_check(CheckReason::Manual));
    let add = Button::new("Add custom agent")
        .variant(ButtonVariant::Secondary)
        .size(ButtonSize::Xs)
        .icon(glyph("Plus"))
        .build(t)
        .key("add-custom-agent")
        .on_press(|s: &mut State| s.custom_agent_open());
    let meta = ui.registry.last_checked_at.as_deref().map(crate::mcp_catalog::local_time).and_then(|at| ui.registry.meta(&at));
    let entries = s.agent_entries();
    let drift = s.agents_drift(&entries);
    let visible = rules::filter(&entries, &ui.filter.text);
    let field = filter(
        t,
        "agents-filter",
        &ui.filter,
        "Filter agents",
        "Filter agents",
        phone,
        |e| e.on_edit_menu(|s: &mut State| &mut s.agents_ui.filter),
        |e| e.on_press(|s: &mut State| s.agents_ui.filter = TextEdit::new("")),
    );
    let mut content = vec![field];
    if let Some(meta) = meta {
        content.insert(0, text(meta).key("agents-meta").font(TEXT_XS).color(t.colors.muted_foreground).wrap());
    }
    if visible.is_empty() {
        let clear = Button::new("Clear filter")
            .variant(ButtonVariant::Secondary)
            .size(ButtonSize::Xs)
            .build(t)
            .key("clear-filter")
            .on_press(|s: &mut State| s.agents_ui.filter = TextEdit::new(""));
        content.push(
            col()
                .key("agents-empty")
                .w_full()
                .items_center()
                .gap(12.0)
                .px(16.0)
                .py(32.0)
                .radius(8.0)
                .border(1.0, t.colors.border)
                .child(text(format!("No agents match \"{}\".", ui.filter.text.trim())).font(TEXT_XS).color(t.colors.muted_foreground))
                .child(clear),
        );
    } else {
        let rows = visible.into_iter().map(|e| agent_row(s, t, e, &drift, phone)).collect();
        content.push(card(t, "agents-card", rows));
    }
    if let Some((id, name)) = ui.removing.clone() {
        let busy = ui.busy.contains(&id);
        ConfirmDialog::new(
            REMOVE_CONFIRM,
            format!("Remove \"{name}\"?"),
            "It leaves Agent chats and its saved configuration is deleted. This cannot be undone.",
        )
        .variant(ConfirmVariant::Danger)
        .confirm_label("Remove")
        .loading(busy)
        .loading_label("Removing…")
        .open(true)
        .on_cancel(|s: &mut State| s.agents_ui.removing = None)
        .on_confirm(move |s: &mut State| s.agents_delete(&id, &name, true))
        .build(t, layer);
    }
    crate::settings_agents_custom::build(s, t, layer);
    described(t, "settings-available-agents", "Available agents", "Installed coding agents and registry updates.", vec![add, check], content)
}

fn small(words: String, color: rune::Color, key: &str) -> El {
    text(words).key(key.to_owned()).font(TEXT_XS).color(color).wrap().max_lines(2)
}

fn agent_row(s: &State, t: &'static Tokens, entry: &SupportedEntry, drift: &rules::Drift, phone: bool) -> El {
    let c = &t.colors;
    let catalog = s.session.composer.selector.acp_catalog.as_ref();
    let warm = rules::warm_state(&s.session.chat.acp, &entry.config_id);
    let (label, status_tone, pending) = rules::status(warm, entry);
    let update = drift.updates.get(&entry.config_id);
    let latest = update.is_none() && drift.latest.contains(&entry.config_id);
    let icon_data = ui::agent_icon::AgentIconData {
        agent_id: Some(entry.config_id.clone()),
        template_id: Some(entry.id.clone()),
        name: Some(entry.agent_name.clone()),
        icon: entry.config.as_ref().and_then(|c| c.icon.clone()),
        definition_icon: None,
    };
    let tile = row().key("icon").size(28.0, 28.0).center().radius(6.0).fill(c.muted).child(crate::agent_icons::view(s, t, &icon_data, 20.0));
    let mut head = row().key("head").w_full().min_h(28.0).gap(8.0).items_center().child(
        text(entry.agent_name.clone()).font(TEXT_SM_MEDIUM).color(c.foreground).single_line().truncate().min_w(0.0),
    );
    if !entry.version.is_empty() {
        head = head.child(text(format!("v{}", entry.version)).font(MONO_XS).color(c.muted_foreground).single_line());
    }
    let badge = |words: String, color: rune::Color, key: &str| {
        row().key(key.to_owned()).px(6.0).radius(4.0).fill(c.muted).child(text(words).font(MONO_XS).color(color).single_line())
    };
    if let Some(u) = update {
        head = head.child(badge(format!("{} → {}", u.from_version, u.to_version), c.connection, "drift"));
    } else if latest {
        head = head.child(badge("Latest".to_owned(), c.success, "latest"));
    }
    head = head.child(rune::el().key("spacer").grow(1.0)).child(status_word(t, "status", tone(status_tone), label, pending));
    let running = s.agents_ui.updates.running(&entry.config_id);
    if let Some(u) = update.filter(|_| entry.config.is_some()) {
        let config_id = entry.config_id.clone();
        head = head.child(
            Button::new(if running { "Updating…".to_owned() } else { format!("Update to {}", u.to_version) })
                .variant(ButtonVariant::Outline)
                .size(ButtonSize::Xs)
                .disabled(running)
                .build(t)
                .key("update")
                .label(format!("Update to {} ({})", u.to_version, entry.agent_name))
                .on_press(move |s: &mut State| s.agents_update(&config_id, Origin::Settings)),
        );
    }
    let mut body = col().key("body").grow(1.0).min_w(0.0).items_stretch().child(head);
    if !entry.description.is_empty() {
        body = body.child(small(entry.description.clone(), c.muted_foreground, "description"));
    }
    if let Some(guide) = model::selector::entries::install_guide(entry) {
        body = body
            .child(text(guide.text).key("warning").font(TEXT_XS).color(c.warning).wrap().mt(4.0).selectable(true))
            .child(ui::composer::selector::setup::guide_actions(t, "guide", guide, phone, true, |s: &mut State, act, _: &mut rune::Tx| s.install_guide_act(act)).mt(6.0));
    } else if let Some(line) = rules::warning_line(entry, catalog) {
        body = body.child(small(line, c.warning, "warning").mt(4.0));
    }
    if rules::shows_path_editor(entry) {
        body = body.child(path_editor(s, t, entry, phone));
    }
    if let Some(expected) = rules::manual_expected(entry, catalog) {
        body = body.child(text(expected).key("expected").font(MONO_XS).color(c.muted_foreground).wrap().mt(4.0));
    }
    body = body.children(crate::login_terminal::opencode::settings_row(s, t, entry));
    if acp_v2::is_offered(&entry.id) {
        body = body.child(acp_v2_switch(s, t, entry));
    }
    if rules::is_custom(entry)
        && let Some(config) = &entry.config
    {
        let (copy_id, id, name) = (entry.id.clone(), config.id.clone(), entry.agent_name.clone());
        let busy = s.agents_ui.busy.contains(&config.id);
        let (copy_label, copy_glyph) = s.copy_words(&copy_json_key(&entry.id), "Copy JSON");
        let copy = Button::new(copy_label)
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Sm)
            .icon(copy_glyph)
            .build(t)
            .key("copy-json")
            .on_press(move |s: &mut State, tx: &mut rune::Tx| s.agents_copy_json(&copy_id, tx));
        let remove = Button::new("Remove")
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Sm)
            .disabled(busy)
            .build(t)
            .key("remove")
            .on_press(move |s: &mut State| s.agents_ui.removing = Some((id.clone(), name.clone())));
        body = body.child(row().key("custom-actions").mt(6.0).gap(4.0).child(copy).child(remove));
    }
    row()
        .key(format!("agent-row-{}", entry.id))
        .role("group")
        .label(entry.agent_name.clone())
        .w_full()
        .gap(12.0)
        .px(16.0)
        .py(12.0)
        .items_start()
        .child(tile)
        .child(body)
}

/// `AcpV2Switch`.
fn acp_v2_switch(s: &State, t: &'static Tokens, entry: &SupportedEntry) -> El {
    let agents = s.settings.get(acp_v2::SETTING);
    let on = acp_v2::is_on(agents, &entry.config_id);
    let next = acp_v2::with(agents, &entry.config_id, !on);
    let help = format!(
        "Talk to {} with the next version of the Agent Client Protocol. Applies the next time the agent starts.",
        entry.agent_name
    );
    let name = format!("ACP v2 (preview) for {}", entry.agent_name);
    named_switch_row(t, &format!("acp-v2-{}", entry.id), "ACP v2 (preview)", &name, &help, on, move |e| {
        e.on_press(move |s: &mut State| s.set_setting(acp_v2::SETTING, next.clone()))
    })
    .px(0.0)
    .pt(8.0)
    .pb(0.0)
}

/// `AgentPathEditor`: the binary's path, Save path and (for a registry agent) Clear saved path.
fn path_editor(s: &State, t: &'static Tokens, entry: &SupportedEntry, phone: bool) -> El {
    let Some(config) = entry.config.clone() else { return rune::el() };
    let id = config.id.clone();
    let saving = s.agents_ui.busy.contains(&id);
    let fallback = TextEdit::new(&config.command);
    let edit = s.agents_ui.paths.get(&id).unwrap_or(&fallback);
    let (lens_id, command) = (id.clone(), config.command.clone());
    let input = Input::new(edit)
        .label(format!("{} executable path", entry.agent_name))
        .placeholder("Path to ACP binary")
        .disabled(saving)
        .build(t)
        // Unique per agent, so the text field menu refocuses this agent's field.
        .key(format!("path-input-{id}"))
        .h(if phone { 44.0 } else { 28.0 })
        .on_edit_menu(move |s: &mut State| s.agents_ui.paths.entry(lens_id.clone()).or_insert_with(|| TextEdit::new(&command)));
    let empty = edit.text.trim().is_empty();
    let entry_id = entry.id.clone();
    let save = Button::new("Save path")
        .size(ButtonSize::Sm)
        .disabled(saving || empty)
        .build(t)
        .key("save-path")
        .on_press(move |s: &mut State| s.agents_save_path(&entry_id));
    let mut actions = row().key("path-actions").gap(8.0).items_center().child(save);
    if !rules::is_custom(entry) {
        let name = entry.agent_name.clone();
        actions = actions.child(
            Button::new("Clear saved path")
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Sm)
                .disabled(saving)
                .build(t)
                .key("clear-path")
                .on_press(move |s: &mut State| s.agents_delete(&id, &name, false)),
        );
    }
    col().key("path-editor").mt(8.0).gap(8.0).items_stretch().child(input).child(actions)
}

#[cfg(test)]
#[path = "settings_agents_tests.rs"]
mod tests;
