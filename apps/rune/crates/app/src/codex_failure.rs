//! The `agent_error` of a Codex chat's log. The limit dock and "Sign in" read what it says.

use model::settings::account_chip::config_for;
use model::settings::accounts::Provider;
use troupe_protocol::ws::WsEvent;

use crate::State;

impl State {
    pub(crate) fn codex_failure_event(&mut self, event: &WsEvent) {
        let Some(session) = event.sid.as_deref() else { return };
        if self.chat_config_id(session).as_deref() != Some(config_for(Provider::Codex)) {
            return;
        }
        let Ok(failure) = serde_json::from_value(event.payload.clone()) else {
            log::warn!("[chat] unreadable agent_error event");
            return;
        };
        if self.session.chat.acp.note_codex_failure(failure, event.seq as f64, crate::ids::now_ms()) {
            log::info!("[chat] noted why a Codex turn failed");
            self.session.chat.motion.note();
        }
    }
}
