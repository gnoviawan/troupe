//! The agent's saved picks on the launcher (`AgentLauncher`'s restore effect): a quick chat's
//! launcher, which has no warm session to show them, seeds its picks from the saved record; a
//! launched chat whose saved-picks read is still out holds its picks and first prompt until the
//! read lands.

use model::acp::Event;
use serde_json::{Map, Value, json};

use crate::State;
use crate::composer::Host;
use crate::controls::{SavedPicks, merge_picks};
use crate::launch::SavedAtSend;

/// A launch's picks held until its agent's saved picks are read.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AwaitingSaved {
    pub config_id: String,
    /// The launcher's own picks (`LauncherPicks` JSON).
    pub pending: Option<Value>,
    /// How many picks waited for the read by then: a later one is for another chat.
    pub queued: usize,
}

/// `record` with the first `made` of the picks `queued` over it; `None` when there is neither.
fn over(record: Option<&Value>, queued: &[Value], made: usize) -> Option<Value> {
    let start = record.cloned();
    queued.iter().take(made).fold(start, |saved, patch| Some(merge_picks(saved.as_ref().unwrap_or(&Value::Null), patch)))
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
    pub(crate) fn apply_launch_picks(&mut self, request: u64, saved: Option<&Value>, pending: Option<Value>) {
        let Some(session_id) = self.session.composer.launch_holds.get(&request).map(|h| h.session_id.clone()) else { return };
        let migrated = saved.filter(|_| self.session.chat.acp.is_opencode(&session_id)).map(model::acp::opencode_controls::migrate);
        let saved = migrated.as_ref().or(saved);
        let starts_with = merge_picks(saved.unwrap_or(&Value::Null), pending.as_ref().unwrap_or(&Value::Null));
        self.acp_step(Event::ChatStartsWith(session_id.clone(), starts_with));
        let pending = pending.and_then(|picks| {
            serde_json::from_value(picks).map_err(|e| log::warn!("[launch] unreadable launcher picks: {e}")).ok()
        });
        let picks = {
            let rest = self.session.chat.acp.sessions.get(&session_id).map(|s| &s.rest);
            let listed = |key: &str| rest.and_then(|r| r.get(key)).filter(|v| !v.is_null());
            let options = listed("configOptions").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
            model::acp::launch_picks(pending, saved, listed("models"), listed("modes"), options)
        };
        match &picks {
            Some(_) => log::info!("[launch] a new chat takes the launcher's picks"),
            // Nothing to set, but a warm session can still be on its way to another model.
            None => log::info!("[launch] a new chat runs on the launcher's picks"),
        }
        self.acp_step(Event::ApplyPendingLauncherOptions(session_id, picks, request));
    }

    /// The agent's saved picks as they are now, for a launch that is being sent.
    pub(crate) fn saved_at_send(&self, config_id: &str) -> SavedAtSend {
        match self.session.chat.saved_picks.get(config_id) {
            Some(SavedPicks::Read(saved)) => SavedAtSend::Record(Some(saved.clone())),
            Some(SavedPicks::Reading(queued)) => SavedAtSend::Queued(queued.len()),
            Some(SavedPicks::Unread(queued)) => SavedAtSend::Record(over(None, queued, usize::MAX)),
            None => SavedAtSend::Record(None),
        }
    }

    /// The agent's saved record. While it can't be read, the first `made` picks that wait to be
    /// saved: what the user picked is known even then.
    pub(crate) fn saved_picks_of(&self, config_id: &str, made: usize) -> Option<Value> {
        match self.session.chat.saved_picks.get(config_id)? {
            SavedPicks::Read(saved) => Some(saved.clone()),
            SavedPicks::Reading(queued) | SavedPicks::Unread(queued) => over(None, queued, made),
        }
    }

    /// A config's saved picks were read (`record`), or the read failed: the launches holding
    /// their picks for it apply them now, each with the picks of `queued` made before it.
    pub(crate) fn launch_saved_picks_landed(&mut self, config_id: &str, record: Option<&Value>, queued: &[Value]) {
        if let Some(launch) = self.session.composer.launching.as_mut().filter(|launch| launch.config_id == config_id)
            && let Some(SavedAtSend::Queued(made)) = launch.saved
        {
            launch.saved = Some(SavedAtSend::Record(over(record, queued, made)));
        }
        let waiting: Vec<(u64, crate::launcher_saved_picks::AwaitingSaved)> = self
            .session.composer
            .launch_holds
            .iter_mut()
            .filter_map(|(request, hold)| {
                let awaiting = hold.awaiting.take_if(|a| a.config_id == config_id)?;
                Some((*request, awaiting))
            })
            .collect();
        for (request, awaiting) in waiting {
            log::info!("[launch] the agent's saved picks landed; the held chat takes them");
            let saved = over(record, queued, awaiting.queued);
            self.apply_launch_picks(request, saved.as_ref(), awaiting.pending);
        }
    }
}
