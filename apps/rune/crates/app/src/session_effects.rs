//! Effects the model emits after a chat closes, a sign-in is remembered, or
//! an agent browser tab changes. The app carries each one out and, where the
//! host answers, hands that answer back.

use model::acp::{Effect, Event};
use serde_json::Value;

use crate::State;
use crate::sync::Shared;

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
            Effect::SetBrowserStopped {
                session_id,
                stopped,
            } => {
                log::info!("[browser] session {session_id} stopped={stopped}");
                self.set_browser_stopped(&session_id, stopped);
                None
            }
            Effect::OpenAgentBrowserTab {
                tab_id,
                url,
                project_id,
            } => {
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

    /// `GET /acp/factory-key`. One request answers every sign-in that is waiting.
    fn read_factory_key(&mut self, effect: Effect) {
        let first = self.chat.factory_key.is_empty();
        log::info!("[chat] reading whether the host stores a Factory key");
        self.chat.factory_key.push(effect);
        if first {
            if let Some(host) = &mut self.host {
                host.fetch(
                    "/acp/factory-key".to_owned(),
                    crate::host::Fetch::FactoryKey,
                );
            }
        }
    }

    /// The Factory key status arrived. `None` when the host could not say.
    /// Every sign-in that was waiting gets the same answer.
    pub(crate) fn factory_key_fetched(&mut self, result: Result<Value, client::http::HttpError>) {
        let waiting = std::mem::take(&mut self.chat.factory_key);
        if waiting.is_empty() {
            return;
        }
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
        for effect in waiting {
            self.acp_step(Event::FactoryKeyStatus(effect, stored));
        }
    }

    /// A remembered-method read.
    ///
    /// `authoritative` is a host merge after this client's revision moved. Those values
    /// replace methods this client did not change. The first read does not: a remember
    /// that has not reached the host yet stays. A remember that waited for the revision
    /// is written after the read.
    pub(crate) fn auth_methods_loaded(&mut self, data: Option<Value>, authoritative: bool) {
        let replace = authoritative && !self.auth_methods_held();
        if let Some(map) = data.and_then(|value| value.as_object().cloned()) {
            let book = &mut self.chat.acp.book.remembered_auth_methods;
            if replace {
                book.clear();
            }
            for (config, method) in map {
                let config = config.trim();
                let Some(method) = method
                    .as_str()
                    .map(str::trim)
                    .filter(|method| !method.is_empty())
                else {
                    continue;
                };
                if config.is_empty() {
                    continue;
                }
                if replace {
                    book.insert(config.to_owned(), method.to_owned());
                } else {
                    book.entry(config.to_owned())
                        .or_insert_with(|| method.to_owned());
                }
            }
            log::info!("[chat] {} remembered auth methods", book.len());
        }
        if !self.release_held_auth_methods() {
            return;
        }
        let data = serde_json::to_value(&self.chat.acp.book.remembered_auth_methods)
            .unwrap_or(Value::Null);
        self.write_shared(Shared::AcpAuthMethods, data);
    }
}
