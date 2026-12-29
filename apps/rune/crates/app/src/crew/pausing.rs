//! Pausing the whole crew, or one teammate: what is sent, and the wake-up when a pause of the crew ends.

use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;

use super::members::Call;
use crate::State;
use crate::sync::Pending;

impl State {
    pub(crate) fn crew_pause_tick(&mut self, now: f64, tx: &mut rune::Tx) -> bool {
        let wall = crate::ids::now_ms() as u64;
        let paused = self.crew.paused_at(wall);
        if let Some(until) = self.crew.paused_until.filter(|_| paused) {
            tx.wake_at(now + (until - wall).min(60_000) as f64 / 1000.0);
        }
        let changed = self.crew_ui.pause_banner_shown != paused;
        self.crew_ui.pause_banner_shown = paused;
        changed
    }

    pub fn set_crew_paused(&mut self, paused: bool) {
        if self.crew.read_only || self.crew_ui.mutation_pending {
            return;
        }
        self.crew_ui.mutation_pending = true;
        self.crew_ui.pause_all = false;
        self.crew_ui.feeds.skipped_all = false;
        log::info!("[crew] changing whole crew pause");
        let until = paused.then(|| self.crew_ui.pause_for.until(crate::ids::now_ms() as i64));
        self.call(
            WsRequestType::CrewSetPaused,
            json!({ "pausedUntil": until }),
            Pending::Crew(Call::Pause(paused)),
        );
    }

    pub fn pause_crew_member(&mut self, id: &str) {
        if self.crew.read_only || self.crew_ui.mutation_pending {
            return;
        }
        let Some(m) = self.crew.members.iter().find(|m| m.id == id) else {
            return;
        };
        let mut value = serde_json::to_value(m).unwrap_or(Value::Null);
        value["paused"] = json!(!m.paused);
        self.crew_ui.mutation_pending = true;
        log::info!("[crew] changing member pause");
        self.call(
            WsRequestType::CrewMemberUpsert,
            json!({"member": value}),
            Pending::Crew(Call::Save {
                id: id.into(),
                editor: false,
            }),
        );
    }
}
