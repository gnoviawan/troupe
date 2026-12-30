//! A launch that could not start its chat keeps the chat (`finalizeChatLaunch`'s catch and
//! `retryFailedLaunch`, `slices/launch.ts` and `slices/session.ts`): the placeholder stays with
//! the prompt the user sent, its banner says why, and Retry runs the launch again from the
//! recorded config, picks and first turn. The launch itself (spawn, `session/new`) is the app's.

use serde::Deserialize;
use serde_json::{Value, json};

use super::host_error::HostError;
use super::setup_error::classify_setup_error;
use super::types::{Object, SessionStatus};
use super::{Effect, Env, State};

const SOURCE: &str = "acp.finalizeChatLaunch";

/// What a failed launch records. `session_id` is the placeholder: the one a Retry ran on, or a
/// new one the app chose for a launch that had none.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FailedLaunch {
    pub session_id: String,
    /// The agent config the launch started (`launchConfigId`).
    pub config_id: String,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub quick: bool,
    #[serde(default)]
    pub worktree_path: Option<String>,
    #[serde(default)]
    pub worktree_branch: Option<String>,
    /// The first prompt as the bubble shows it.
    #[serde(default)]
    pub display_blocks: Vec<Value>,
    /// The first turn as it goes to the agent (`launchFirstTurnBlocks`).
    #[serde(default)]
    pub first_turn: Option<Vec<Value>>,
    /// The launcher's model, mode and option picks (`pendingLauncherOptions`).
    #[serde(default)]
    pub pending: Option<Value>,
    /// The host's message and `/ws` code for the failure.
    pub message: String,
    #[serde(default)]
    pub code: Option<String>,
}

/// `launchConfigId`: the config a placeholder is starting.
pub fn launch_config_id(session: &super::types::Session) -> Option<&str> {
    session
        .rest
        .get("launchConfigId")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
}

/// Whether the chat is a launch's own (`isLaunchPlaceholderSessionId`): the host has never
/// heard of it.
#[must_use]
pub fn is_launch_placeholder(session_id: &str) -> bool {
    session_id.starts_with("launch-")
}

impl State {
    /// `isFailedLaunch`: a chat whose launch failed and offers Retry.
    pub fn is_failed_launch(&self, session_id: &str) -> bool {
        self.sessions.get(session_id).is_some_and(|session| {
            session.status == SessionStatus::Error && launch_config_id(session).is_some()
        })
    }

    /// The failure's banner text (`${classified.label}: ${classified.detail}`), classified
    /// against the launch's agent config like `classifySetupError` does.
    fn launch_failure_text(&self, config_id: &str, message: &str, code: Option<&str>) -> String {
        let command = self
            .agent_configs
            .iter()
            .find(|config| config.get("id").and_then(Value::as_str) == Some(config_id))
            .and_then(|config| config.get("command"))
            .and_then(Value::as_str);
        let error = HostError::new(message.to_owned(), code.map(str::to_owned));
        let classified = classify_setup_error(&error, command);
        format!(
            "{}: {}",
            classified["label"].as_str().unwrap_or_default(),
            classified["detail"].as_str().unwrap_or_default()
        )
    }

    /// The `finalizeChatLaunch` catch for a create-phase failure: the placeholder (made now when
    /// the launch had none) is stamped `error` with the actionable text and what Retry needs.
    /// A placeholder a Retry failed on keeps the record it already has and only takes the new
    /// text.
    pub(crate) fn fail_chat_launch(
        &mut self,
        failed: FailedLaunch,
        env: &mut Env<'_>,
        fx: &mut Vec<Effect>,
    ) {
        let text =
            self.launch_failure_text(&failed.config_id, &failed.message, failed.code.as_deref());
        let fresh = !self.sessions.contains_key(&failed.session_id);
        if fresh {
            let mut launch = Object::new();
            launch.insert("configId".into(), json!(failed.config_id));
            for (key, value) in [
                ("cwd", &failed.cwd),
                ("projectId", &failed.project_id),
                ("worktreePath", &failed.worktree_path),
                ("worktreeBranch", &failed.worktree_branch),
            ] {
                if let Some(value) = value {
                    launch.insert(key.into(), json!(value));
                }
            }
            if failed.quick {
                launch.insert("kind".into(), json!("quick"));
            }
            launch.insert("initialUserBlocks".into(), json!(failed.display_blocks));
            self.insert_launch_placeholder(failed.session_id.clone(), &launch, env);
        }
        let Some(session) = self.sessions.get_mut(&failed.session_id) else {
            return;
        };
        session.status = SessionStatus::Error;
        session.active_turn = false;
        session.open_turn_id = None;
        session.last_error = Some(Some(text));
        session.last_error_code = Some(None);
        session.last_error_data = None;
        if fresh {
            session
                .rest
                .insert("launchConfigId".into(), json!(failed.config_id));
            session.rest.insert(
                "pendingLauncherOptions".into(),
                failed.pending.unwrap_or(Value::Null),
            );
            session
                .rest
                .insert("launchFirstTurnBlocks".into(), json!(failed.first_turn));
        }
        self.launching_session_ids.remove(&failed.session_id);
        fx.push(Effect::warn(
            SOURCE,
            format!(
                "Chat launch for {} failed; the chat stays with Retry",
                failed.session_id
            ),
        ));
    }

    /// `retryFailedLaunch`'s first step: the failed chat starts again, its banner gone and its
    /// transcript kept. False when the chat has no failed launch to retry.
    pub(crate) fn begin_launch_retry(&mut self, session_id: &str) -> bool {
        if !self.is_failed_launch(session_id) {
            return false;
        }
        let Some(session) = self.sessions.get_mut(session_id) else {
            return false;
        };
        session.status = SessionStatus::Initializing;
        session.last_error = Some(None);
        session.last_error_code = Some(None);
        session.last_error_data = None;
        self.launching_session_ids
            .insert(session_id.to_owned(), json!(true));
        true
    }

    /// The launch a Retry ran ended without starting the chat and without a host verdict (the
    /// user cancelled it, or its agent could not take the first prompt): back to the failed
    /// chat with `message`.
    pub(crate) fn restamp_failed_launch(&mut self, session_id: &str, message: &str) {
        let Some(session) = self.sessions.get_mut(session_id) else {
            return;
        };
        if session.status != SessionStatus::Initializing || launch_config_id(session).is_none() {
            return;
        }
        session.status = SessionStatus::Error;
        session.last_error = Some(Some(message.to_owned()));
        session.last_error_code = Some(None);
        session.last_error_data = None;
        self.launching_session_ids.remove(session_id);
    }

    /// The first turn, picks and config a Retry runs again, from the placeholder's record.
    pub fn failed_launch_record(&self, session_id: &str) -> Option<RetryRecord> {
        let session = self
            .sessions
            .get(session_id)
            .filter(|_| self.is_failed_launch(session_id))?;
        let blocks = |key: &str| -> Option<Vec<Value>> {
            session.rest.get(key).and_then(Value::as_array).cloned()
        };
        Some(RetryRecord {
            config_id: launch_config_id(session)?.to_owned(),
            cwd: session
                .rest
                .get("cwd")
                .and_then(Value::as_str)
                .map(str::to_owned),
            project_id: session
                .rest
                .get("projectId")
                .and_then(Value::as_str)
                .map(str::to_owned),
            quick: session.rest.get("kind").and_then(Value::as_str) == Some("quick"),
            worktree_path: session
                .rest
                .get("worktreePath")
                .and_then(Value::as_str)
                .map(str::to_owned),
            worktree_branch: session
                .rest
                .get("worktreeBranch")
                .and_then(Value::as_str)
                .map(str::to_owned),
            first_turn: blocks("launchFirstTurnBlocks"),
            pending: session
                .rest
                .get("pendingLauncherOptions")
                .filter(|v| !v.is_null())
                .cloned(),
            display: self
                .messages
                .get(session_id)
                .and_then(|list| super::queries::last_own_user_prompt_blocks(list))
                .map(<[Value]>::to_vec),
        })
    }
}

/// What `retryFailedLaunch` reads off the failed chat.
#[derive(Clone, Debug, PartialEq)]
pub struct RetryRecord {
    pub config_id: String,
    pub cwd: Option<String>,
    pub project_id: Option<String>,
    pub quick: bool,
    pub worktree_path: Option<String>,
    pub worktree_branch: Option<String>,
    /// `launchFirstTurnBlocks`: the turn as sent; it wins over the painted one (a hand-off
    /// paints display text but sends more).
    pub first_turn: Option<Vec<Value>>,
    pub pending: Option<Value>,
    /// The user message the chat shows: what Retry sends when no first turn was recorded.
    pub display: Option<Vec<Value>>,
}
