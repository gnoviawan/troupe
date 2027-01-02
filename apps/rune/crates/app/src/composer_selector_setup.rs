//! The selector's in-picker agent setup (`useProviderSetup`, `useSelectorAgentSignIn`,
//! `useAgentSignIn`): save the agent's config the way the launcher's explicit pick does (one
//! write, rolled back when it fails), start the agent in the composer's folder to read its
//! models, and run the sign-in it asks for. Typed keys go to the host only; they are never
//! logged or kept after the press.

use client::http::{HttpError, HttpRequest, Method};
use model::acp::{Event, PrepareOptions, PrepareRequest};
use model::selector::{self as sel, PrepareError, SaveState, SetupPhase};
use model::settings::agents::{
    Derived, RegistryAgent, derive_agent_config, is_managed_npm, platform_arch,
};
use serde_json::{Map, Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};
use ui::composer::selector::{AuthMethodView, SelectorAct, SetupView, SignInView};
use ui::overlay::ToastKind;

use crate::State;
use crate::composer::{Draft, Host};
use crate::composer_selector::SelectorCall;
use crate::composer_selector_view::tab_in;
use crate::sync::{Pending, Shared};

/// An authenticate the picker started on a config's live agent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SelectorSignIn {
    pub agent_id: String,
    pub config_id: String,
    pub method_id: String,
}

/// An install the picker started, settled by `selector_installed`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SelectorInstall {
    pub host: Host,
    pub config_id: String,
    pub agent_id: String,
    pub name: String,
    pub env: Map<String, Value>,
}

/// Archive target `env` for an archive install from `/acp/catalog`, matching
/// `supported-acp-agents.ts` / `agent-setup.ts`. Managed-npm installs get `{}`.
fn archive_install_env(catalog: Option<&Value>, agent_id: &str) -> Map<String, Value> {
    if is_managed_npm(agent_id) {
        return Map::new();
    }
    let Some(catalog) = catalog else {
        return Map::new();
    };
    let Some(platform) = platform_arch(catalog) else {
        return Map::new();
    };
    let Some(agent) = catalog
        .get("agents")
        .and_then(Value::as_array)
        .and_then(|agents| {
            agents
                .iter()
                .find(|a| a.get("id").and_then(Value::as_str) == Some(agent_id))
        })
    else {
        return Map::new();
    };
    let Some(distribution) = agent.get("distribution").and_then(Value::as_object) else {
        return Map::new();
    };
    let name = agent
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or(agent_id)
        .to_owned();
    let registry = RegistryAgent {
        id: agent_id.to_owned(),
        name,
        version: String::new(),
        description: String::new(),
        distribution: distribution.clone(),
    };
    match derive_agent_config(&registry, &platform) {
        Derived::NeedsInstall {
            archive_url: Some(_),
            env,
            ..
        } => env,
        _ => Map::new(),
    }
}

/// `installedBinaryConfig`: the launch config for an installed agent from the host's
/// `{ command, args }`, preserving archive target `env` (plus any host `outcome.env`).
pub(crate) fn installed_config(install: &SelectorInstall, outcome: Option<&Value>) -> Option<Value> {
    let command = outcome?
        .get("command")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|c| !c.is_empty())?;
    let args: Vec<Value> = outcome
        .and_then(|o| o.get("args"))
        .and_then(Value::as_array)
        .map(|a| a.iter().filter(|v| v.is_string()).cloned().collect())
        .unwrap_or_default();
    let mut env = Map::new();
    for (k, v) in install.env.iter().chain(
        outcome
            .and_then(|o| o.get("env"))
            .and_then(Value::as_object)
            .into_iter()
            .flatten(),
    ) {
        if v.is_string() {
            env.insert(k.clone(), v.clone());
        }
    }
    Some(json!({
        "id": install.config_id,
        "configId": install.config_id,
        "name": install.name,
        "templateId": install.agent_id,
        "command": command,
        "args": args,
        "env": Value::Object(env),
        "allowTerminal": false,
    }))
}

/// The config list a setup save replaced, kept to roll back when the write fails.
pub(crate) struct SetupSave {
    host: Host,
    pub(crate) config_id: String,
    previous: Vec<Value>,
    installed_name: Option<String>,
}

impl State {
    fn setup_tab(&self, host: &Host) -> Option<sel::AgentTab> {
        let id = self.draft(host)?.selector.setup_config_id.clone()?;
        let ctx = self.selector_ctx(host);
        let projection = self.selector_projection(host, &ctx);
        tab_in(&projection, &id)
    }

    /// `start`: save the tab's config (`saveAgentConfig`: optimistic, rolled back on failure).
    /// A tab with no config yet whose agent the host can install installs it first, so
    /// "Set up" is never a dead button.
    pub(crate) fn selector_setup_start(&mut self, host: &Host) {
        let Some(tab) = self.setup_tab(host) else {
            return;
        };
        let Some(config) = tab
            .entry
            .as_ref()
            .and_then(|e| e.config.as_ref())
            .or(tab.config.as_ref())
        else {
            if tab.entry.as_ref().is_some_and(|e| e.installable) {
                self.selector_install(host, &tab.config_id);
            }
            return;
        };
        let value = if config.raw.is_object() {
            config.raw.clone()
        } else {
            serde_json::to_value(config).unwrap_or(Value::Null)
        };
        let config_id = config.id.clone();
        self.selector_save_config(host, config_id, value, None);
    }

    /// Saves one agent config into `acp/agents` (append or replace by id); once the write
    /// lands the agent starts in the composer's folder to read its models.
    fn selector_save_config(
        &mut self,
        host: &Host,
        config_id: String,
        value: Value,
        installed_name: Option<String>,
    ) {
        if !value.is_object()
            || self.session.composer.selector.setup_save.is_some()
            || self
                .draft(host)
                .is_some_and(|d| d.selector.setup_save == SaveState::Saving)
        {
            return;
        }
        let previous: Vec<Value> = self.session.composer.agents.iter().map(|a| a.raw.clone()).collect();
        let mut next = previous.clone();
        match next
            .iter_mut()
            .find(|c| c.get("id").and_then(Value::as_str) == Some(config_id.as_str()))
        {
            Some(slot) => *slot = value,
            None => next.push(value),
        }
        log::info!("[composer] saving an agent config so the chat can switch to it");
        self.draft_mut(host).selector.setup_save = SaveState::Saving;
        self.session.composer.selector.setup_save = Some(SetupSave {
            host: host.clone(),
            config_id,
            previous,
            installed_name,
        });
        self.agents_edited(Some(Value::Array(next.clone())));
        self.write_shared(Shared::AcpAgents, Value::Array(next));
        if self.session.composer.selector.setup_save.is_some() && !self.shared_read(Shared::AcpAgents) {
            self.selector_agents_saved(Err("The agent list was not read yet.".to_owned()));
        }
    }

    /// `install` (`useAgentSwitch`): the host installs the tab's agent (`install_acp_agent`,
    /// the agent id only); one install runs at a time and the tab shows "Installing…".
    pub(crate) fn selector_install(&mut self, host: &Host, config_id: &str) {
        if self.session.composer.selector.installing.is_some() {
            return;
        }
        let ctx = self.selector_ctx(host);
        let projection = self.selector_projection(host, &ctx);
        let Some(entry) = tab_in(&projection, config_id)
            .and_then(|tab| tab.entry)
            .filter(|e| e.installable)
        else {
            log::info!("[composer] the picked agent cannot be installed from the selector");
            return;
        };
        let env = archive_install_env(self.session.composer.selector.acp_catalog.as_ref(), &entry.id);
        log::info!("[composer] installing an agent from the selector");
        self.session.composer.selector.installing = Some(SelectorInstall {
            host: host.clone(),
            config_id: config_id.to_owned(),
            agent_id: entry.id.clone(),
            name: entry.agent_name.clone(),
            env,
        });
        self.command(
            WsRequestType::InstallAcpAgent,
            json!({ "agentId": entry.id }),
            Pending::Selector(SelectorCall::Install(config_id.to_owned())),
        );
    }

    /// The picker's install answered (`installSupportedAgent`): the launch config from the
    /// host's `{ command, args }` is saved and the agent starts to read its models; the
    /// catalog reads again so the tab turns ready. A failure toasts and saves nothing.
    pub(crate) fn selector_installed(
        &mut self,
        config_id: &str,
        result: Result<Option<Value>, WsError>,
    ) {
        if self
            .session.composer
            .selector
            .installing
            .as_ref()
            .is_none_or(|i| i.config_id != config_id)
        {
            return;
        }
        let Some(install) = self.session.composer.selector.installing.take() else {
            return;
        };
        let outcome = match result {
            Ok(outcome) => outcome,
            Err(error) => {
                log::warn!("[composer] installing an agent from the selector failed");
                let message = format!("Failed to install {}: {}", install.name, error.message);
                self.toast_error(&message, "");
                return;
            }
        };
        let Some(config) = installed_config(&install, outcome.as_ref()) else {
            log::warn!("[composer] the agent install did not return a command to run");
            let message = format!(
                "Failed to install {}: the install did not return a command to run.",
                install.name
            );
            self.toast_error(&message, "");
            return;
        };
        log::info!("[composer] an agent installed from the selector");
        self.refresh_acp_catalog();
        if self.session.composer.drafts.contains_key(&install.host) {
            self.selector_save_config(
                &install.host,
                install.config_id.clone(),
                config,
                Some(install.name.clone()),
            );
        }
    }

    /// The `acp/agents` write settled; `sync.rs` waits until the `AcpAgents` write queue
    /// drains before calling this, so a later unrelated write queued behind a selector save
    /// also delays clearing `setup_save` and showing the install toast.
    pub(crate) fn selector_agents_saved(&mut self, result: Result<(), String>) {
        let Some(save) = self.session.composer.selector.setup_save.take() else {
            return;
        };
        match result {
            Ok(()) => {
                if let Some(draft) = self.session.composer.drafts.get_mut(&save.host) {
                    draft.selector.setup_save = SaveState::Idle;
                }
                self.selector_setup_prepare(&save.host, &save.config_id, false);
                if let Some(name) = save.installed_name {
                    self.launcher_takes_installed(&save.host, &save.config_id);
                    self.toasts.push(
                        self.now,
                        ToastKind::Success,
                        format!("{} installed", name),
                        None,
                    );
                }
            }
            Err(message) => {
                log::warn!("[composer] saving an agent config failed");
                let held = self.session.sync.agreed.get(&Shared::AcpAgents).cloned();
                self.agents_edited(Some(held.unwrap_or(Value::Array(save.previous))));
                if let Some(draft) = self.session.composer.drafts.get_mut(&save.host) {
                    draft.selector.setup_save = SaveState::Failed { message: message.clone() };
                }
                // The install view has no failed state of its own: it offers Install again.
                if let Some(name) = save.installed_name {
                    self.toast_error(&format!("Failed to install {name}: {message}"), "");
                }
            }
        }
    }

    /// `handleInstallAgent`: the launcher selects the agent it installed, and its panel shows
    /// that agent's models in place of the install view.
    fn launcher_takes_installed(&mut self, host: &Host, config_id: &str) {
        if !matches!(host, Host::Launcher(_)) {
            return;
        }
        if let Some(draft) = self.session.composer.drafts.get_mut(host)
            && draft.selector.view.as_deref() == Some(config_id)
        {
            draft.selector.view = None;
        }
        self.select_launcher_agent(host, config_id);
    }

    /// `prepare`: start the agent in the composer's folder; a retry drops the recorded failure.
    pub(crate) fn selector_setup_prepare(&mut self, host: &Host, config_id: &str, fresh: bool) {
        self.selector_setup_prepare_with(host, config_id, fresh, true);
    }

    /// A manual catalog refresh is the user's new intent, so its spawn failure may surface.
    pub(crate) fn selector_refresh_prepare(&mut self, host: &Host, config_id: &str) {
        self.selector_setup_prepare_with(host, config_id, true, false);
        let cwd = self.selector_ctx(host).cwd;
        if !cwd.is_empty()
            && self
                .session
                .chat
                .acp
                .preparing_chat_keys
                .contains_key(&model::acp::State::prepare_key(config_id, &cwd))
        {
            self.session
                .composer
                .selector
                .manual_catalog_refreshes
                .insert(model::acp::State::prepare_key(config_id, &cwd));
        }
    }

    fn selector_setup_prepare_with(&mut self, host: &Host, config_id: &str, fresh: bool, silent: bool) {
        let cwd = self.selector_ctx(host).cwd;
        if cwd.is_empty() || !self.session.composer.agents.iter().any(|a| a.id == config_id) {
            return;
        }
        if fresh {
            self.acp_step(Event::CancelPreparedChat(model::acp::State::prepare_key(
                config_id, &cwd,
            )));
        }
        let request = PrepareRequest(
            config_id.to_owned(),
            cwd,
            None,
            self.project_of(host),
            Some(PrepareOptions { silent }),
        );
        self.acp_step(Event::PrepareChat(request));
    }

    /// Opening a tab's setup: a stored config not running yet starts now.
    pub(crate) fn selector_setup_opened(&mut self, host: &Host) {
        let Some(tab) = self.setup_tab(host) else {
            return;
        };
        let cwd = self.selector_ctx(host).cwd;
        let status = self.session.chat.acp.prepare_status(&tab.config_id, &cwd);
        if self.session.composer.agents.iter().any(|a| a.id == tab.config_id)
            && !status.prepared
            && !status.preparing
            && status.error.is_none()
        {
            self.selector_setup_prepare(host, &tab.config_id, false);
        }
    }

    /// `PanelAgentSetup`'s `onReady`: once the agent's models are known, an open panel or sheet
    /// leaves the setup screen and shows them. Whether one changed.
    pub(crate) fn selector_setup_tick(&mut self) -> bool {
        let ready: Vec<(Host, String)> = self
            .open_selector_hosts()
            .into_iter()
            .filter_map(|host| {
                let setup = self.selector_setup_view(&host, self.draft(&host)?)?;
                (setup.phase == SetupPhase::Ready).then_some((host, setup.tab.config_id))
            })
            .collect();
        for (host, config_id) in &ready {
            log::info!("[composer] an agent is set up from the selector; showing its models");
            self.selector_act_plain(host, SelectorAct::SetupBack);
            self.selector_open_agent(host, config_id);
        }
        !ready.is_empty()
    }

    /// `retry`: save again after a failed save, else start the agent again.
    pub(crate) fn selector_setup_retry(&mut self, host: &Host) {
        let failed = self
            .draft(host)
            .is_some_and(|d| matches!(d.selector.setup_save, SaveState::Failed { .. }));
        if failed {
            self.draft_mut(host).selector.setup_save = SaveState::Idle;
            self.selector_setup_start(host);
            return;
        }
        if let Some(tab) = self.setup_tab(host) {
            self.selector_setup_prepare(host, &tab.config_id, true);
        }
    }

    /// Save the Factory key on the host, then detach the live agent and prepare again.
    pub(crate) fn save_factory_key(&mut self, host: &Host, config_id: &str) {
        let Some(draft) = self.draft(host) else {
            return;
        };
        if draft.factory_key_saving {
            return;
        }
        let key = model::js_trim(&draft.factory_key.text).to_owned();
        if key.is_empty() {
            return;
        }
        let Some(config) = self
            .session.composer
            .agents
            .iter()
            .find(|a| a.id == config_id)
            .map(|a| a.raw.clone())
        else {
            self.toast_error("Factory API key could not be stored.", "");
            return;
        };
        self.draft_mut(host).factory_key_saving = true;
        let request = HttpRequest {
            method: Method::Post,
            path: "/acp/factory-key".into(),
            body: Some(json!({ "config": config, "key": key })),
            command_id: None,
        };
        match &mut self.session.host {
            Some(link) => link.request(
                request,
                crate::host::Fetch::FactoryKeySave {
                    host: host.clone(),
                    config_id: config_id.to_owned(),
                },
            ),
            None => {
                self.draft_mut(host).factory_key_saving = false;
                self.toast_error("Factory API key could not be stored.", "");
            }
        }
    }

    /// The Factory key save answered. The key itself is never logged.
    pub(crate) fn factory_key_saved(
        &mut self,
        host: Host,
        config_id: String,
        result: Result<serde_json::Value, HttpError>,
    ) {
        if let Some(draft) = self.session.composer.drafts.get_mut(&host) {
            draft.factory_key_saving = false;
        }
        match result {
            Ok(_) => {
                if let Some(draft) = self.session.composer.drafts.get_mut(&host) {
                    draft.factory_key_open = false;
                    draft.factory_key = crate::composer_selector::fresh_search();
                }
                let cwd = self.selector_ctx(&host).cwd;
                self.session.chat.acp.detach_for_new_credentials(&config_id, &cwd);
                if let Some(project) = self.project_of(&host) {
                    self.acp_step(Event::RenewAgentCredentials(config_id.clone(), project));
                }
                log::info!("[composer] a Factory API key was stored");
                self.selector_setup_prepare(&host, &config_id, true);
            }
            Err(error) => {
                log::warn!(
                    "[AgentLauncher.handleSaveFactoryKey] Factory key validation or storage failed"
                );
                let message = match &error {
                    HttpError::Refused { message, .. } => message.clone(),
                    HttpError::Network(detail) => detail.clone(),
                    HttpError::InProgress => error.to_string(),
                };
                let message = if message.is_empty() {
                    "Factory API key could not be stored.".to_owned()
                } else {
                    message
                };
                self.toast_error(&message, "");
            }
        }
    }

    /// A sign-in method pressed (`handleAuthMethod`), with the typed key or gateway when the
    /// method takes one. Agent, key and gateway methods reach `authenticate`; a terminal method
    /// opens its login terminal (`login_terminal`).
    pub(crate) fn selector_sign_in(
        &mut self,
        host: &Host,
        config_id: &str,
        method_id: &str,
        input: Option<Value>,
    ) {
        if self.claude_sign_in_picker(host, config_id, method_id) || self.opencode_sign_in_picker(host, config_id, method_id) {
            return;
        }
        let cwd = self.selector_ctx(host).cwd;
        let project = self.project_of(host);
        let Some(agent_id) = self
            .session.chat
            .acp
            .live_agent_for(config_id, &cwd, project.as_deref())
        else {
            self.toast_error(
                "Agent is not connected. Use Retry to reconnect, then sign in again.",
                "",
            );
            return;
        };
        let method = self.raw_auth_method(&agent_id, method_id);
        let kind = self
            .auth_methods(&agent_id)
            .into_iter()
            .find(|m| m.id == method_id)
            .map(|m| m.kind);
        match kind.as_deref() {
            Some("terminal") => {
                // The login runs in a terminal tab; its exit signs the agent in.
                if let Some(method) = method {
                    self.login_terminal_begin(host, config_id, &agent_id, &method);
                }
                return;
            }
            Some("agent" | "api-key" | "gateway") => {}
            // `env_var` and future method types are guidance only; React cannot run them either.
            _ => {
                self.toast_error("This sign-in method is not supported yet.", "");
                return;
            }
        }
        log::info!("[composer] signing in to an agent from the selector");
        if let Some(draft) = self.session.composer.drafts.get_mut(host) {
            draft.selector_api_key = crate::composer_selector::fresh_search();
            draft.selector_gateway_key = crate::composer_selector::fresh_search();
        }
        self.session.composer.selector.signing_in.insert(
            agent_id.clone(),
            SelectorSignIn {
                agent_id: agent_id.clone(),
                config_id: config_id.to_owned(),
                method_id: method_id.to_owned(),
            },
        );
        // The agent's browser or device-code prompts show in the shared sign-in dialog
        // (`agent_auth`), which names the agent from `selector_sign_in_name`.
        self.acp_step(Event::AuthenticateAgent(
            agent_id,
            method_id.to_owned(),
            input,
        ));
    }

    /// The methods a live agent advertises, classified as `partitionAuthMethods` does: `agent`
    /// (or untyped) and `terminal` methods run from a button, an agent method that takes a
    /// typed key (`takesApiKey`) shows its key form, the `gateway` method needs a base URL
    /// first, and `env_var` or any future type is guidance only.
    fn auth_methods(&self, agent_id: &str) -> Vec<AuthMethodView> {
        let methods = self
            .session.chat
            .acp
            .agents
            .get(agent_id)
            .and_then(|a| a.get("authMethods"))
            .and_then(Value::as_array);
        let mut methods: Vec<AuthMethodView> = methods
            .into_iter()
            .flatten()
            .filter_map(|m| {
                let id = m.get("id").and_then(Value::as_str)?.to_owned();
                if id.trim().is_empty() {
                    return None;
                }
                let name = m
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or(&id)
                    .to_owned();
                let takes_key = m.get("takesApiKey") == Some(&Value::Bool(true));
                let kind = match (m.get("type").and_then(Value::as_str), id.as_str()) {
                    (_, "gateway") => "gateway",
                    (Some("terminal"), _) => "terminal",
                    (Some("agent") | None, _) if takes_key => "api-key",
                    (Some("agent") | None, _) => "agent",
                    _ => "guidance",
                };
                Some(AuthMethodView {
                    id,
                    name,
                    description: m
                        .get("description")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                    kind: kind.to_owned(),
                })
            })
            .collect();
        crate::agent_auth::cancel::device_code_first(&mut methods, |m| m.id.as_str(), self.host_is_local());
        methods
    }

    /// The advertised method `method_id` as the host sent it (a terminal method's `args` and
    /// `env` ride on it).
    fn raw_auth_method(&self, agent_id: &str, method_id: &str) -> Option<Value> {
        let methods = self
            .session
            .chat
            .acp
            .agents
            .get(agent_id)?
            .get("authMethods")?
            .as_array()?;
        methods
            .iter()
            .find(|m| m.get("id").and_then(Value::as_str) == Some(method_id))
            .cloned()
    }

    /// The setup screen the panel draws for `draft`'s open setup tab.
    pub(crate) fn selector_setup_view<'a>(
        &'a self,
        host: &Host,
        draft: &'a Draft,
    ) -> Option<SetupView<'a>> {
        let id = draft.selector.setup_config_id.clone()?;
        let ctx = self.selector_ctx(host);
        let projection = self.selector_projection(host, &ctx);
        let tab = tab_in(&projection, &id)?;
        let stored = self.session.composer.agents.iter().any(|a| a.id == tab.config_id);
        let status = self.session.chat.acp.prepare_status(&tab.config_id, &ctx.cwd);
        let known = sel::known_catalog(
            &self.session.chat.acp,
            &self.session.composer.selector.catalogs,
            &ctx.cwd,
            &tab.config_id,
        )
        .is_some();
        let error = status.error.as_ref().and_then(PrepareError::from_value);
        // A saved list does not end a sign-in opened over it, and a quick chat has no folder to
        // start the agent in, so its setup ends with the save.
        let signed_out = error.as_ref().is_some_and(PrepareError::is_auth);
        let models_known = status.prepared || ctx.cwd.is_empty() || (known && !signed_out);
        let phase = sel::setup_phase(
            stored,
            &draft.selector.setup_save,
            models_known,
            error.as_ref(),
        );
        let command = tab
            .entry
            .as_ref()
            .and_then(|e| e.config.as_ref())
            .or(tab.config.as_ref())
            .map(|c| {
                std::iter::once(c.command.clone())
                    .chain(c.args.iter().cloned())
                    .collect::<Vec<_>>()
                    .join(" ")
            });
        let sign_in = matches!(phase, SetupPhase::SignIn { .. })
            .then(|| self.sign_in_view(host, &tab.config_id, &tab.name, &ctx.cwd, draft))
            .flatten();
        Some(SetupView {
            tab,
            phase,
            command,
            sign_in,
        })
    }

    pub(crate) fn sign_in_view<'a>(
        &self,
        host: &Host,
        config_id: &str,
        name: &str,
        cwd: &str,
        draft: &'a Draft,
    ) -> Option<SignInView<'a>> {
        if let Some(view) = self.claude_sign_in_view(config_id, name, cwd, draft) {
            return Some(view);
        }
        let project = self.project_of(host);
        let live = self.session.chat.acp.live_agent_for(config_id, cwd, project.as_deref());
        // The host refused to start the agent: its account signs in outside the picker.
        let account = live.is_none() && self.setup_offers_account_sign_in(host, config_id);
        let agent_id = if account { String::new() } else { live? };
        // A login terminal this agent has open, possibly pressed from a surface that has since
        // closed, shows as running until its process exits.
        let signing_in_method = self
            .session.composer
            .selector
            .signing_in
            .get(&agent_id)
            .filter(|sign| sign.config_id == config_id)
            .map(|sign| sign.method_id.clone())
            .or_else(|| self.agent_auth.login.method_of(&agent_id).map(str::to_owned));
        let methods = if account {
            vec![AuthMethodView {
                id: ui::composer::selector::ACCOUNT_SIGN_IN.to_owned(),
                name: "Sign in".to_owned(),
                description: None,
                kind: ui::composer::selector::ACCOUNT_KIND.to_owned(),
            }]
        } else {
            self.auth_methods(&agent_id)
        };
        Some(SignInView {
            config_id: config_id.to_owned(),
            agent_name: name.to_owned(),
            methods,
            signing_in_method,
            cancellable: self.selector_sign_in_cancellable(&agent_id, config_id),
            api_key_edit: &draft.selector_api_key,
            gateway_url_edit: &draft.selector_gateway_url,
            gateway_key_edit: &draft.selector_gateway_key,
            factory_open: draft.factory_key_open,
            factory_saving: draft.factory_key_saving,
            factory_key_edit: &draft.factory_key,
        })
    }

    /// The typed key for an API-key sign-in, as `authenticate`'s input.
    pub(crate) fn selector_api_key_input(&self, host: &Host) -> Option<Value> {
        let key = self.draft(host)?.selector_api_key.text.trim().to_owned();
        (!key.is_empty()).then(|| json!({ "apiKey": key }))
    }

    /// The typed gateway for a gateway sign-in.
    pub(crate) fn selector_gateway_input(&self, host: &Host) -> Option<Value> {
        let draft = self.draft(host)?;
        let url = draft.selector_gateway_url.text.trim().to_owned();
        if url.is_empty() {
            return None;
        }
        let mut input = json!({ "gateway": { "baseUrl": url } });
        let key = draft.selector_gateway_key.text.trim();
        if !key.is_empty() {
            input["gateway"]["apiKey"] = json!(key);
        }
        Some(input)
    }

    /// The authenticate of `agent_id` ended. Only the picker's own sign-in settles here
    /// (the account dialogs settle theirs in `accounts_agent_auth_settled`): the pressed
    /// method stops spinning and, once signed in, the agent starts again
    /// (`onSignedIn`); a failure leaves the setup on its sign-in step. Returns whether
    /// the authenticate was the picker's.
    pub(crate) fn selector_sign_in_settled(
        &mut self,
        agent_id: &str,
        outcome: Result<(), String>,
    ) -> bool {
        let Some(sign) = self.session.composer.selector.signing_in.remove(agent_id) else {
            return false;
        };
        if outcome.is_err() {
            log::info!("[composer] a sign-in from the selector did not finish");
            return true;
        }
        log::info!("[composer] signed in from the selector; reading the agent's models again");
        let hosts: Vec<Host> = self
            .session.composer
            .drafts
            .iter()
            .filter(|(_, d)| d.selector.setup_config_id.as_deref() == Some(sign.config_id.as_str()))
            .map(|(h, _)| h.clone())
            .collect();
        for host in hosts {
            self.selector_setup_prepare(&host, &sign.config_id, true);
        }
        true
    }

    /// The name the shared sign-in dialog gives an agent the picker is signing in to.
    pub(crate) fn selector_sign_in_name(&self, agent_id: &str) -> Option<String> {
        let sign = self.session.composer.selector.signing_in.get(agent_id)?;
        Some(
            self.session.composer
                .agents
                .iter()
                .find(|a| a.id == sign.config_id)
                .map_or_else(|| sign.config_id.clone(), |a| a.name.clone()),
        )
    }
}

#[cfg(test)]
#[path = "composer_selector_setup_tests.rs"]
pub(crate) mod tests;
