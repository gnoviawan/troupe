//! Headless one-shot prompts: run a prompt on a fresh ephemeral ACP session
//! with no renderer attached and get the agent's final reply text back.
//!
//! Each [`OneShotSession`] owns a private agent process. The agent is spawned
//! with [`AcpManager::spawn_private`], so its events reach only this module's
//! [`ReplyCollector`] sink and never the WS relay: nothing is shown to,
//! persisted for, or replayed to a client, on desktop and `termul-server`
//! alike. The session is ephemeral, so the host injects no plan MCP server and
//! the driver auto-cancels questions and elicitations. It starts with the
//! request's MCP servers whose transport the agent supports; the manager adds
//! stored OAuth tokens as it does for chat sessions. Permission requests are
//! answered from the request's [`ToolAllowlist`], which only holds when the
//! agent asks. So before each prompt the session is put in a mode that asks
//! about everything, the same way as a crew member that asks first
//! ([`crate::crew::session_asking`]), and an agent that cannot be put in one
//! gets no prompt ([`OneShotError::CannotAsk`]). [`super::headless`] has the
//! agents for which that is not enough. One that names no modes runs: the host
//! cannot tell whether it asks. Claude Agent ACP is asked to load no settings
//! files and offer no bypass mode.
//! `agy acp` takes no such settings, so it does not start while its saved
//! settings let tools run unasked (`antigravity_guard`).

use std::fmt;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use agent_client_protocol::v1::schema::{
    AgentCapabilities, ContentBlock, McpServer, SessionModeState, StopReason, TextContent,
};
use parking_lot::Mutex;
use tokio_util::sync::CancellationToken;

use crate::acp::approval_reach::listed_asking_mode;
use crate::acp::config::{AgentConfig, AgentId, SessionId};
use crate::acp::events::{self, SessionModelState};
use crate::acp::headless::{codex_config, rule, Rule};
use crate::acp::manager::{
    gate_mcp_servers, AcpManager, InitialOptions, SessionCreationContext, ACP_AUTH_REQUIRED_PREFIX,
};
use crate::acp::session::ToolAllowlist;
use crate::crew::session_asking::ask_about_all;
use crate::web::sink::{AcpEvent, EventSink};

#[path = "oneshot_codex.rs"]
mod codex;
pub use codex::RefusedTool;

/// How long a timed-out turn may take to settle after its cancel. The driver
/// force-resolves a cancelled turn after its own 5 s grace, so this bound is
/// only reached by a wedged driver.
const CANCEL_SETTLE: Duration = Duration::from_secs(10);

/// What to launch for a one-shot session.
#[derive(Debug, Clone)]
pub struct OneShotRequest {
    /// The agent's launch config. Configs are client-owned, so the caller
    /// resolves it before asking for a session.
    pub config: AgentConfig,
    pub cwd: String,
    /// Option value id of the agent's model selector; `None` keeps the
    /// agent's default.
    pub model: Option<String>,
    /// Selects the Claude account of a managed Claude agent.
    pub project_id: Option<String>,
    /// The tool kinds the host allows when the agent asks; it refuses the rest.
    pub tools: ToolAllowlist,
    /// Servers whose transport the agent does not support are skipped.
    pub mcp_servers: Vec<McpServer>,
    /// Ends a turn with [`OneShotError::ToolUsed`] as soon as the agent shows
    /// a tool call, one the host refuses included.
    pub forbid_tools: bool,
}

/// A completed turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OneShotReply {
    /// The text of the agent's last message in the turn: tool calls, thought
    /// chunks and subagent text are not part of it.
    pub text: String,
    /// Never [`StopReason::Cancelled`]: that is [`OneShotError::Cancelled`].
    pub stop_reason: StopReason,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OneShotError {
    /// The agent could not be launched, initialized or open a session.
    Spawn(String),
    /// The agent, or the Claude account it runs as, needs a sign-in.
    AuthRequired(String),
    /// The agent does not offer the requested model, or refused to switch.
    ModelUnavailable(String),
    /// The agent may use tools without asking, and could not be made to ask.
    CannotAsk(String),
    /// In the mode that asks the agent only answers, but its work has it act.
    OnlyAnswers {
        mode: String,
        /// What the work does, such as "editing files".
        acts: &'static str,
    },
    /// The turn outlived its wall-clock budget and was cancelled.
    Timeout(Duration),
    /// The agent ended the turn as cancelled.
    Cancelled,
    /// The agent ended the turn as cancelled after the host refused this
    /// tool, also when asked once more.
    ToolRefused(RefusedTool),
    /// The agent used a tool in a session that forbids them.
    ToolUsed,
    /// The agent failed the turn, or its process went away.
    Agent(String),
}

impl fmt::Display for OneShotError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Spawn(detail) => write!(f, "agent did not start: {detail}"),
            Self::AuthRequired(detail) => write!(f, "agent needs sign-in: {detail}"),
            Self::ModelUnavailable(detail) => write!(f, "model unavailable: {detail}"),
            Self::CannotAsk(why) => write!(
                f,
                "the agent did not get the work, because it may use tools without asking: {why}"
            ),
            Self::OnlyAnswers { mode, acts } => write!(
                f,
                "the agent did not get the work, because it only answers in its {mode} mode, the one that asks; turn off {acts} for this step, or use another agent"
            ),
            Self::Timeout(budget) => write!(f, "agent turn timed out after {budget:?}"),
            Self::Cancelled => f.write_str("agent cancelled the turn"),
            Self::ToolRefused(tool) => write!(
                f,
                "agent stopped because {tool} was refused; allow that kind of tool or change the prompt"
            ),
            Self::ToolUsed => f.write_str("agent used a tool"),
            Self::Agent(detail) => write!(f, "agent turn failed: {detail}"),
        }
    }
}

impl std::error::Error for OneShotError {}

/// A live ephemeral session on a private agent. Prompt it any number of
/// times, then [`dispose`](Self::dispose) it. Dropping it also stops the
/// agent, so an abandoned run never leaks the process.
pub struct OneShotSession {
    agent: AgentLease,
    session_id: SessionId,
    collector: Arc<ReplyCollector>,
    forbid_tools: bool,
    rule: Rule,
}

impl OneShotSession {
    /// Spawn the agent, open an ephemeral session in `request.cwd`, select
    /// `request.model` and make the agent ask. Any failure stops the agent
    /// before returning.
    pub async fn start(
        manager: &Arc<AcpManager>,
        request: OneShotRequest,
    ) -> Result<Self, OneShotError> {
        let OneShotRequest {
            mut config,
            cwd,
            model,
            project_id,
            tools,
            mcp_servers,
            forbid_tools,
        } = request;
        let agent_name = config.name.clone();
        // `make_it_ask` still sets it and checks the answer before each prompt.
        let listed = config.config_id.as_deref().and_then(listed_asking_mode);
        let rule = rule(config.config_id.as_deref(), &tools);
        let ready =
            rule.and_then(|rule| codex_config::turn_off(&mut config, &tools).map(|()| rule));
        let rule = ready.map_err(|why| {
            log::warn!("[acp-oneshot] {agent_name} is not started: {why}");
            OneShotError::CannotAsk(why.to_string())
        })?;
        // A confined run starts in a mode of its own.
        let listed = listed.filter(|_| rule != Rule::Confined);
        let first_mode = listed.unwrap_or("default");
        let pi = crate::acp::vendor::launches_pi(&config);
        let collector = Arc::new(ReplyCollector::default());
        let _plan = opencode::plan(&mut config, &cwd, &tools, &mcp_servers);
        let spawned = manager
            .spawn_private(
                config,
                project_id.as_deref(),
                &crate::acp::claude_agent::LaunchChat::None,
                vec![collector.clone()],
                crate::acp::manager::SubagentSessions::Withhold,
            )
            .await
            .map_err(|error| {
                log::warn!("[acp-oneshot] {agent_name} spawn failed: {error}");
                start_error(error)
            })?;
        let agent = AgentLease {
            manager: manager.clone(),
            agent_id: spawned.agent_id,
        };
        // Only now is the account's `--gemini-dir` known.
        if let Err(refusal) = manager
            .check_saved_permissions(&agent.agent_id, "a one-shot session")
            .await
        {
            return Err(OneShotError::Spawn(refusal.message()));
        }
        // Also one that runs under an id of its user.
        let rule = if opencode::check(&agent.agent_id, &spawned.capabilities)? {
            Rule::Confined
        } else if rule == Rule::Confined {
            return Err(opencode::refuse(&agent.agent_id, "it is no OpenCode"));
        } else {
            rule
        };
        let (mcp_servers, skipped) = usable_mcp_servers(&spawned.capabilities, mcp_servers);
        if !skipped.is_empty() {
            log::info!(
                "[acp-oneshot] agent {} does not support the transport of MCP servers {skipped:?}; skipping them",
                agent.agent_id
            );
        }
        log::info!(
            "[acp-oneshot] agent {} session/new with {} MCP server(s)",
            agent.agent_id,
            mcp_servers.len()
        );
        let created = manager
            .new_session_with_context(
                &agent.agent_id,
                cwd,
                mcp_servers,
                SessionCreationContext {
                    project_id,
                    ephemeral: true,
                    throwaway: true,
                    tool_allowlist: Some(tools),
                    initial_options: InitialOptions::for_new(model.as_deref(), first_mode),
                    ..SessionCreationContext::default()
                },
            )
            .await
            .map_err(|error| {
                log::warn!(
                    "[acp-oneshot] agent {} session/new failed: {error}",
                    agent.agent_id
                );
                start_error(error)
            })?;
        let session_id = created.session_id;
        let _ = collector.session_id.set(session_id.0.clone());
        if pi {
            ensure_pi_asks(created.modes.as_ref())?;
        }
        if rule == Rule::Confined {
            opencode::ensure(&agent.agent_id, &session_id, created.modes.as_ref())?;
        }
        if let Some(model) = &model {
            select_model(manager, &agent.agent_id, &session_id, created.models, model).await?;
        }
        // Last, because an agent may change its modes with the model.
        make_it_ask(manager, &agent.agent_id, &session_id, rule).await?;
        log::info!(
            "[acp-oneshot] agent {} ({agent_name}) session {} ready (model={})",
            agent.agent_id,
            crate::logging::redact_session_id(&session_id.0),
            model.as_deref().unwrap_or("default")
        );
        Ok(Self {
            agent,
            session_id,
            collector,
            forbid_tools,
            rule,
        })
    }

    /// Resolves once the agent showed a tool call this session forbids.
    async fn forbidden_tool(&self) {
        if self.forbid_tools {
            self.collector.tool_used.cancelled().await;
        } else {
            std::future::pending().await
        }
    }

    /// Run one turn and return the agent's final message. A turn still
    /// running after `timeout` is cancelled and fails with
    /// [`OneShotError::Timeout`]; the session stays usable afterwards. After
    /// [`OneShotError::ToolUsed`] the turn may still run: dispose the session.
    /// A turn the agent cancelled over a refused tool is tried once more.
    pub async fn prompt(
        &mut self,
        text: &str,
        timeout: Duration,
    ) -> Result<OneShotReply, OneShotError> {
        self.prompt_past_refusal(text, timeout).await
    }

    async fn turn(&mut self, text: &str, timeout: Duration) -> Result<OneShotReply, OneShotError> {
        let AgentLease { manager, agent_id } = &self.agent;
        let session = crate::logging::redact_session_id(&self.session_id.0);
        let began = Instant::now();
        // The mode and the options may have changed since the last one.
        let asks = make_it_ask(manager, agent_id, &self.session_id, self.rule);
        match tokio::time::timeout(timeout, asks).await {
            Ok(asks) => asks?,
            Err(_) => return Err(OneShotError::Timeout(timeout)),
        }
        // The settings may have changed since the start.
        manager
            .check_saved_permissions(agent_id, "a one-shot turn")
            .await
            .map_err(|refusal| OneShotError::Agent(refusal.message()))?;
        self.collector.begin_turn();
        let content = vec![ContentBlock::Text(TextContent::new(text))];
        let started = manager
            .start_prompt(agent_id, self.session_id.clone(), content, None, None)
            .await
            .map_err(|error| self.turn_error(error))?;
        let completion = manager.wait_prompt(started);
        tokio::pin!(completion);
        let ended = tokio::select! {
            // First, so a turn that ended with a tool call is no answer.
            biased;
            () = self.forbidden_tool() => {
                log::warn!("[acp-oneshot] agent {agent_id} session {session} used a tool; giving up");
                return Err(OneShotError::ToolUsed);
            }
            ended = tokio::time::timeout(timeout.saturating_sub(began.elapsed()), &mut completion) => ended,
        };
        let outcome = match ended {
            Ok(outcome) => outcome,
            Err(_) => {
                log::warn!(
                    "[acp-oneshot] agent {agent_id} session {session} turn timed out after {timeout:?}; cancelling"
                );
                if let Err(error) = manager
                    .cancel_prompt(agent_id, self.session_id.clone())
                    .await
                {
                    log::warn!("[acp-oneshot] agent {agent_id} cancel failed: {error}");
                }
                // The next prompt is refused while this turn is still active.
                let _ = tokio::time::timeout(CANCEL_SETTLE, &mut completion).await;
                return Err(OneShotError::Timeout(timeout));
            }
        };
        let elapsed_ms = began.elapsed().as_millis();
        match outcome {
            Ok(StopReason::Cancelled) => {
                log::warn!(
                    "[acp-oneshot] agent {agent_id} session {session} turn cancelled by the agent after {elapsed_ms} ms"
                );
                let refused = self.collector.turn.lock().refused.take();
                Err(refused.map_or(OneShotError::Cancelled, OneShotError::ToolRefused))
            }
            Ok(stop_reason) => {
                let Some(text) = self.collector.take_reply() else {
                    log::warn!(
                        "[acp-oneshot] agent {agent_id} session {session} reply exceeded {MAX_REPLY_BYTES} bytes"
                    );
                    return Err(OneShotError::Agent(format!(
                        "reply exceeded {MAX_REPLY_BYTES} bytes"
                    )));
                };
                log::info!(
                    "[acp-oneshot] agent {agent_id} session {session} turn complete: stop_reason={stop_reason:?}, {} chars in {elapsed_ms} ms",
                    text.chars().count()
                );
                Ok(OneShotReply { text, stop_reason })
            }
            Err(error) => {
                log::warn!(
                    "[acp-oneshot] agent {agent_id} session {session} turn failed after {elapsed_ms} ms: {error}"
                );
                Err(self.turn_error(error))
            }
        }
    }

    /// The tokens in use after the last turn, as the agent reported them.
    #[must_use]
    pub fn tokens_used(&self) -> Option<u64> {
        self.collector.turn.lock().tokens_used
    }

    /// Stop the agent and wait (bounded) for its driver to exit.
    pub async fn dispose(self) {
        let AgentLease { manager, agent_id } = &self.agent;
        manager.drop_oneshot_session(agent_id, &self.session_id).await;
        if let Err(error) = manager.kill(agent_id).await {
            log::warn!("[acp-oneshot] agent {agent_id} dispose failed: {error}");
        }
        log::info!("[acp-oneshot] agent {agent_id} disposed");
    }

    #[cfg(test)]
    pub(crate) fn agent_id(&self) -> &AgentId {
        &self.agent.agent_id
    }

    fn turn_error(&self, error: String) -> OneShotError {
        if self.collector.turn_auth_required() {
            OneShotError::AuthRequired(error)
        } else {
            OneShotError::Agent(error)
        }
    }
}

/// Stops the agent on drop. `kill` is idempotent, so the drop after an
/// awaited [`OneShotSession::dispose`] is a no-op.
struct AgentLease {
    manager: Arc<AcpManager>,
    agent_id: AgentId,
}

impl Drop for AgentLease {
    fn drop(&mut self) {
        self.manager.kill_detached(&self.agent_id);
    }
}

async fn make_it_ask(
    manager: &Arc<AcpManager>,
    agent_id: &AgentId,
    session_id: &SessionId,
    rule: Rule,
) -> Result<(), OneShotError> {
    let Rule::Asks { acts } = rule else {
        return opencode::ensure(agent_id, session_id, None);
    };
    let only_answers = ask_about_all(manager, agent_id, session_id).await;
    let error = match (only_answers, acts) {
        (Err(why), _) => OneShotError::CannotAsk(why),
        (Ok(Some(mode)), Some(acts)) => OneShotError::OnlyAnswers { mode, acts },
        (Ok(_), _) => return Ok(()),
    };
    log::warn!("[acp-oneshot] agent {agent_id} gets no prompt: {error}");
    Err(error)
}

async fn select_model(
    manager: &Arc<AcpManager>,
    agent_id: &AgentId,
    session_id: &SessionId,
    offered: Option<SessionModelState>,
    model: &str,
) -> Result<(), OneShotError> {
    let Some(offered) = offered else {
        return Err(OneShotError::ModelUnavailable(format!(
            "the agent offers no model selector (requested `{model}`)"
        )));
    };
    if offered.current_model_id == model {
        return Ok(());
    }
    if !offered.available_models.iter().any(|m| m.model_id == model) {
        return Err(OneShotError::ModelUnavailable(format!(
            "the agent does not offer `{model}`"
        )));
    }
    manager
        .set_model(agent_id, session_id.clone(), model.to_string())
        .await
        .map_err(|error| {
            log::warn!("[acp-oneshot] agent {agent_id} model switch failed: {error}");
            OneShotError::ModelUnavailable(error)
        })
}

/// Pi asks about nothing by itself. Only the host's adapter holds it to the
/// allowlist, and says so with the mode it starts a one-shot session in.
fn ensure_pi_asks(modes: Option<&SessionModeState>) -> Result<(), OneShotError> {
    let asking = listed_asking_mode("pi-acp");
    if modes.is_some_and(|modes| Some(modes.current_mode_id.0.as_ref()) == asking) {
        return Ok(());
    }
    log::warn!("[acp-oneshot] refused Pi: its tools cannot be limited");
    Err(OneShotError::Spawn(
        "Pi runs tools without asking, and Troupe could not limit them. Install Pi 0.99 or later and Node.js, or choose another agent."
            .to_string(),
    ))
}

/// The servers `session/new` accepts for an agent with `capabilities`, and
/// the names of the rest.
fn usable_mcp_servers(
    capabilities: &AgentCapabilities,
    servers: Vec<McpServer>,
) -> (Vec<McpServer>, Vec<String>) {
    let (usable, skipped): (Vec<_>, Vec<_>) = servers
        .into_iter()
        .partition(|server| gate_mcp_servers(capabilities, std::slice::from_ref(server)).is_ok());
    let names = skipped
        .iter()
        .map(|server| match server {
            McpServer::Http(http) => http.name.clone(),
            McpServer::Sse(sse) => sse.name.clone(),
            McpServer::Stdio(stdio) => stdio.name.clone(),
            _ => "(unknown transport)".to_string(),
        })
        .collect();
    (usable, names)
}

fn start_error(error: String) -> OneShotError {
    if is_auth_required(&error) {
        OneShotError::AuthRequired(error)
    } else {
        OneShotError::Spawn(error)
    }
}

/// The manager's tagged auth failures: an agent `AuthRequired` RPC error, or
/// a managed Claude account that is signed out.
fn is_auth_required(error: &str) -> bool {
    error
        .strip_prefix(ACP_AUTH_REQUIRED_PREFIX)
        .is_some_and(|rest| rest.starts_with(": "))
        || crate::acp::claude_accounts::strip_signed_out_tag(error).is_some()
        || crate::acp::codex_accounts::strip_signed_out_tag(error).is_some()
        || crate::acp::antigravity_accounts::strip_signed_out_tag(error).is_some()
}

/// The private agent's only sink: keeps the text of the current turn's last
/// agent message, and whether the turn failed with `AuthRequired` (the prompt
/// reply string drops the RPC code; the `agent_error` event keeps it).
#[derive(Default)]
struct ReplyCollector {
    session_id: OnceLock<String>,
    turn: Mutex<TurnCapture>,
    /// Cancelled by the first tool call of any of the agent's sessions, or the
    /// first request for one, which the host answers by itself.
    tool_used: CancellationToken,
}

/// Cap on one turn's collected reply, so a runaway agent cannot grow host
/// memory until the prompt timeout.
pub(crate) const MAX_REPLY_BYTES: usize = 1024 * 1024;

#[derive(Default)]
struct TurnCapture {
    text: String,
    /// The current message outgrew [`MAX_REPLY_BYTES`]; its text is dropped.
    overflowed: bool,
    message_id: Option<String>,
    /// A tool call ended the current message; the next chunk starts another.
    message_closed: bool,
    auth_required: bool,
    tokens_used: Option<u64>,
    /// The last tool the host refused in the turn.
    refused: Option<RefusedTool>,
}

impl ReplyCollector {
    fn begin_turn(&self) {
        *self.turn.lock() = TurnCapture::default();
    }

    /// The turn's final message, or `None` when it outgrew [`MAX_REPLY_BYTES`].
    fn take_reply(&self) -> Option<String> {
        let mut turn = self.turn.lock();
        (!turn.overflowed).then(|| std::mem::take(&mut turn.text))
    }

    fn turn_auth_required(&self) -> bool {
        self.turn.lock().auth_required
    }
}

impl EventSink for ReplyCollector {
    fn emit(&self, event: &AcpEvent) {
        if matches!(
            event.type_,
            events::EVENT_TOOL_CALL
                | events::EVENT_TOOL_CALL_UPDATE
                | events::EVENT_PERMISSION_RESOLVED
        ) {
            self.tool_used.cancel();
        }
        let Some(session_id) = self.session_id.get() else {
            return;
        };
        if event.sid.as_deref() != Some(session_id.as_str()) {
            return;
        }
        let payload = &event.payload;
        let mut turn = self.turn.lock();
        match event.type_ {
            events::EVENT_MESSAGE_CHUNK => {
                let is_main_agent_text = payload["role"] == "agent"
                    && payload["content"]["type"] == "text"
                    && payload.get("parentToolCallId").is_none();
                let Some(text) = payload["content"]["text"]
                    .as_str()
                    .filter(|_| is_main_agent_text)
                else {
                    return;
                };
                let message_id = payload["messageId"].as_str().map(str::to_owned);
                if turn.message_closed || (message_id.is_some() && message_id != turn.message_id) {
                    turn.text.clear();
                    turn.overflowed = false;
                    turn.message_closed = false;
                }
                if message_id.is_some() {
                    turn.message_id = message_id;
                }
                if turn.overflowed || turn.text.len() + text.len() > MAX_REPLY_BYTES {
                    turn.overflowed = true;
                    turn.text.clear();
                } else {
                    turn.text.push_str(text);
                }
            }
            events::EVENT_TOOL_CALL => turn.message_closed = true,
            events::EVENT_PERMISSION_RESOLVED => {
                turn.refused = RefusedTool::of_event(payload).or(turn.refused.take());
            }
            events::EVENT_USAGE_UPDATE => turn.tokens_used = payload["used"].as_u64(),
            events::EVENT_AGENT_ERROR
                if payload["code"].as_i64()
                    == Some(i64::from(i32::from(
                        agent_client_protocol::ErrorCode::AUTH_REQUIRED,
                    ))) =>
            {
                turn.auth_required = true;
            }
            _ => {}
        }
    }
}

#[path = "oneshot_opencode.rs"]
mod opencode;

#[cfg(test)]
#[path = "oneshot_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "oneshot_codex_tests.rs"]
mod codex_tests;
