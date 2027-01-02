//! The composer of an OpenCode chat: its agents as modes, Shift+Tab to switch between them,
//! `/models`, and the model list grouped by provider with recent models first.

use std::collections::BTreeMap;

use model::acp::Effect;
use model::acp::opencode_controls::{migrate, needs_migration};
use model::selector::{self as sel, PanelInputs, PanelProjection};
use rune::{Key, KeyEvent, Tx};
use serde_json::Value;
use ui::composer::controls::ControlAct;
use ui::composer::menu::Section;
use ui::composer::selector::SelectorAct;
use ui::composer::{opencode_modes, opencode_slash};

use crate::State;
use crate::composer::Host;
use crate::composer_selector_view::SelectorCtx;
use crate::controls::{SavedPicks, merge_picks};
use crate::sync::Pending;

/// The recent models each config showed when the picker opened. A pick leaves them in place
/// until the picker opens again.
#[derive(Default)]
pub(crate) struct HeldRecents(BTreeMap<String, Vec<String>>);

/// `patch` over `saved` for an OpenCode config.
pub(crate) fn merge_saved(saved: &Value, patch: &Value) -> Value {
    let saved = migrate(saved);
    let patch = sel::opencode::with_recent(&saved, migrate(patch));
    merge_picks(&saved, &patch)
}

impl State {
    /// Whether `host` sends to OpenCode behind the host's adapter.
    pub(crate) fn opencode_host(&self, host: &Host) -> bool {
        let acp = &self.session.chat.acp;
        match host {
            Host::Chat(id) => match self.armed_config(id) {
                Some(target) => match acp.switch_target_session(id) {
                    Some(session) => acp.is_opencode(&session.id),
                    None => acp.opencode_runs(&target),
                },
                None => acp.opencode_chat(id, self.chat_config_id(id).as_deref()),
            },
            Host::Launcher(_) => self.shown_agent_id(host).is_some_and(|id| acp.opencode_runs(&id)),
            Host::Group(_) | Host::Today => false,
        }
    }

    /// The modes the chip of `host` shows.
    fn opencode_chip_modes(&self, host: &Host) -> Option<Value> {
        let view = self.mode_view(host).filter(|v| !v.modes.is_empty())?;
        let modes: Vec<Value> = view.modes.iter().map(|m| serde_json::json!({ "id": m.id, "name": m.name, "description": m.description })).collect();
        Some(serde_json::json!({ "currentModeId": view.current, "availableModes": modes }))
    }

    pub(crate) fn opencode_slash_sections(&self, host: &Host, ctx: &SelectorCtx, query: &str) -> Vec<Section> {
        let catalog = ctx.catalog();
        let model = catalog.as_ref().map(|c| {
            c.options.iter().find(|m| Some(&m.value) == c.current_value.as_ref()).map(|m| m.name.clone()).unwrap_or_default()
        });
        let modes = self.opencode_chip_modes(host);
        let mut sections = opencode_slash::option_sections(&ctx.options, &ctx.effective_values(), modes.as_ref(), model.as_deref(), query);
        if self.agent_has_models_command(host) {
            sections.retain(|s| !s.items.iter().any(|i| opencode_slash::opens_models(&i.row)));
        }
        sections
    }

    /// A command of the user's own named `models` keeps its name.
    fn agent_has_models_command(&self, host: &Host) -> bool {
        self.host_commands(host).iter().any(|c| c.get("name").and_then(Value::as_str) == Some("models"))
    }

    pub(crate) fn opencode_open_models(&mut self, host: &Host, tx: &mut Tx) {
        log::info!("[acp-opencode] /models opens the model picker");
        let act = if self.session.terms.phone.get() { SelectorAct::OpenSheet } else { SelectorAct::Open(true) };
        self.selector_act(host, act, tx);
    }

    /// A send of `/models` alone opens the picker. `true` when it did.
    pub(crate) fn opencode_send_command(&mut self, host: &Host) -> bool {
        let typed = self.draft(host).is_some_and(|d| d.attachments.is_empty() && opencode_slash::is_models_command(&d.edit.text));
        if !typed || self.composer_locked(host) || !self.opencode_host(host) || self.agent_has_models_command(host) {
            return false;
        }
        if self.selector_ctx(host).catalog().is_none() {
            return false;
        }
        let draft = self.draft_mut(host);
        draft.edit.clear();
        draft.reset_panels();
        draft.highlight = 0;
        self.composer_changed(host);
        self.opencode_open_models(host, &mut Tx::default());
        true
    }

    /// Shift+Tab in the field switches to the next OpenCode agent.
    pub(crate) fn opencode_cycle_key(&mut self, host: &Host, key: &KeyEvent, tx: &mut Tx) -> bool {
        if key.key != Key::Tab || !key.mods.shift || key.mods.cmd || key.mods.ctrl || key.mods.alt {
            return false;
        }
        if self.composer_locked(host) || !self.opencode_host(host) || self.draft(host).is_some_and(|d| d.edit.preedit().is_some()) {
            return false;
        }
        let Some(mut view) = self.mode_view(host) else { return false };
        if let Host::Chat(id) = host {
            let acp = &self.session.chat.acp;
            let active = acp.sessions.get(id).is_some_and(|s| s.status == model::acp::types::SessionStatus::Active);
            if !active || acp.is_older_chat(id) {
                return false;
            }
            // A second press before the answer goes on from the first.
            if self.armed_config(id).is_none()
                && let Some(next) = self.mode_on_the_way(id)
            {
                view.current = next;
            }
        }
        let Some(next) = opencode_modes::next(&view) else { return false };
        let (id, name) = (next.id.clone(), opencode_modes::name(&next.id, &next.name));
        log::info!("[acp-opencode] Shift+Tab switches the agent");
        self.composer_control(host, ControlAct::Mode(id));
        tx.announce(format!("Agent: {name}"), rune::LiveRegion::Polite);
        true
    }

    fn mode_on_the_way(&self, session: &str) -> Option<String> {
        self.session
            .sync
            .pending
            .iter()
            .filter_map(|(call, pending)| match pending {
                Pending::Control(effect) => match effect.as_ref() {
                    Effect::SetMode { session_id, mode_id, .. } if session_id == session => Some((*call, mode_id)),
                    _ => None,
                },
                _ => None,
            })
            .max_by_key(|(call, _)| *call)
            .map(|(_, mode)| mode.clone())
    }

    fn opencode_recents(&self, config_id: &str) -> Vec<String> {
        match self.session.chat.saved_picks.get(config_id) {
            Some(SavedPicks::Read(saved)) => sel::opencode::recent_of(saved),
            _ => Vec::new(),
        }
    }

    /// The picker opens: read the saved picks of each OpenCode config and hold their recents.
    pub(crate) fn opencode_picker_opened(&mut self) {
        let ids: Vec<String> = self.session.composer.agents.iter().map(|a| a.id.clone()).filter(|id| self.session.chat.acp.opencode_runs(id)).collect();
        let mut held = BTreeMap::new();
        for id in ids {
            self.read_saved_picks(id.clone());
            if matches!(self.session.chat.saved_picks.get(&id), Some(SavedPicks::Read(_))) {
                held.insert(id.clone(), self.opencode_recents(&id));
            }
        }
        self.session.composer.selector.opencode_recents = HeldRecents(held);
    }

    /// `projection` with OpenCode's models listed its way.
    pub(crate) fn opencode_projection(&self, ctx: &SelectorCtx, projection: PanelProjection, inputs: &PanelInputs<'_>) -> PanelProjection {
        let acp = &self.session.chat.acp;
        let is_opencode = |id: &str| acp.opencode_runs(id);
        let recent = |id: &str| self.session.composer.selector.opencode_recents.0.get(id).cloned().unwrap_or_else(|| self.opencode_recents(id));
        if !ctx.effective().is_some_and(is_opencode) && !ctx.configs.iter().any(|c| is_opencode(&c.id)) {
            return projection;
        }
        sel::opencode::project(projection, inputs, &sel::opencode::Source { is_opencode: &is_opencode, recent: &recent })
    }

    /// The chip's words without the provider's name, which the picker shows.
    pub(crate) fn opencode_pill(&self, ctx: &SelectorCtx, label: String) -> String {
        if !ctx.effective().is_some_and(|id| self.session.chat.acp.opencode_runs(id)) {
            return label;
        }
        match label.strip_prefix("→ ") {
            Some(rest) => format!("→ {}", sel::opencode::short_name(rest)),
            None => sel::opencode::short_name(&label).to_owned(),
        }
    }

    /// `patch` over the saved picks of `config_id`.
    pub(crate) fn merged_picks(&self, config_id: &str, saved: &Value, patch: &Value) -> Value {
        if self.session.chat.acp.opencode_runs(config_id) { merge_saved(saved, patch) } else { merge_picks(saved, patch) }
    }

    /// A record just read, with an old saved mode moved. `true` when it must be written.
    pub(crate) fn migrated_picks(&self, config_id: &str, saved: Value) -> (Value, bool) {
        if needs_migration(&saved) && self.session.chat.acp.opencode_runs(config_id) {
            log::info!("[acp-opencode] moved a saved mode to modeId");
            return (migrate(&saved), true);
        }
        (saved, false)
    }
}

#[cfg(test)]
#[path = "composer_opencode_controls_tests.rs"]
mod tests;
