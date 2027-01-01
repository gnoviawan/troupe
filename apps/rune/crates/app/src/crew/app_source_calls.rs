//! What the app source pickers ask the host, and which of them an answer goes to.

use serde_json::{Value, json};
use troupe_protocol::ws::WsError;

use super::app_source::{Checks, Host, Look, Read};
use super::members::Call;
use crate::State;
use crate::sync::Pending;

impl State {
    /// Ask for the apps of a picker on screen, once per link. Never at boot, and never from a
    /// device that may only look: the host would have to start the apps for it.
    pub(crate) fn crew_source_tick(&mut self) -> bool {
        if self.session.status != client::link::Status::Live || self.crew_apps_view_only().is_some() {
            return false;
        }
        let mut changed = false;
        for host in super::SOURCE_HOSTS {
            let wanted = (host.get)(self).filter(|picker| picker.checks == Checks::Wanted);
            let Some(member) = wanted.map(|picker| picker.member.clone()) else { continue };
            log::info!("[crew.source] asking what {member}'s apps offer");
            let call = self.raw_call_with("crew_app_checks", json!({ "memberId": member }), |call| {
                Pending::Crew(Call::Source(Read::Checks, call))
            });
            if let Some(picker) = (host.get)(self) {
                picker.checks = Checks::Asking(call);
            }
            changed = true;
        }
        changed
    }

    /// Look into the app for a save, which goes on once it answers. Answers whether it waits.
    pub(super) fn look_to_save(&mut self, host: Host) -> bool {
        if !(host.get)(self).is_some_and(|picker| picker.needs_look()) {
            return false;
        }
        self.look_into_app(host);
        let Some(picker) = (host.get)(self) else { return false };
        picker.saves = matches!(picker.look, Look::Asking(_));
        picker.saves
    }

    /// "See what's there": ask the app. Nothing is kept or marked as seen.
    pub(super) fn look_into_app(&mut self, host: Host) {
        if self.session.status != client::link::Status::Live || self.crew_apps_view_only().is_some() {
            return;
        }
        let Some(picker) = (host.get)(self).filter(|picker| !matches!(picker.look, Look::Asking(_))) else { return };
        picker.error = None;
        let source = match picker.asked() {
            Ok(source) => source,
            Err(fault) => return picker.refuse(fault),
        };
        let mut payload = json!({
            "memberId": picker.member,
            "serverId": source.server_id,
            "tool": source.tool,
            "arguments": source.arguments,
        });
        if picker.paths_chosen() && !source.items.is_empty() {
            payload["items"] = json!(source.items);
            if !source.key.is_empty() {
                payload["key"] = json!(source.key);
            }
            if let Some(time) = source.time {
                payload["time"] = json!(time);
            }
        }
        log::info!("[crew.source] looking into {} with {}", source.server_id, source.tool);
        let call = self.raw_call_with("crew_app_sample", payload, |call| Pending::Crew(Call::Source(Read::Sample, call)));
        if let Some(picker) = (host.get)(self) {
            picker.look = Look::Asking(call);
        }
    }

    /// An answer goes to the picker that still waits for it. After another choice, or with its
    /// surface closed, nobody does.
    pub(crate) fn crew_source_reply(&mut self, read: Read, call: u64, result: Result<Option<Value>, WsError>) {
        if let Err(e) = &result {
            log::warn!("[crew.source] {read:?} refused: {}", e.code);
        }
        for host in super::SOURCE_HOSTS {
            let Some(picker) = (host.get)(self).filter(|picker| picker.waits_for(read, call)) else { continue };
            let result = result.map(|value| value.unwrap_or(Value::Null));
            match read {
                Read::Checks => picker.checks_read(result),
                Read::Sample => {
                    let saves = std::mem::take(&mut picker.saves);
                    picker.sample_read(result);
                    // What it found may still be of no use: then the save says why.
                    if saves && matches!(picker.look, Look::Found(_)) {
                        log::info!("[crew.source] the app answered; going on with the save");
                        (host.save)(self);
                    }
                }
            }
            return;
        }
        log::info!("[crew.source] {read:?} answered after its question was gone");
    }
}
