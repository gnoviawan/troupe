//! The ACP time limits the host uses (`GET`/`POST /host/acp-time-limits`): what the host
//! answers, and the notice for a limit its setup pins. The saved choice stays in the
//! `settings/app` record; this is the host's side of it.
//!
//! A `TROUPE_ACP_*` environment variable on the host wins over the saved choice, so the host
//! reports each limit's `source`: `env` (the environment), `setting` (a client's saved choice)
//! or `default`.

use serde_json::Value;

use super::{Timeout, format_idle_window};

/// Who set a limit on the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Default,
    Setting,
    Env,
}

/// One limit in force. `secs` is `None` for no limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limit {
    pub secs: Option<u64>,
    pub source: Source,
}

/// The four limits in force on the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimeLimits {
    pub turn: Limit,
    pub turn_idle: Limit,
    pub session_new: Limit,
    pub session_reopen: Limit,
}

impl Timeout {
    /// The name `POST /host/acp-time-limits` takes for it.
    #[must_use]
    pub fn limit_name(self) -> &'static str {
        match self {
            Timeout::TurnTimeout => "turn",
            Timeout::TurnIdleTimeout => "turnIdle",
            Timeout::SessionNewTimeout => "sessionNew",
            Timeout::SessionReopenTimeout => "sessionReopen",
        }
    }

    /// The Settings row's label.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Timeout::TurnTimeout => "Longest one answer",
            Timeout::TurnIdleTimeout => "If an answer goes quiet",
            Timeout::SessionNewTimeout => "Start a new chat",
            Timeout::SessionReopenTimeout => "Open a saved chat",
        }
    }
}

fn limit(value: &Value) -> Result<Limit, String> {
    let source = match value.get("source").and_then(Value::as_str) {
        Some("default") => Source::Default,
        Some("setting") => Source::Setting,
        Some("env") => Source::Env,
        other => return Err(format!("time limit source {other:?} is not known")),
    };
    let secs = match value.get("secs") {
        Some(Value::Null) | None => None,
        Some(v) => Some(v.as_u64().ok_or("time limit secs is not a number")?),
    };
    Ok(Limit { secs, source })
}

impl TimeLimits {
    /// The reply's `data`.
    ///
    /// # Errors
    /// The message of the first limit the host sent that this client cannot read.
    pub fn parse(data: &Value) -> Result<Self, String> {
        let get = |key: &str| limit(data.get(key).ok_or_else(|| format!("ACP time limits response had no {key}"))?);
        Ok(Self {
            turn: get("turn")?,
            turn_idle: get("turnIdle")?,
            session_new: get("sessionNew")?,
            session_reopen: get("sessionReopen")?,
        })
    }

    #[must_use]
    pub fn get(&self, timeout: Timeout) -> Limit {
        match timeout {
            Timeout::TurnTimeout => self.turn,
            Timeout::TurnIdleTimeout => self.turn_idle,
            Timeout::SessionNewTimeout => self.session_new,
            Timeout::SessionReopenTimeout => self.session_reopen,
        }
    }

    /// The notice for each limit the host's setup pins, in row order (`ai-agents-section.tsx`).
    #[must_use]
    pub fn pinned_notes(&self) -> Vec<(Timeout, String)> {
        [
            Timeout::TurnIdleTimeout,
            Timeout::TurnTimeout,
            Timeout::SessionNewTimeout,
            Timeout::SessionReopenTimeout,
        ]
        .into_iter()
        .filter_map(|timeout| {
            let limit = self.get(timeout);
            (limit.source == Source::Env).then(|| {
                let words = format_idle_window(limit.secs.unwrap_or(0) as f64);
                (
                    timeout,
                    format!(
                        "{}: using {words} from server setup. This menu applies after a restart without that setup.",
                        timeout.label()
                    ),
                )
            })
        })
        .collect()
    }
}

#[cfg(test)]
#[path = "time_limits_tests.rs"]
mod tests;
