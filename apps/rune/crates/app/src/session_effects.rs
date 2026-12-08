//! Effects the model emits after a chat closes, a sign-in is remembered, or
//! an agent browser tab changes. The app carries each one out and, where the
//! host answers, hands that answer back.

use model::acp::{Effect, Event};
use serde_json::Value;

use crate::sync::Shared;
use crate::State;

impl State {
    /// Runs a session, auth-memory, Factory-key, or agent-browser effect.
    /// Any other effect comes back.
    pub(crate) fn run_session_effect(&mut self, effect: Effect) -> Option<Effect> {
        match effect {
            Effect::DropSessionTranscript { session_id } => {
                log::info!("[chat] dropping the transcript of {session_id}");
                self.acp_step(Event::DropSessionTranscript(session_id));
                None
            }
            Effect::PersistAuthMethods { methods } => {
                log::info!("[chat] saving {} remembered auth methods", methods.len());
                let data = serde_json::to_value(&methods).unwrap_or(Value::Null);
                self.write_shared(Shared::AcpAuthMethods, data);
                None
            }
            Effect::ReadFactoryKeyStatus { .. } => {
                self.read_factory_key(effect);
                None
            }
            Effect::TrackAgentTab { tab_id, session_id } => {
                log::info!("[browser] agent tab {tab_id} belongs to {session_id}");
                self.track_agent_tab(&tab_id, &session_id);
                None
            }
            Effect::UntrackAgentTab { tab_id } => {
                log::info!("[browser] agent tab {tab_id} has no session");
                self.untrack_agent_tab(&tab_id);
                None
            }
            Effect::SetBrowserStopped { session_id, stopped } => {
                log::info!("[browser] session {session_id} stopped={stopped}");
                self.set_browser_stopped(&session_id, stopped);
                None
            }
            Effect::OpenAgentBrowserTab { tab_id, url, project_id } => {
                log::info!(
                    "[browser] opening agent tab {tab_id} in project {}",
                    project_id.as_deref().unwrap_or("active")
                );
                self.open_agent_browser_tab(&tab_id, url.as_deref(), project_id.as_deref());
                None
            }
            Effect::CloseAgentBrowserTab { tab_id } => {
                log::info!("[browser] closing agent tab {tab_id}");
                self.close_agent_browser_tab(&tab_id);
                None
            }
            other => Some(other),
        }
    }

    /// `GET /acp/factory-key`. The reply continues the sign-in that asked.
    fn read_factory_key(&mut self, effect: Effect) {
        log::info!("[chat] reading whether the host stores a Factory key");
        self.chat.factory_key = Some(effect);
        if let Some(host) = &mut self.host {
            host.fetch("/acp/factory-key".to_owned(), crate::host::Fetch::FactoryKey);
        }
    }

    /// The Factory key status arrived. `None` when the host could not say.
    pub(crate) fn factory_key_fetched(&mut self, result: Result<Value, client::http::HttpError>) {
        let Some(effect) = self.chat.factory_key.take() else {
            return;
        };
        let stored = match result {
            Ok(body) => body
                .get("configured")
                .and_then(Value::as_bool)
                .or_else(|| body.pointer("/data/configured").and_then(Value::as_bool)),
            Err(error) => {
                log::warn!("[chat] Factory key status failed: {error:?}");
                None
            }
        };
        self.acp_step(Event::FactoryKeyStatus(effect, stored));
    }

    /// A remembered-method read. Entries already in memory stay: a remember
    /// that has not reached the host yet must not be replaced by the older copy.
    pub(crate) fn auth_methods_loaded(&mut self, data: Option<Value>) {
        let Some(map) = data.and_then(|value| value.as_object().cloned()) else {
            return;
        };
        let book = &mut self.chat.acp.book.remembered_auth_methods;
        for (config, method) in map {
            let config = config.trim();
            let Some(method) = method.as_str().map(str::trim).filter(|method| !method.is_empty()) else {
                continue;
            };
            if config.is_empty() {
                continue;
            }
            book.entry(config.to_owned()).or_insert_with(|| method.to_owned());
        }
        log::info!("[chat] {} remembered auth methods", book.len());
    }
}
