//! The agent-facing outcomes and refusals of the engine's operations
//! (`start`, `wait`, `stop`, `send`, `message_parent`). Split from `run.rs`
//! to keep it under the file-size rule; `run` re-exports them.

use super::run::{RunId, RunState, RunSummary};

/// A start the engine refused, or could not deliver.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartError {
    Disabled,
    /// `allowed`: the profile ids a start may name, for the error text.
    UnknownAgent {
        agent: String,
        allowed: Vec<String>,
    },
    AgentNotAllowed(String),
    Capacity {
        max: u32,
    },
    Depth {
        max: u8,
    },
    /// Names the field, never the value.
    InvalidInput(&'static str),
    WorkspaceUnavailable(String),
    SpawnFailed(String),
    /// The subagent that asked was told to stop.
    CallerStopped,
}

impl std::fmt::Display for StartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Disabled => f.write_str("subagents are disabled in the settings"),
            Self::UnknownAgent { agent, allowed } if allowed.is_empty() => write!(
                f,
                "unknown agent {agent}; subagent_list_agents lists the agentIds you can start"
            ),
            Self::UnknownAgent { agent, allowed } => write!(
                f,
                "unknown agent {agent}; the agentIds you can start are {}",
                allowed.join(", ")
            ),
            Self::AgentNotAllowed(agent) => write!(f, "agent {agent} is not allowed"),
            Self::Capacity { max } => write!(f, "too many running subagents (max {max})"),
            Self::Depth { max } => write!(f, "the subagent depth limit is {max}"),
            Self::InvalidInput(field) => write!(f, "invalid {field}"),
            Self::WorkspaceUnavailable(error) => f.write_str(error),
            Self::SpawnFailed(error) => write!(f, "could not start the subagent: {error}"),
            Self::CallerStopped => f.write_str("you were stopped, so you can start no subagent"),
        }
    }
}

/// A lookup that named no run of the caller's chat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunLookupError;

/// The outcome of `wait`.
#[derive(Debug)]
pub enum WaitOutcome {
    Settled(Box<RunSummary>),
    /// The budget ended; an outcome, never an error.
    TimedOut {
        state: RunState,
    },
}

/// The outcome of `stop`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopOutcome {
    Sent,
    AlreadyEnded,
}

/// Why `message_parent` was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageParentError {
    /// The calling session is not an orchestrated sub-agent.
    NotASubagent,
    /// A nested sub-agent must report to its own parent run, not the root chat.
    Nested,
}

impl std::fmt::Display for MessageParentError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotASubagent => f.write_str("this session is not an orchestrated sub-agent"),
            Self::Nested => f.write_str("only a depth-1 sub-agent can message its orchestrator"),
        }
    }
}

/// A stop the engine could not deliver.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StopError {
    /// No run of the caller's chat has this id.
    NotFound,
}

impl std::fmt::Display for StopError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound => f.write_str("no such subagent in this chat"),
        }
    }
}

/// What `send` was asked for.
#[derive(Debug, Clone)]
pub struct SendRequest {
    pub(crate) subagent_id: String,
    pub(crate) message: String,
    pub(crate) interrupt: bool,
}

/// The outcome of `subagent_send`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SendOutcome {
    pub(crate) run: RunId,
    pub(crate) state: RunState,
    /// True when queued onto a running subagent; false when an idle run was
    /// resumed and started immediately.
    pub(crate) queued: bool,
}

/// A `subagent_send` the engine refused or could not deliver.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendError {
    /// No run of the caller's chat has this id.
    NotFound,
    /// Names the invalid field, never its value.
    InvalidInput(&'static str),
    Disabled,
    UnknownAgent(String),
    AgentNotAllowed(String),
    Capacity {
        max: u32,
    },
    Busy(&'static str),
    NotResumable(&'static str),
    SessionUnloadable(String),
    SpawnFailed(String),
}

impl std::fmt::Display for SendError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound => f.write_str("no such subagent in this chat"),
            Self::InvalidInput(field) => write!(f, "invalid {field}"),
            Self::Disabled => f.write_str("subagents are disabled in the settings"),
            Self::UnknownAgent(agent) => write!(f, "unknown agent {agent}"),
            Self::AgentNotAllowed(agent) => write!(f, "agent {agent} is not allowed"),
            Self::Capacity { max } => write!(f, "too many running subagents (max {max})"),
            Self::Busy(reason) => f.write_str(reason),
            Self::NotResumable(reason) => f.write_str(reason),
            Self::SessionUnloadable(error) => {
                write!(f, "could not reload the subagent session: {error}")
            }
            Self::SpawnFailed(error) => write!(f, "could not resume the subagent: {error}"),
        }
    }
}
