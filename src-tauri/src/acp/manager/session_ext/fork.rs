//! Fork a chat: `session/fork` copies the agent's history, whole or up to a
//! turn, and the import copies that into a new chat of Troupe.
//!
//! Troupe resumes without a replay, so live cursors are incomplete. The
//! cursor of a turn is looked up when it is needed, in a `_session/read` of
//! the source. The agent refuses that read on the connection that holds the
//! session, so a private agent does it then.

use std::collections::HashSet;

use serde_json::json;

use super::turns::{cut_after, find_saved, is_last_stored, replayed_turns, saved_turns, Cut};
use super::*;
use crate::acp::agent_session_import::{
    import_fork, ImportAgentSessionError, ImportAgentSessionRequest,
};
use crate::acp::claude_agent::LaunchChat;
use crate::acp::codex_agent::CodexLaunchAuth;
use crate::acp::session_persistence::SessionMetadata;
use crate::logging::redact_session_id;

/// Chats with a fork on its way.
static FORKING: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Mutex::default);

struct ForkSlot(String);

impl ForkSlot {
    fn claim(id: &str) -> Option<Self> {
        FORKING
            .lock()
            .insert(id.to_string())
            .then(|| Self(id.into()))
    }
}

impl Drop for ForkSlot {
    fn drop(&mut self) {
        FORKING.lock().remove(&self.0);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ForkAt {
    Whole,
    /// After the turn whose prompt clients know by this id.
    AfterTurn(String),
}

#[derive(Debug, Clone)]
pub(crate) struct ForkRequest {
    pub agent_id: AgentId,
    pub session_id: String,
    pub at: ForkAt,
}

#[derive(Debug)]
pub(crate) enum ForkError {
    NotFound,
    /// The request cannot be served as asked.
    Refused(String),
    Agent(String),
    Import(ImportAgentSessionError),
}

#[derive(Debug)]
pub(crate) struct Forked {
    pub metadata: SessionMetadata,
    /// The new chat has an Account choice of its own.
    pub own_account: bool,
}

/// An agent started for one read.
struct Reader<'a> {
    acp: &'a AcpManager,
    agent: AgentId,
}

impl Drop for Reader<'_> {
    fn drop(&mut self) {
        self.acp.kill_detached(&self.agent);
    }
}

fn fork_title(source: &SessionMetadata) -> String {
    let title = source.title.as_deref().map(str::trim).unwrap_or_default();
    let title = title.strip_suffix(" (fork)").unwrap_or(title);
    if title.is_empty() {
        "Forked chat".to_string()
    } else {
        format!("{title} (fork)")
    }
}

impl AcpManager {
    /// `cleanup` forgets what the relay holds of a fork whose import failed.
    pub(crate) async fn fork_chat<F, Fut>(
        self: &Arc<Self>,
        request: ForkRequest,
        cleanup: F,
    ) -> Result<Forked, ForkError>
    where
        F: FnOnce(String) -> Fut,
        Fut: Future<Output = ()>,
    {
        let chat = redact_session_id(&request.session_id);
        log::info!(
            "[acp-fork] start chat={chat} at_turn={}",
            request.at != ForkAt::Whole
        );
        let result = self.fork_once(request, cleanup).await;
        match &result {
            Ok(forked) => log::info!(
                "[acp-fork] chat={chat} forked into {}",
                redact_session_id(&forked.metadata.session_id)
            ),
            Err(error) => log::warn!("[acp-fork] chat={chat} failed: {error:?}"),
        }
        result
    }

    async fn fork_once<F, Fut>(
        self: &Arc<Self>,
        request: ForkRequest,
        cleanup: F,
    ) -> Result<Forked, ForkError>
    where
        F: FnOnce(String) -> Fut,
        Fut: Future<Output = ()>,
    {
        let ForkRequest {
            agent_id,
            session_id,
            at,
        } = request;
        let persistence = self
            .persistence()
            .ok_or_else(|| ForkError::Refused("session persistence unavailable".into()))?;
        let source = persistence
            .metadata(&session_id)
            .map_err(|_| ForkError::NotFound)?;
        let namespace = self
            .stable_agent_namespace(&agent_id)
            .map_err(ForkError::Agent)?;
        if namespace != source.stable_agent_namespace {
            return Err(ForkError::Refused(
                "This chat belongs to another agent.".into(),
            ));
        }
        if !self.offers(&agent_id, "fork") {
            return Err(ForkError::Refused("This agent cannot fork chats.".into()));
        }
        let crew = crate::crew::reopen_home(&session_id, &source.cwd).await;
        if !matches!(crew, Ok(None)) {
            return Err(ForkError::Refused(
                "A crew member's chat cannot be forked.".into(),
            ));
        }
        let _slot = ForkSlot::claim(&session_id)
            .ok_or_else(|| ForkError::Refused("This chat is being forked already.".into()))?;

        let cut = match &at {
            ForkAt::Whole => Cut::Whole,
            ForkAt::AfterTurn(turn) => {
                self.find_cut(&persistence, &agent_id, &source, turn)
                    .await?
            }
        };
        let mut params = json!({ "sessionId": session_id, "cwd": source.cwd, "mcpServers": [] });
        if let Cut::At(cursor) = &cut {
            params["cursorId"] = json!(cursor);
        }
        let made = self
            .on_driver(
                &agent_id,
                |_| Ok(()),
                |driver, ()| Box::pin(async move { driver.fork_and_release(params).await }),
            )
            .await
            .map_err(ForkError::Agent)?;

        let launched = self.agent_launch(&agent_id).map(|launch| launch.codex);
        let own_account = self
            .codex_agent
            .inherit_chat_account(
                source.project_id.as_deref(),
                &session_id,
                &made,
                launched.as_ref(),
            )
            .map_err(|error| {
                log::warn!("[acp-fork] the account was not kept: {error}");
                ForkError::Refused("The account of this chat could not be kept.".into())
            });
        let imported = match own_account {
            Ok(own_account) => {
                let title = fork_title(&source);
                let import = ImportAgentSessionRequest {
                    agent_id: agent_id.clone(),
                    session_id: made.clone(),
                    cwd: source.cwd.clone(),
                    title: Some(title.clone()),
                    updated_at: None,
                    project_id: source.project_id.clone(),
                    worktree_path: source.worktree_path.clone(),
                    worktree_branch: source.worktree_branch.clone(),
                };
                let gone = made.clone();
                import_fork(self, &persistence, import, (&source, title), || {
                    cleanup(gone)
                })
                .await
                .map(|metadata| Forked {
                    metadata,
                    own_account,
                })
                .map_err(ForkError::Import)
            }
            Err(error) => Err(error),
        };
        if imported.is_err() {
            self.codex_agent.forget_chat_account(&made);
            if let Err(error) = self.delete_agent_session(&agent_id, SessionId(made)).await {
                log::warn!("[acp-fork] the unused fork stays on the agent: {error}");
            }
        }
        imported
    }

    async fn find_cut(
        &self,
        persistence: &Arc<SessionPersistence>,
        agent_id: &AgentId,
        source: &SessionMetadata,
        turn: &str,
    ) -> Result<Cut, ForkError> {
        let id = source.session_id.as_str();
        let _ = persistence.flush_session(id).await;
        let records = persistence
            .replay_after_async(id.to_string(), 0)
            .await
            .map_err(|error| {
                ForkError::Import(ImportAgentSessionError::Persistence(error.to_string()))
            })?;
        let saved = saved_turns(&records);
        let at = find_saved(&saved, turn)
            .ok_or_else(|| ForkError::Refused("This turn is not in the saved history.".into()))?;
        // The last turn needs no look at the agent's history.
        if is_last_stored(&saved, at) {
            return Ok(Cut::Whole);
        }
        if !self.offers(agent_id, "forkAtTurn") {
            return Err(ForkError::Refused(
                "This agent can only fork the whole chat.".into(),
            ));
        }
        let updates = self
            .read_aside(agent_id, source)
            .await
            .map_err(ForkError::Agent)?;
        cut_after(&saved, at, &replayed_turns(&updates)).map_err(ForkError::Refused)
    }

    /// The history of `source`, read where the session is not open.
    async fn read_aside(
        &self,
        agent_id: &AgentId,
        source: &SessionMetadata,
    ) -> Result<Vec<Value>, String> {
        let session = SessionId(source.session_id.clone());
        if !self.owns_session(agent_id, session.clone()).await? {
            return self
                .collect_history(agent_id, &session.0, &source.cwd)
                .await;
        }
        let launch = self
            .agent_launch(agent_id)
            .ok_or("this agent cannot read the history of an open chat")?;
        let chat = match launch.codex {
            CodexLaunchAuth::Account(account_id) => LaunchChat::New { account_id },
            _ => LaunchChat::Existing(session.clone()),
        };
        log::info!("[acp-fork] starting a reader for the history of an open chat");
        let spawned = self
            .spawn_private(
                launch.config,
                launch.project_id.as_deref(),
                &chat,
                Vec::new(),
                SubagentSessions::Withhold,
            )
            .await?;
        let reader = Reader {
            acp: self,
            agent: spawned.agent_id,
        };
        self.collect_history(&reader.agent, &session.0, &source.cwd)
            .await
    }
}

impl Driver {
    /// Make the fork and let go of it, so that the import can read it.
    async fn fork_and_release(&self, params: Value) -> Result<String, String> {
        let made = self
            .ask("session/fork", params, session_new_timeout())
            .await?;
        let id = made["sessionId"]
            .as_str()
            .filter(|id| !id.is_empty())
            .ok_or("the agent answered the fork without a session")?
            .to_string();
        let request = CloseSessionRequest::new(id.clone());
        let closed = answer_in_time("session/close", self.cx.send_request(request).block_task())
            .await
            .and_then(|answer| answer.map_err(reopen_error));
        if let Err(error) = closed {
            if self.caps().delete {
                let request = DeleteSessionRequest::new(id);
                let _ =
                    answer_in_time("session/delete", self.cx.send_request(request).block_task())
                        .await;
            }
            return Err(error);
        }
        Ok(id)
    }
}
