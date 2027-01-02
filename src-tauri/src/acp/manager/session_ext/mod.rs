//! Session extensions of the Codex adapter: reading a history without opening
//! the session (`_session/read`), sessions that stay out of the agent's
//! history, forks at a turn (`session/fork` with a cursor), the reasons a
//! reopen fails, and continuing a chat whose session the agent never stored.
//!
//! The typed protocol schema drops most of this, so it is read from the raw
//! `initialize` result and travels as raw JSON.

use futures::future::BoxFuture;
use serde_json::json;

use super::*;
use crate::acp::session::session_ext::SessionExtCaps;

mod contract;
mod errors;
mod fork;
mod fresh;
mod read;
mod turns;

pub(super) use contract::{note_contract_heard, note_reopened, remember_new_contract};
pub(crate) use errors::{is_final_refusal, tagged_reopen_error};
pub(super) use errors::{reopen_error, retry_busy_thread};
pub(crate) use fresh::{NotReopened, ReopenCall};

pub(crate) const READ_METHOD: &str = "_session/read";

/// The key in `capabilities._meta` under which the host tells clients, and
/// itself, what this module can do for the agent.
pub(crate) const META_KEY: &str = "troupeSessions";

/// Whether `config` launches the Codex adapter. `initialize` has to know
/// before the agent names itself.
pub(super) fn launches_codex(config: &AgentConfig) -> bool {
    config.config_id.as_deref() == Some(crate::acp::codex_agent::CODEX_ACP_CONFIG_ID)
        || config.command.contains("codex-acp")
        || config.args.iter().any(|arg| arg.contains("codex-acp"))
}

/// Before the connection starts.
pub(super) fn prepare(state: &Mutex<DriverState>, config: &AgentConfig) {
    state.lock().session_ext().asks_cursors = launches_codex(config);
}

/// `initialize` with `clientCapabilities.session.cursors` for Codex.
pub(super) fn with_cursors(
    message: Result<UntypedMessage, String>,
    state: &Mutex<DriverState>,
) -> Result<UntypedMessage, String> {
    let mut message = message?;
    if state.lock().session_ext().asks_cursors {
        let caps = &mut message.params["clientCapabilities"];
        if caps.is_object() {
            if !caps["session"].is_object() {
                caps["session"] = json!({});
            }
            caps["session"]["cursors"] = json!({});
        }
    }
    Ok(message)
}

fn negotiated(raw: &Value, asks_cursors: bool) -> SessionExtCaps {
    let session = &raw["agentCapabilities"]["sessionCapabilities"];
    if raw["_meta"][crate::acp::vendor::PI_MARK]["bridged"] == true {
        return SessionExtCaps {
            pi: true,
            ephemeral: true,
            close: true,
            delete: true,
            fork: true,
            cursors: true,
            ..SessionExtCaps::default()
        };
    }
    let named = raw["agentInfo"]["name"]
        .as_str()
        .is_some_and(|name| name.contains("codex-acp"));
    let codex = asks_cursors || named;
    // Claude offers the same methods, and `acp::session_fork` and the import
    // have their own ways with it.
    let read = codex && raw["_meta"]["sessionRead"]["supported"] == true;
    let close = session["close"].is_object();
    // A fork stays open on the agent, and its history is read once it is closed.
    let fork = codex && session["fork"].is_object() && close;
    SessionExtCaps {
        codex,
        pi: false,
        read,
        options: codex && session["options"].is_object(),
        ephemeral: codex && session["_meta"]["ephemeral"].is_object(),
        close,
        delete: session["delete"].is_object(),
        fork,
        cursors: fork && asks_cursors && read,
    }
}

/// Keep what the raw `initialize` result offers, and put it where clients
/// read capabilities.
pub(super) fn negotiate(
    state: &Mutex<DriverState>,
    capabilities: &mut AgentCapabilities,
    raw: &Value,
) {
    let caps = {
        let mut state = state.lock();
        let ext = state.session_ext();
        ext.caps = negotiated(raw, ext.asks_cursors);
        ext.caps
    };
    // Only the host speaks for this key.
    if let Some(meta) = capabilities.meta.as_mut() {
        meta.remove(META_KEY);
    }
    if caps.codex || caps.pi {
        let meta = capabilities.meta.get_or_insert_with(Meta::new);
        if caps.fork {
            meta.insert(
                super::fork_launch::FORK_META_KEY.to_string(),
                json!({ "supported": true, "atMessage": caps.cursors }),
            );
        }
        meta.insert(
            META_KEY.to_string(),
            json!({
                "codex": caps.codex,
                "read": caps.read,
                "ephemeral": caps.ephemeral,
                "fork": caps.fork,
                "forkAtTurn": caps.cursors,
            }),
        );
        log::info!("[acp-sessions] negotiated {caps:?}");
    }
}

fn offered(capabilities: &AgentCapabilities, what: &str) -> bool {
    capabilities
        .meta
        .as_ref()
        .and_then(|meta| meta.get(META_KEY))
        .and_then(|offered| offered.get(what))
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

/// Whether the caller asked for a session that never becomes a chat, and
/// nothing about the session says otherwise.
pub(super) fn is_throwaway(context: &SessionCreationContext) -> bool {
    context.throwaway && context.ephemeral && !context.promotable && context.child_origin.is_none()
}

/// `_meta` of a `session/new`, with `_meta.codex.ephemeral` for a throwaway
/// session on an agent that can keep it out of its history.
pub(super) fn new_session_meta(
    meta: Option<Meta>,
    state: &Mutex<DriverState>,
    throwaway: bool,
) -> Option<Meta> {
    if !throwaway || !state.lock().session_ext_caps().ephemeral {
        return meta;
    }
    let mut meta = meta.unwrap_or_default();
    let codex = meta.entry("codex".to_string()).or_insert_with(|| json!({}));
    if !codex.is_object() {
        *codex = json!({});
    }
    codex["ephemeral"] = json!(true);
    log::info!("[acp-sessions] opening a one-shot session outside the agent's history");
    Some(meta)
}

/// The agent opened `session_id`.
pub(super) fn opened_new(state: &Mutex<DriverState>, session_id: &str, throwaway: bool) {
    let mut state = state.lock();
    if throwaway && state.session_ext_caps().ephemeral {
        state.session_ext().throwaway.insert(session_id.to_string());
    }
}

/// A session the agent does not keep cannot become a chat.
pub(super) fn refuse_promotion(state: &Mutex<DriverState>, session_id: &str) -> Result<(), String> {
    if state.lock().session_ext().throwaway.contains(session_id) {
        log::warn!(
            "[acp-sessions] refused to promote one-shot session {}",
            crate::logging::redact_session_id(session_id)
        );
        return Err("a one-shot session cannot become a chat".to_string());
    }
    Ok(())
}

/// Claim a raw `session/update` that belongs to a collecting read, or that
/// announces a cursor. Cursors are resolved when a fork needs them.
pub(super) fn claim_update(state: &Mutex<DriverState>, params: &Value) -> bool {
    let update = &params["update"];
    let mut state = state.lock();
    let ext = state.session_ext();
    if !ext.collecting.is_empty() {
        let session_id = params["sessionId"].as_str().unwrap_or_default();
        if let Some(collected) = ext.collecting.get_mut(session_id) {
            collected.last = Some(tokio::time::Instant::now());
            collected.updates.push(update.clone());
            return true;
        }
    }
    ext.asks_cursors && update["sessionUpdate"] == "cursor_update"
}

/// What a job on the driver thread works with.
#[derive(Clone)]
pub(super) struct Driver {
    cx: ConnectionTo<Agent>,
    state: Arc<Mutex<DriverState>>,
    persistence: Option<Arc<SessionPersistence>>,
    sinks: Vec<Arc<dyn EventSink>>,
    agent_id: AgentId,
}

/// Work for the driver thread, carried by one command.
pub(super) struct Job(Box<dyn FnOnce(Driver) + Send>);

impl Job {
    pub(super) fn run(
        self,
        cx: &ConnectionTo<Agent>,
        state: &Arc<Mutex<DriverState>>,
        persistence: Option<&Arc<SessionPersistence>>,
        sinks: &[Arc<dyn EventSink>],
        agent_id: &AgentId,
    ) {
        (self.0)(Driver {
            cx: cx.clone(),
            state: state.clone(),
            persistence: persistence.cloned(),
            sinks: sinks.to_vec(),
            agent_id: agent_id.clone(),
        });
    }
}

impl Driver {
    fn caps(&self) -> SessionExtCaps {
        self.state.lock().session_ext_caps()
    }

    async fn request(
        &self,
        method: &str,
        params: Value,
    ) -> Result<Value, agent_client_protocol::Error> {
        let message = UntypedMessage::new(method, params)?;
        self.cx.send_request(message).block_task().await
    }

    /// [`Self::request`] within `limit`, with the error a caller may read.
    async fn ask(&self, method: &str, params: Value, limit: Duration) -> Result<Value, String> {
        match tokio::time::timeout(limit, self.request(method, params)).await {
            Ok(answer) => answer.map_err(reopen_error),
            Err(_) => Err(format!("{method} timed out after {limit:?}")),
        }
    }
}

impl AcpManager {
    fn offers(&self, agent_id: &AgentId, what: &str) -> bool {
        self.agents
            .lock()
            .get(agent_id)
            .is_some_and(|entry| offered(&entry.capabilities, what))
    }

    /// Run `work` on the driver of `agent_id`. `admit` runs in the command
    /// loop, in the order commands arrive; `work` then runs beside it.
    async fn on_driver<A, T>(
        &self,
        agent_id: &AgentId,
        admit: impl FnOnce(&Driver) -> Result<A, String> + Send + 'static,
        work: impl FnOnce(Driver, A) -> BoxFuture<'static, Result<T, String>> + Send + 'static,
    ) -> Result<T, String>
    where
        A: Send + 'static,
        T: Send + 'static,
    {
        let tx = self.command_tx(agent_id)?;
        send_command(&tx, |reply| {
            AcpCommand::SessionExt(Job(Box::new(move |driver: Driver| {
                let admitted = match admit(&driver) {
                    Ok(admitted) => admitted,
                    Err(refused) => {
                        let _ = reply.send(Err(refused));
                        return;
                    }
                };
                let slot = reply_slot(reply);
                let (cx, task_slot) = (driver.cx.clone(), slot.clone());
                spawn_request(&cx, slot, async move {
                    let result = work(driver, admitted).await;
                    send_reply(&task_slot, result);
                });
            })))
        })
        .await
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod loop_tests;
#[cfg(test)]
mod mock_agent;
#[cfg(test)]
mod real_tests;
