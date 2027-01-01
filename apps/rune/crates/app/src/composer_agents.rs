//! The composer's agent: the one a chip names (`useComposerAgent`), the launcher's pick
//! (`agents/last-selected`), and whether it takes pasted images (`imageCapable`).

use model::log_ids::redact_session_id;
use rune::{ClipboardContent, Tx};
use serde_json::Value;

use crate::State;
use crate::composer::{AgentConfig, Host};
use crate::sync::Pending;

#[cfg(test)]
pub use ui::composer::attach::MAX_IMAGE_BYTES;
pub use ui::composer::attach::{NO_EMBED, NO_IMAGES};

impl State {
    /// The agent a composer's chip names; a chat with a model choice names its model
    /// (`AgentModelSelector`'s pill).
    pub fn agent_label(&self, host: &Host) -> Option<String> {
        if let Host::Chat(id) = host
            && let Some(target) = self.armed_config(id)
        {
            let model = self.session.chat.acp.switch_target_session(id).and_then(|s| crate::controls::models_of(&s.rest)).and_then(|m| m.current_name());
            let name = self.session.composer.agents.iter().find(|a| a.id == target).map_or(target.clone(), |a| a.name.clone());
            return Some(format!("→ {}", model.unwrap_or(name)));
        }
        if let Host::Chat(id) = host
            && let Some(model) = self.chat_models(id).and_then(|m| m.current_name())
        {
            return Some(model);
        }
        self.shown_agent(host).map(|a| a.name.clone())
    }

    /// The name of the agent a composer runs.
    pub(crate) fn shown_agent_name(&self, host: &Host) -> Option<String> {
        self.shown_agent(host).map(|a| a.name.clone())
    }

    /// A chat's own agent config (`useCurrentAgentConfigId`), else none; the launcher's pick,
    /// else the first config.
    pub(crate) fn shown_agent(&self, host: &Host) -> Option<&AgentConfig> {
        let agents = &self.session.composer.agents;
        let by_id = |id: &str| agents.iter().find(|a| a.id == id);
        match host {
            Host::Chat(id) => self.chat_config_id(id).as_deref().and_then(by_id),
            Host::Launcher(_) => self.session.composer.picked.as_deref().and_then(by_id).or_else(|| agents.first()),
            Host::Group(_) | Host::Today => None,
        }
    }

    /// `useCurrentAgentConfigId`: the live reuse key that runs the chat's agent, then the
    /// config its history names (`stableAgentNamespace` `config:<id>`), then its index row.
    pub(crate) fn chat_config_id(&self, session_id: &str) -> Option<String> {
        let acp = &self.session.chat.acp;
        let agent = acp.sessions.get(session_id).map(|s| s.agent_id.as_str()).filter(|a| !a.is_empty());
        let live = agent.and_then(|agent| {
            acp.config_to_live_agent
                .iter()
                .find(|(_, id)| id.as_str() == Some(agent))
                .and_then(|(key, _)| key.split('\0').next().map(str::to_owned))
        });
        live.or_else(|| {
            self.session.composer
                .namespaces
                .get(session_id)
                .and_then(|ns| ns.strip_prefix("config:"))
                .map(str::to_owned)
        })
        .or_else(|| {
            acp.session_index
                .iter()
                .find(|e| e.get("id").and_then(Value::as_str) == Some(session_id))
                .and_then(|e| e.get("agentConfigId").and_then(Value::as_str))
                .map(str::to_owned)
        })
    }

    /// `promptCapabilities.image` of the agent a composer sends to, when that agent is known:
    /// a chat's running agent, or an armed switch's warmed target (`promptAgentId`); a target
    /// not warmed yet takes no images. The launcher's agent starts on Send, so it is checked
    /// then.
    pub(crate) fn image_capable(&self, host: &Host) -> Option<bool> {
        self.prompt_capability(host, "image")
    }

    /// `promptCapabilities.embeddedContext`: whether the agent takes embedded text files.
    pub(crate) fn embed_capable(&self, host: &Host) -> Option<bool> {
        self.prompt_capability(host, "embeddedContext")
    }

    fn prompt_capability(&self, host: &Host, name: &str) -> Option<bool> {
        let Host::Chat(id) = host else { return None };
        let session = match self.armed_config(id) {
            Some(_) => match self.session.chat.acp.switch_target_session(id) {
                Some(target) => target,
                None => return Some(false),
            },
            None => self.session.chat.acp.sessions.get(id)?,
        };
        let capabilities = self.session.chat.acp.agents.get(&session.agent_id)?.get("capabilities")?;
        Some(capabilities.pointer(&format!("/promptCapabilities/{name}")).and_then(Value::as_bool) == Some(true))
    }

    /// A paste with an image becomes an attachment (`handlePaste`, then `addFiles`): inline
    /// when the agent takes images (10 MB at most), else a temp file linked by path on the
    /// desktop; the web refuses it. Copied files come first and attach as a drop does
    /// (`dataTransferFiles`, then `addFiles`). Text pastes as usual.
    pub(crate) fn composer_paste(&mut self, host: &Host, content: &ClipboardContent) -> bool {
        self.set_focused_composer(Some(host.clone()));
        let files = content.files();
        if !files.is_empty() {
            if !self.composer_locked(host) {
                log::info!("[composer] pasted {} file(s)", files.len());
                self.attach_dropped(host, files);
            }
            return true;
        }
        let Some(image) = content.image() else {
            return false;
        };
        let bytes = image.png();
        if self.composer_locked(host) {
            return true;
        }
        log::info!("[composer] pasted an image ({} bytes) into {}", bytes.len(), host.log_key());
        self.attach_pasted(host, bytes);
        true
    }

    /// The launcher's composer while its chat starts (`composerLocked`), an empty chat's while it
    /// starts again elsewhere, or a chat's while its message goes to another agent: nothing writes into the draft the launch is sending.
    pub(crate) fn composer_locked(&self, host: &Host) -> bool {
        match host {
            Host::Launcher(_) => self.session.composer.launching.is_some(),
            Host::Chat(session) => self.restart_pending(session) || self.session.composer.switch_sends.contains_key(session),
            Host::Group(id) => self.group_box_locked(id),
            Host::Today => self.routines_locked(),
        }
    }

    /// The launcher's agent menu: `rememberLastSelectedAgent`, then back to the field. A
    /// chat's menu lists its models: a pick goes through the model's `pickModel`.
    pub fn composer_pick_agent(&mut self, host: &Host, id: &str, tx: &mut Tx) {
        self.draft_mut(host).agent_open = false;
        if let Host::Chat(session) = host {
            if self.pick_switch_model(session, id) {
                return;
            }
            log::info!("[composer] chat {session} model: {id}", session = redact_session_id(&session));
            self.acp_step(model::acp::Event::PickModel(session.clone(), id.to_owned(), None));
            return;
        }
        if !self.session.composer.agents.iter().any(|a| a.id == id) {
            return;
        }
        log::info!("[composer] launcher agent: {id}");
        // The agent the launcher shows (the first one before any pick), not only the saved pick.
        let changed = self.shown_agent(host).map(|a| a.id.as_str()) != Some(id);
        self.session.composer.picked = Some(id.to_owned());
        self.launcher_selects(host, id);
        if changed && let Host::Launcher(project) = host {
            // The new agent's saved worktree choice replaces the last one's.
            self.reset_launch_workspace(project);
            self.restore_launch_isolation(project);
        }
        let key = "agents/last-selected";
        self.write(key, serde_json::json!({ "agentId": id, "mode": "acp" }), Pending::Write(key.to_owned()));
        self.refocus_field(host, tx);
    }

    /// What the launcher's agent menu lists; a chat's menu lists its models.
    pub fn agent_choices(&self, host: &Host) -> Vec<ui::composer::view::AgentChoice> {
        if let Host::Chat(id) = host {
            if self.armed_config(id).is_some() {
                let target = self.session.chat.acp.switch_target_session(id);
                return target.and_then(|s| crate::controls::models_of(&s.rest)).map(|m| m.choices()).unwrap_or_default();
            }
            return self.chat_models(id).map(|m| m.choices()).unwrap_or_default();
        }
        let shown = self.shown_agent(host).map(|a| a.id.as_str());
        self.session.composer
            .agents
            .iter()
            .map(|a| ui::composer::view::AgentChoice {
                id: a.id.clone(),
                name: a.name.clone(),
                picked: shown == Some(a.id.as_str()),
                visual: Some(crate::agent_icons::config_data(a)),
            })
            .collect()
    }

    /// The agent configs (`acp/agents`) as the host holds them: its read reply or a change it
    /// pushed. Only that counts as the list's first read.
    pub(crate) fn agents_loaded(&mut self, data: Option<Value>) {
        let first = !self.session.composer.agents_read;
        self.session.composer.agents_read = true;
        self.agents_edited(data);
        // `useAcpAgents` selects once the configs load; a later change (a removed agent) keeps
        // the selection until the next project switch or pick.
        if first {
            self.sync_selected_agent();
        }
    }

    /// The agent configs as this client changed them (a save shown before the host answers,
    /// or its rollback): the list only, which may come before the host's first reply.
    pub(crate) fn agents_edited(&mut self, data: Option<Value>) {
        self.session.composer.agents = data
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default()
            .into_iter()
            .filter_map(|raw| {
                let id = raw.get("id").and_then(Value::as_str)?.to_owned();
                let name = raw.get("name").and_then(Value::as_str).unwrap_or(&id).to_owned();
                Some(AgentConfig { id, name, raw })
            })
            .collect();
        log::info!("[composer] {} agent configs", self.session.composer.agents.len());
        let configs = self.session.composer.agents.iter().filter_map(|a| a.raw.as_object().cloned()).collect();
        self.acp_step(model::acp::Event::AgentConfigsChanged(configs));
        self.import_agents_changed();
        self.crew_agents_loaded();
    }

    /// `readLastSelectedAgentId`: the saved pick counts only when its mode is `acp`, and never
    /// over an agent the user picked while the read was out.
    pub(crate) fn last_agent_loaded(&mut self, data: Option<Value>) {
        self.session.composer.picked_read = true;
        // A folderless project's selection was settled when the configs loaded.
        let folder = self.active_project_has_folder();
        if self.session.composer.picked.is_some() {
            if folder {
                self.sync_selected_agent();
            }
            return;
        }
        self.session.composer.picked = data
            .filter(|v| v.get("mode").and_then(Value::as_str) == Some("acp"))
            .and_then(|v| v.get("agentId").and_then(Value::as_str).map(str::to_owned));
        self.crew_agents_loaded();
        if folder {
            self.sync_selected_agent();
        }
        // A launcher already on screen restores for the agent it now shows.
        if self.session.composer.picked.is_some()
            && self.session.workspace.launcher_pane().is_some()
            && let Some(project) = self.session.workspace.project().map(str::to_owned)
        {
            self.restore_launch_isolation(&project);
        }
    }

    /// `setSelectedAgentConfigId` (`useAcpAgents`, launcher picks, `rememberNewChatAgent`): the
    /// agent the launcher starts new chats on, which terminal assist and Generate message use.
    /// Like `useAcpAgents`, nothing is selected until the saved pick has been read.
    pub(crate) fn sync_selected_agent(&mut self) {
        // A project with no folder selects nothing (`useAcpAgents`' empty cwd), without
        // waiting for the saved pick.
        if !self.active_project_has_folder() {
            self.select_agent(None);
            return;
        }
        if !self.session.composer.picked_read {
            return;
        }
        let selected = self.shown_agent_id(&Host::Launcher(String::new()));
        self.select_agent(selected);
    }

    fn active_project_has_folder(&self) -> bool {
        self.active_project().and_then(|p| p.path.as_deref()).is_some_and(|p| !p.trim().is_empty())
    }

    /// `setSelectedAgentConfigId`.
    pub(crate) fn select_agent(&mut self, selected: Option<String>) {
        if self.session.chat.acp.selected_agent_config_id != selected {
            log::info!("[composer] selected agent: {}", selected.as_deref().unwrap_or("none"));
            self.acp_step(model::acp::Event::SetSelectedAgentConfigId(selected));
        }
    }

    /// The launcher's `warm`: a quick chat's launcher selects its pick; a project's does once
    /// the project has a folder (`useLauncherPlace`). The (host, agent) is remembered so the
    /// poll selects again only when the shown agent changes, as React's effect deps do.
    pub(crate) fn launcher_selects(&mut self, host: &Host, id: &str) {
        let Host::Launcher(project) = host else { return };
        let warms = project == crate::new_chat::QUICK
            || self.project_by_id(project).and_then(|p| p.path.as_deref()).is_some_and(|p| !p.trim().is_empty());
        if warms {
            self.session.composer.selector.launcher_selected.insert(host.clone(), id.to_owned());
            self.select_agent(Some(id.to_owned()));
        }
    }

    /// `rememberNewChatAgent`: the launcher starts new chats on this agent, which is selected.
    pub(crate) fn remember_new_chat_agent(&mut self, id: &str) {
        self.session.composer.picked = Some(id.to_owned());
        self.select_agent(Some(id.to_owned()));
        let key = "agents/last-selected";
        self.write(key, serde_json::json!({ "agentId": id, "mode": "acp" }), Pending::Write(key.to_owned()));
    }
}
