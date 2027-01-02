//! What the host adds to the `prompt_complete` of an OpenCode turn: the kind
//! of its failure (`error.opencode`) and the tokens it used (`usage`).
//!
//! The wire adapter (`vendor::opencode`) reads both. The session log drops
//! every key that contains "token", so the counts have short names.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::acp::provider_errors::ProviderErrorKind;

/// Where the adapter leaves its verdict in an error's `data`.
pub(crate) const VERDICT: &str = "troupe/opencodeError";
/// The verdict's key in the `error` of a `prompt_complete`.
pub(crate) const ERROR_KEY: &str = "opencode";
/// The key of a turn's token counts in `prompt_complete`.
pub(crate) const USAGE_KEY: &str = "usage";

/// What a failed OpenCode turn means to the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FailureKind {
    /// The provider wants a sign-in.
    SignIn,
    /// A usage, quota or rate limit.
    Limit,
    /// A slash command refused its input and says why.
    Command,
    /// The provider refused this request.
    Rejected,
    /// Anything else.
    Failed,
}

/// The host's verdict on a failed OpenCode turn.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Failure {
    pub kind: FailureKind,
    /// OpenCode's `errorName`, such as `provider.quota`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The provider's HTTP status.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<u16>,
    /// When the limit resets, in epoch milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<u64>,
}

impl Failure {
    /// The verdict in an error's `data`.
    pub(crate) fn of_data(data: Option<&Value>) -> Option<Self> {
        Self::deserialize(data?.get(VERDICT)?).ok()
    }

    /// The verdict in the `error` of a recorded `prompt_complete`.
    pub(crate) fn of_record(error: Option<&Value>) -> Option<Self> {
        Self::deserialize(error?.get(ERROR_KEY)?).ok()
    }

    pub(crate) fn provider(&self) -> Option<ProviderErrorKind> {
        match self.kind {
            FailureKind::Limit => Some(ProviderErrorKind::QuotaExceeded),
            FailureKind::Rejected => Some(ProviderErrorKind::RequestRejected),
            FailureKind::SignIn | FailureKind::Command | FailureKind::Failed => None,
        }
    }
}

/// Whether `payload`, a `prompt_complete`, ends a command that only gave a hint.
pub(crate) fn is_hint(payload: &Value) -> bool {
    Failure::of_record(payload.get("error")).is_some_and(|f| f.kind == FailureKind::Command)
}

/// The tokens one turn used. No count holds another: `total` is their sum.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TurnUsage {
    pub input: u64,
    pub output: u64,
    #[serde(skip_serializing_if = "is_zero")]
    pub reasoning: u64,
    #[serde(skip_serializing_if = "is_zero")]
    pub cache_read: u64,
    #[serde(skip_serializing_if = "is_zero")]
    pub cache_write: u64,
    pub total: u64,
}

fn is_zero(count: &u64) -> bool {
    *count == 0
}

fn count(value: &Value, key: &str) -> Option<u64> {
    let value = value.get(key)?;
    value
        .as_u64()
        .or_else(|| value.as_f64().filter(|n| *n >= 0.0).map(|n| n as u64))
}

impl TurnUsage {
    /// The `usage` of OpenCode's `session/prompt` result.
    pub(crate) fn of_response(response: &Value) -> Option<Self> {
        let usage = response.get("usage")?;
        let read = |key| count(usage, key).unwrap_or(0);
        let mut turn = Self {
            input: read("inputTokens"),
            output: read("outputTokens"),
            reasoning: read("thoughtTokens"),
            cache_read: read("cachedReadTokens"),
            cache_write: read("cachedWriteTokens"),
            total: read("totalTokens"),
        };
        if turn.total == 0 {
            turn.total = [
                turn.input,
                turn.output,
                turn.reasoning,
                turn.cache_read,
                turn.cache_write,
            ]
            .into_iter()
            .fold(0, u64::saturating_add);
        }
        (turn.total > 0).then_some(turn)
    }

    /// The counts in a `prompt_complete`.
    pub(crate) fn of_event(payload: &Value) -> Option<Self> {
        Self::deserialize(payload.get(USAGE_KEY)?)
            .ok()
            .filter(|usage| usage.total > 0)
    }

    pub(crate) fn plus(self, other: Self) -> Self {
        Self {
            input: self.input.saturating_add(other.input),
            output: self.output.saturating_add(other.output),
            reasoning: self.reasoning.saturating_add(other.reasoning),
            cache_read: self.cache_read.saturating_add(other.cache_read),
            cache_write: self.cache_write.saturating_add(other.cache_write),
            total: self.total.saturating_add(other.total),
        }
    }
}

#[cfg(test)]
#[path = "opencode_turn_tests.rs"]
mod tests;
