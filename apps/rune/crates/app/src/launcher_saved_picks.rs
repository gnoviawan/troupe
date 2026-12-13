//! The agent's saved picks on the launcher (`AgentLauncher`'s restore effect): a quick chat's
//! launcher, which has no warm session to show them, seeds its picks from the saved record; a
//! launched chat whose saved-picks read is still out holds its picks and first prompt until the
//! read lands.

use model::acp::Event;
use serde_json::{Map, Value, json};

use crate::State;
use crate::composer::Host;
use crate::controls::SavedPicks;

/// A launch's picks held until its agent's saved picks are read.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AwaitingSaved {
    pub config_id: String,
    /// The launcher's own picks (`LauncherPicks` JSON).
    pub pending: Option<Value>,
}

impl State {
    /// `restoredLauncherOptions` then `mergeRestoredPending` for a quick chat's launcher: once
    /// the agent's saved picks are read, they seed the launcher's picks under any pick made
    /// meanwhile, so the launcher shows the model the chat will start on. Once per agent, until
    /// a launch takes the picks.
    pub(crate) fn quick_launcher_restore(&mut self, host: &Host, config_id: &str) {
        let saved = match self.session.chat.saved_picks.get(config_id) {
            None => return self.read_saved_picks(config_id.to_owned()),
            Some(SavedPicks::Read(saved)) => saved.clone(),
            Some(_) => return,
        };
        let ui = &mut self.session.composer.selector;
        if ui.launcher_restored.get(host).map(String::as_str) == Some(config_id) {
            return;
        }
        ui.launcher_restored.insert(host.clone(), config_id.to_owned());
        let pending = ui
            .launcher_picks
            .get(host)
            .filter(|(cfg, _)| cfg == config_id)
            .and_then(|(_, picks)| serde_json::from_value(picks.clone()).ok());
        let ctx = self.selector_ctx(host);
        let Some(picks) = model::acp::launch_picks(pending, Some(&saved), ctx.models.as_ref(), ctx.modes.as_ref(), &ctx.options)
        else {
            return;
        };
        let mut shown = Map::new();
        if let Some(model) = picks.model_id {
            shown.insert("modelId".into(), json!(model));
        }
        if let Some(mode) = picks.mode_id {
            shown.insert("modeId".into(), json!(mode));
        }
        if let Some(values) = picks.config_values {
            shown.insert("configValues".into(), Value::Object(values));
        }
        log::info!("[composer] the quick chat launcher shows its agent's saved picks");
        self.session.composer.selector.launcher_picks.insert(host.clone(), (config_id.to_owned(), Value::Object(shown)));
    }

    /// The launcher's picks over the agent's saved record, against the lists the held chat's
    /// session advertises (`applyPendingLauncherOptions`). With nothing to set, the hold goes
    /// and its first prompt with it.
    pub(crate) fn apply_launch_picks(&mut self, request: u64, config_id: &str, pending: Option<Value>) {
        let Some(session_id) = self.session.composer.launch_holds.get(&request).map(|h| h.session_id.clone()) else { return };
        let pending = pending.and_then(|picks| {
            serde_json::from_value(picks).map_err(|e| log::warn!("[launch] unreadable launcher picks: {e}")).ok()
        });
        let picks = {
            let saved = match self.session.chat.saved_picks.get(config_id) {
                Some(SavedPicks::Read(saved)) => Some(saved),
                _ => None,
            };
            let rest = self.session.chat.acp.sessions.get(&session_id).map(|s| &s.rest);
            let listed = |key: &str| rest.and_then(|r| r.get(key)).filter(|v| !v.is_null());
            let options = listed("configOptions").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
            model::acp::launch_picks(pending, saved, listed("models"), listed("modes"), options)
        };
        match picks {
            Some(picks) => {
                log::info!("[launch] a new chat takes the launcher's picks");
                self.acp_step(Event::ApplyPendingLauncherOptions(session_id, Some(picks), request));
            }
            None => self.launch_hold_released(request),
        }
    }

    /// A config's saved picks were read, or the read failed: the launches holding their picks
    /// for it apply them now.
    pub(crate) fn launch_saved_picks_landed(&mut self, config_id: &str) {
        let waiting: Vec<(u64, Option<Value>)> = self
            .session.composer
            .launch_holds
            .iter_mut()
            .filter_map(|(request, hold)| {
                let awaiting = hold.awaiting.take_if(|a| a.config_id == config_id)?;
                Some((*request, awaiting.pending))
            })
            .collect();
        for (request, pending) in waiting {
            log::info!("[launch] the agent's saved picks landed; the held chat takes them");
            self.apply_launch_picks(request, config_id, pending);
        }
    }
}
