//! The four ACP time limits a client can set while the host runs, and what is
//! in force now.
//!
//! The desktop pushes them through `acp_set_*_timeout` and a `troupe-server`
//! client through `POST /host/acp-time-limits`; both land in the same
//! in-process overrides ([`set_time_limit`]). The client keeps the saved choice
//! in the shared app settings record and sends it again after it loads, so a
//! restarted host picks the choice up when its first client connects.
//!
//! Precedence, for every limit: the operator environment variable
//! (`TROUPE_ACP_*`, or the older `TERMUL_ACP_*`) wins, then the saved choice,
//! then the default. A limit the environment sets cannot be changed from a
//! client: the choice is stored but [`TimeLimitStatus::source`] stays `env`.

use super::timeouts::{
    session_new_timeout_override, session_reopen_timeout_override, turn_idle_timeout_override,
    turn_timeout_override,
};
use super::{
    resolved_turn_timeout, session_new_timeout, session_reopen_timeout, set_session_new_timeout_override,
    set_session_reopen_timeout_override, set_turn_idle_timeout_override, set_turn_timeout_override,
    turn_idle_timeout,
};

/// The longest limit a client can set (366 days). A larger value would
/// overflow the deadline clock the turn loop adds it to.
pub const MAX_TIME_LIMIT_SECS: u64 = 366 * 24 * 60 * 60;

/// One of the four limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum TimeLimit {
    /// Longest one answer (hard cap on a turn).
    Turn,
    /// How long an answer may go quiet.
    TurnIdle,
    /// `session/new`: starting a chat.
    SessionNew,
    /// `session/load` / `session/resume`: opening a saved chat.
    SessionReopen,
}

impl TimeLimit {
    /// The suffix of the environment variable that pins this limit.
    fn env_suffix(self) -> &'static str {
        match self {
            TimeLimit::Turn => "ACP_TURN_TIMEOUT_SECS",
            TimeLimit::TurnIdle => "ACP_TURN_IDLE_TIMEOUT_SECS",
            TimeLimit::SessionNew => "ACP_SESSION_NEW_TIMEOUT_SECS",
            TimeLimit::SessionReopen => "ACP_SESSION_REOPEN_TIMEOUT_SECS",
        }
    }

    /// A fixed label for logs.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            TimeLimit::Turn => "turn",
            TimeLimit::TurnIdle => "turn-idle",
            TimeLimit::SessionNew => "session-new",
            TimeLimit::SessionReopen => "session-reopen",
        }
    }

    fn saved(self) -> Option<u64> {
        match self {
            TimeLimit::Turn => turn_timeout_override(),
            TimeLimit::TurnIdle => turn_idle_timeout_override(),
            TimeLimit::SessionNew => session_new_timeout_override(),
            TimeLimit::SessionReopen => session_reopen_timeout_override(),
        }
    }

    fn in_force(self) -> Option<u64> {
        match self {
            TimeLimit::Turn => resolved_turn_timeout().map(|d| d.as_secs()),
            TimeLimit::TurnIdle => turn_idle_timeout().map(|d| d.as_secs()),
            TimeLimit::SessionNew => Some(session_new_timeout().as_secs()),
            TimeLimit::SessionReopen => Some(session_reopen_timeout().as_secs()),
        }
    }

    fn status(self) -> TimeLimitStatus {
        let from_env = crate::brand_env::value(self.env_suffix())
            .and_then(|v| v.parse::<u64>().ok())
            .is_some_and(|secs| secs > 0);
        let source = if from_env {
            "env"
        } else if self.saved().is_some_and(|secs| secs > 0) {
            "setting"
        } else {
            "default"
        };
        TimeLimitStatus {
            secs: self.in_force(),
            source,
        }
    }
}

/// Why a limit was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TimeLimitError {
    /// `0` is not a limit; send `null` to clear.
    Zero,
    /// Longer than [`MAX_TIME_LIMIT_SECS`].
    TooLong,
}

impl TimeLimitError {
    /// A stable machine code.
    #[must_use]
    pub fn code(&self) -> &'static str {
        "INVALID_TIME_LIMIT"
    }
}

impl std::fmt::Display for TimeLimitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TimeLimitError::Zero => f.write_str("a time limit must be greater than 0 seconds"),
            TimeLimitError::TooLong => write!(
                f,
                "a time limit cannot be longer than {MAX_TIME_LIMIT_SECS} seconds"
            ),
        }
    }
}

impl std::error::Error for TimeLimitError {}

/// A limit in force: its length, and who set it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TimeLimitStatus {
    /// Seconds, or `null` for no limit.
    pub secs: Option<u64>,
    /// `env` when an operator environment variable sets it, `setting` when a
    /// client's saved choice does, `default` otherwise.
    pub source: &'static str,
}

/// The four limits in force.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TimeLimitsStatus {
    pub turn: TimeLimitStatus,
    pub turn_idle: TimeLimitStatus,
    pub session_new: TimeLimitStatus,
    pub session_reopen: TimeLimitStatus,
}

/// Store a client's choice for `limit` (`None` clears it). The next turn or
/// session start uses it unless the environment sets that limit.
///
/// # Errors
/// [`TimeLimitError`] for `0` or a value over [`MAX_TIME_LIMIT_SECS`]; nothing
/// is stored then.
pub fn set_time_limit(limit: TimeLimit, secs: Option<u64>) -> Result<(), TimeLimitError> {
    match secs {
        Some(0) => return Err(TimeLimitError::Zero),
        Some(secs) if secs > MAX_TIME_LIMIT_SECS => return Err(TimeLimitError::TooLong),
        _ => {}
    }
    match limit {
        TimeLimit::Turn => set_turn_timeout_override(secs),
        TimeLimit::TurnIdle => set_turn_idle_timeout_override(secs),
        TimeLimit::SessionNew => set_session_new_timeout_override(secs),
        TimeLimit::SessionReopen => set_session_reopen_timeout_override(secs),
    }
    Ok(())
}

/// What the host uses now.
#[must_use]
pub fn time_limits_status() -> TimeLimitsStatus {
    TimeLimitsStatus {
        turn: TimeLimit::Turn.status(),
        turn_idle: TimeLimit::TurnIdle.status(),
        session_new: TimeLimit::SessionNew.status(),
        session_reopen: TimeLimit::SessionReopen.status(),
    }
}
