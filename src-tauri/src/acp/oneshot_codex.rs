//! What a one-shot session does for agents like Codex ACP: it selects the
//! asking mode also when the session starts in it, and goes on after a
//! refused tool ended the turn.

use std::time::{Duration, Instant};

use agent_client_protocol::v1::schema::ToolKind;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{OneShotError, OneShotReply, OneShotSession};
use crate::acp::config::AgentConfig;

/// The one mode of Codex that asks about every edit and network access.
pub(super) const CODEX_ASKING_MODE: &str = "read-only";

/// Whether `config` launches Codex ACP: by its registry id, or by the
/// adapter a launch of the user's own names.
pub(super) fn is_codex(config: &AgentConfig) -> bool {
    let registered = config
        .config_id
        .as_deref()
        .is_some_and(|id| crate::acp::approval_reach::registry_id(id) == "codex-acp");
    registered
        || std::iter::once(&config.command)
            .chain(&config.args)
            .any(|part| {
                part.rsplit(['/', '\\']).any(|name| {
                    let name = name.split('@').next().unwrap_or(name);
                    matches!(name, "codex-acp" | "codex-acp.cmd" | "codex-acp.exe")
                })
            })
}

/// A tool the host refused in a headless session. Rides the
/// `permission_resolved` event that only the session's owner reads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefusedTool {
    /// The ACP tool kind, when the host saw one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// The call's title, redacted and cut.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
}

impl RefusedTool {
    pub(crate) fn new(kind: Option<ToolKind>, title: String) -> Self {
        let kind = kind
            .and_then(|kind| serde_json::to_value(kind).ok())
            .and_then(|kind| kind.as_str().map(str::to_string));
        Self { kind, title }
    }

    pub(super) fn of_event(payload: &Value) -> Option<Self> {
        Self::deserialize(payload.get("refusedTool")?).ok()
    }

    fn describe(&self) -> String {
        match (self.title.as_str(), self.kind.as_deref()) {
            ("", None) => "a tool".to_string(),
            ("", Some(kind)) => format!("a tool of kind `{kind}`"),
            (title, None) => format!("the tool \"{title}\""),
            (title, Some(kind)) => format!("the tool \"{title}\" (kind `{kind}`)"),
        }
    }

    fn retry_prompt(&self) -> String {
        format!(
            "Permission to use {} was refused, so your turn stopped. Do not try that again. \
             Continue the task without it, and answer in the format the task asks for.",
            self.describe()
        )
    }
}

impl OneShotSession {
    /// [`Self::prompt`]. Codex offers `cancel` as its only way to refuse an
    /// edit or a command, which ends the turn. When the host refused a tool
    /// in a turn that ended so, the agent hears once that the tool was
    /// refused and goes on, inside the same `timeout`.
    pub(super) async fn prompt_past_refusal(
        &mut self,
        text: &str,
        timeout: Duration,
    ) -> Result<OneShotReply, OneShotError> {
        let began = Instant::now();
        let refused = match self.turn(text, timeout).await {
            Err(OneShotError::ToolRefused(refused)) => refused,
            other => return other,
        };
        let agent_id = self.agent.agent_id.clone();
        log::info!(
            "[acp-oneshot] agent {agent_id} ended its turn after a refused {:?} tool; asking once more",
            refused.kind
        );
        let remaining = timeout.saturating_sub(began.elapsed());
        if remaining.is_zero() {
            return Err(OneShotError::Timeout(timeout));
        }
        match self.turn(&refused.retry_prompt(), remaining).await {
            Err(OneShotError::Timeout(_)) => Err(OneShotError::Timeout(timeout)),
            Err(OneShotError::ToolRefused(again)) => {
                log::warn!(
                    "[acp-oneshot] agent {agent_id} ended its turn again after a refused {:?} tool",
                    again.kind
                );
                Err(OneShotError::ToolRefused(again))
            }
            other => other,
        }
    }
}

impl std::fmt::Display for RefusedTool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.describe())
    }
}
