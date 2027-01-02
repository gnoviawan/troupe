//! `_session/read`: the history of a stored session, without the writer lock
//! that `session/load` takes and without a session left open.

use serde_json::json;

use super::super::import_load::ReopenLimit;
use super::super::import_steps::finish_history_import;
use super::super::option_restore::{publish_approval_options, recorded_options};
use super::errors::reason;
use super::*;
use crate::acp::session::session_ext::Collected;
use crate::logging::redact_session_id;

/// How long the preview of a session's controls may take.
const OPTIONS_WAIT: Duration = Duration::from_secs(15);

fn read_params(session_id: &str, cwd: &str) -> Value {
    let mut params = json!({ "sessionId": session_id });
    // Without one the agent takes the folder it recorded.
    if std::path::Path::new(cwd).is_absolute() {
        params["cwd"] = json!(cwd);
    }
    params
}

fn read_error(error: agent_client_protocol::Error) -> String {
    if reason(&error) == Some("session_already_open") {
        return "ACP_IMPORT_SESSION_LIVE: the agent already holds this session".to_string();
    }
    reopen_error(error)
}

impl AcpManager {
    pub(in super::super) fn reads_history(&self, agent_id: &AgentId) -> bool {
        self.offers(agent_id, "read")
    }

    /// Record the history of `session_id` as an import does with
    /// `session/load`. The agent holds no session afterwards.
    pub(in super::super) async fn import_by_read(
        &self,
        agent_id: &AgentId,
        session_id: SessionId,
        cwd: String,
    ) -> Result<SessionReopenOutcome, String> {
        let _held = self.hold_unless_moving(None, &session_id).await;
        let mark = self.begin_taking(agent_id, &session_id).await;
        self.reject_session_owned_by_other_mid_turn(agent_id, &session_id)
            .await?;
        let key = session_id.0.clone();
        self.on_driver(
            agent_id,
            move |driver| {
                ReopenReservation::try_new(driver.state.clone(), key.clone())
                    .map_err(|refused| refused.message(&key))
            },
            move |driver, reserved| {
                Box::pin(async move {
                    let _mark = mark;
                    driver.import(reserved, session_id, cwd).await
                })
            },
        )
        .await
    }

    /// The raw updates of the history of `session_id`, cursors included.
    /// Nothing of it is recorded or shown.
    pub(super) async fn collect_history(
        &self,
        agent_id: &AgentId,
        session_id: &str,
        cwd: &str,
    ) -> Result<Vec<Value>, String> {
        let (key, cwd) = (session_id.to_string(), cwd.to_string());
        self.on_driver(
            agent_id,
            move |driver| Collecting::begin(&driver.state, key),
            |driver, collecting| Box::pin(async move { driver.collect(collecting, &cwd).await }),
        )
        .await
    }
}

impl Driver {
    async fn import(
        self,
        reserved: ReopenReservation,
        session_id: SessionId,
        cwd: String,
    ) -> Result<SessionReopenOutcome, String> {
        let key = session_id.0.as_str();
        let chat = redact_session_id(key);
        if self.state.lock().session_root(key).is_some() {
            return Err("ACP_IMPORT_SESSION_LIVE: the agent already holds this session".into());
        }
        let recorded = recorded_options(self.persistence.as_ref(), key).await;
        let Some(window) = ReplayWindowGuard::try_new_importing(self.state.clone(), key.into())
        else {
            return Err(if self.state.lock().is_abandoned_import(key) {
                "ACP_IMPORT_STILL_LOADING: the agent has not finished an earlier load of this session"
                    .into()
            } else {
                format!("ACP_REOPEN_TURN_ACTIVE: session {key}")
            });
        };
        log::info!("[acp-sessions] reading the history of session {chat} with {READ_METHOD}");
        let limit = ReopenLimit::importing(session_reopen_timeout(), &self.state, key);
        let reader = self.clone();
        let params = read_params(key, &cwd);
        let mut request: BoxFuture<'static, _> =
            Box::pin(async move { reader.request(READ_METHOD, params).await });
        let answer = limit.run(request.as_mut()).await;
        let answer = match answer {
            Ok(answer) => answer,
            Err(waited) => {
                log::warn!(
                    "[acp-sessions] {READ_METHOD} of session {chat} timed out after {waited:.0?}"
                );
                self.state.lock().abandon_import(key);
                // What the agent still sends must not reach anyone.
                let (state, key) = (self.state.clone(), key.to_string());
                let _ = self.cx.spawn(async move {
                    let _ = ReopenLimit::late(&state, &key).run(request).await;
                    drop(window);
                    drop(reserved);
                    Ok(())
                });
                return Err(format!("{READ_METHOD} timed out after {waited:.0?}"));
            }
        };
        answer.map_err(|error| {
            let error = read_error(error);
            log::warn!("[acp-sessions] {READ_METHOD} of session {chat} failed: {error}");
            error
        })?;
        finish_history_import(&self.state, &self.sinks, &self.agent_id, key)?;
        drop(window);
        let outcome = self.preview(key, &cwd).await;
        if let Some(persistence) = &self.persistence {
            publish_approval_options(
                &self.sinks,
                &self.agent_id,
                &session_id,
                recorded,
                &[],
                outcome.config_options.as_deref(),
            );
            persistence
                .record_session_model(key, outcome.models.as_ref())
                .await;
        }
        drop(reserved);
        log::info!("[acp-sessions] read the history of session {chat}");
        Ok(outcome)
    }

    /// The controls `session/load` would have answered with. A read has none,
    /// so they come from `session/options`. The history counts without them.
    async fn preview(&self, session_id: &str, cwd: &str) -> SessionReopenOutcome {
        let mut found = LoadSessionResponse::new();
        if self.caps().options {
            let params = json!({ "sessionId": session_id, "cwd": cwd });
            let answer = self.ask("session/options", params, OPTIONS_WAIT).await;
            match answer.and_then(|raw| {
                serde_json::from_value::<LoadSessionResponse>(raw).map_err(|e| e.to_string())
            }) {
                Ok(preview) => found = preview,
                Err(error) => log::warn!(
                    "[acp-sessions] no controls for session {}: {error}",
                    redact_session_id(session_id)
                ),
            }
        }
        found.into_session_reopen_outcome().0
    }

    async fn collect(&self, collecting: Collecting, cwd: &str) -> Result<Vec<Value>, String> {
        let idle = session_reopen_timeout();
        let started = tokio::time::Instant::now();
        let cap = started + super::super::import_load::IMPORT_LOAD_CAP.max(idle);
        let mut request =
            std::pin::pin!(self.request(READ_METHOD, read_params(&collecting.key, cwd)));
        let deadline = || (collecting.last().unwrap_or(started).max(started) + idle).min(cap);
        loop {
            let until = deadline();
            match tokio::time::timeout_at(until, request.as_mut()).await {
                Ok(answer) => {
                    answer.map_err(read_error)?;
                    return Ok(collecting.take());
                }
                Err(_) if deadline() <= until => {
                    return Err(format!(
                        "{READ_METHOD} timed out after {:.0?}",
                        started.elapsed()
                    ));
                }
                Err(_) => {}
            }
        }
    }
}

/// Keeps the updates of one session aside until dropped.
struct Collecting {
    state: Arc<Mutex<DriverState>>,
    key: String,
    _reserved: ReopenReservation,
}

impl Collecting {
    fn begin(state: &Arc<Mutex<DriverState>>, key: String) -> Result<Self, String> {
        let reserved = ReopenReservation::try_new(state.clone(), key.clone())
            .map_err(|refused| refused.message(&key))?;
        // The reservation's drop takes the lock, so it outlives the guard.
        let refused = {
            let mut driver = state.lock();
            if driver.session_root(&key).is_some() || driver.in_replay_window(&key) {
                Some("ACP_IMPORT_SESSION_LIVE: the agent already holds this session")
            } else if driver.session_ext().collecting.contains_key(&key) {
                Some("the history of this chat is being read already")
            } else {
                let ext = driver.session_ext();
                ext.collecting.insert(key.clone(), Collected::default());
                None
            }
        };
        if let Some(refused) = refused {
            return Err(refused.into());
        }
        Ok(Self {
            state: state.clone(),
            key,
            _reserved: reserved,
        })
    }

    fn last(&self) -> Option<tokio::time::Instant> {
        let mut state = self.state.lock();
        state.session_ext().collecting.get(&self.key)?.last
    }

    fn take(&self) -> Vec<Value> {
        let mut state = self.state.lock();
        state
            .session_ext()
            .collecting
            .get_mut(&self.key)
            .map(|collected| std::mem::take(&mut collected.updates))
            .unwrap_or_default()
    }
}

impl Drop for Collecting {
    fn drop(&mut self) {
        self.state.lock().session_ext().collecting.remove(&self.key);
    }
}
