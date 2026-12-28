//! The commands a chat's agent left running (`background-commands.ts`): the held list the agents
//! tray draws as its Background rows (`agents_tray_view.rs`), and the elapsed time labels it
//! and the tool cards share.

use serde_json::Value;

use super::subagents::one_line;

/// One command (`BackgroundCommand`).
#[derive(Clone, Debug, PartialEq)]
pub struct Command {
    pub tool_call_id: String,
    pub title: String,
    pub command: Option<String>,
    pub running: bool,
    pub started_ms: f64,
    pub ended_ms: Option<f64>,
}

impl Command {
    /// The command line as a row shows it.
    #[must_use]
    pub fn line(&self) -> Option<String> {
        self.command.as_deref().map(one_line)
    }

    /// The row's title: the command's own, else its command line.
    #[must_use]
    pub fn name(&self) -> String {
        if self.title.is_empty() { self.line().unwrap_or_else(|| "Command".to_owned()) } else { one_line(&self.title) }
    }
}

/// `sessionBackgroundCommands`: the held list, when it is the agent's the chat runs on now and
/// the chat is neither closed nor crashed (its process is gone, and the commands with it).
#[must_use]
pub fn commands(session: &model::acp::types::Session) -> Vec<Command> {
    use model::acp::types::SessionStatus;
    if matches!(session.status, SessionStatus::Closed | SessionStatus::Error) {
        return Vec::new();
    }
    let Some(held) = &session.background_commands else { return Vec::new() };
    if held.get("agentId").and_then(Value::as_str) != Some(session.agent_id.as_str()) {
        return Vec::new();
    }
    held.get("commands")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|c| {
            let s = |k: &str| c.get(k).and_then(Value::as_str).map(str::to_owned);
            let running = s("state").as_deref() == Some("running");
            Some(Command {
                tool_call_id: s("toolCallId")?,
                title: s("title").unwrap_or_default(),
                command: s("command").filter(|c| !c.is_empty()),
                running,
                started_ms: c.get("startedAtMs").and_then(Value::as_f64).unwrap_or(0.0),
                ended_ms: if running { None } else { c.get("endedAtMs").and_then(Value::as_f64) },
            })
        })
        .collect()
}

/// The whole seconds `elapsed` reads at `ms`: negative and non-finite read as zero.
fn elapsed_seconds(ms: f64) -> u64 {
    if ms.is_finite() && ms > 0.0 { (ms / 1000.0).floor() as u64 } else { 0 }
}

/// What `elapsed(ms)` shows, as the seconds its label stands for (whole seconds under an hour,
/// whole minutes after, as `1h 05m` drops the seconds), and the milliseconds until that label
/// next changes. Two values are equal exactly when their labels are.
#[must_use]
pub fn elapsed_step(ms: f64) -> (u64, f64) {
    let total = elapsed_seconds(ms);
    let ms = if ms.is_finite() { ms.max(0.0) } else { 0.0 };
    if total >= 3600 {
        (total - total % 60, 60_000.0 - ms % 60_000.0)
    } else {
        (total, 1000.0 - ms % 1000.0)
    }
}

/// `formatSubagentElapsed`: `42s`, `3m 07s`, `1h 05m`.
#[must_use]
pub fn elapsed(ms: f64) -> String {
    let total = elapsed_seconds(ms);
    let (hours, minutes, seconds) = (total / 3600, (total % 3600) / 60, total % 60);
    if hours > 0 {
        format!("{hours}h {minutes:02}m")
    } else if minutes > 0 {
        format!("{minutes}m {seconds:02}s")
    } else {
        format!("{seconds}s")
    }
}

#[cfg(test)]
#[path = "background_tests.rs"]
mod tests;
