//! Terminal notifications: a terminal that printed for a long stretch went quiet (an agent in
//! a PTY tab finished, GH-645), and a terminal's process exited. Port of
//! `lib/terminal-idle-notify.ts` and of the decisions in `hooks/use-terminal-idle-notification.ts`
//! and `hooks/use-terminal-exit-notification.ts`.

use std::collections::BTreeMap;

use super::{Notice, Target, clean};

/// `TERMINAL_IDLE_NOTIFY_QUIET_MS`: silence after the last output before a burst counts as
/// finished.
pub const QUIET: f64 = 8.0;

/// `TERMINAL_IDLE_NOTIFY_MIN_BUSY_MS`: the shortest burst (first output to last) that pings,
/// so a quick `ls` does not.
pub const MIN_BUSY: f64 = 20.0;

/// `TerminalIdleNotifyState`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct IdleState {
    pub busy_since: Option<f64>,
    pub last_output_at: Option<f64>,
}

/// `recordTerminalOutput`.
pub fn record_output(state: IdleState, now: f64) -> IdleState {
    match state.busy_since {
        None => IdleState { busy_since: Some(now), last_output_at: Some(now) },
        Some(_) => IdleState { last_output_at: Some(now), ..state },
    }
}

/// `evaluateTerminalIdleNotify`: whether a quiet terminal pings, and its state after.
pub fn evaluate(state: IdleState, now: f64, quiet: f64, min_busy: f64) -> (bool, IdleState) {
    let (Some(busy_since), Some(last_output_at)) = (state.busy_since, state.last_output_at) else {
        return (false, state);
    };
    // The same sum the quiet timer was set with, so a poll at its deadline counts as quiet.
    if now < last_output_at + quiet {
        return (false, state);
    }
    // The span of output, not wall-clock: `now` already includes `quiet`.
    (last_output_at - busy_since >= min_busy, IdleState::default())
}

/// `isViewingTerminal`: the terminal is the active one and the window has focus and shows.
pub fn is_viewing(active_terminal_id: Option<&str>, terminal_id: &str, window_focused: bool, app_hidden: bool) -> bool {
    active_terminal_id == Some(terminal_id) && window_focused && !app_hidden
}

/// The idle trackers and their quiet timers, by terminal id.
#[derive(Clone, Debug, Default)]
pub struct IdleTracker {
    states: BTreeMap<String, IdleState>,
    due: BTreeMap<String, f64>,
}

impl IdleTracker {
    /// Output from terminal `id`. With the setting off its tracker is dropped instead.
    pub fn output(&mut self, id: &str, now: f64, enabled: bool) {
        if !enabled {
            self.clear(id);
            return;
        }
        let state = self.states.get(id).copied().unwrap_or_default();
        self.states.insert(id.to_owned(), record_output(state, now));
        self.due.insert(id.to_owned(), now + QUIET);
    }

    /// Terminal `id` exited or closed.
    pub fn clear(&mut self, id: &str) {
        self.states.remove(id);
        self.due.remove(id);
    }

    /// Fires the quiet timers due by `now`: the terminals whose long burst just ended.
    pub fn take_quiet(&mut self, now: f64) -> Vec<String> {
        let due: Vec<String> = self.due.iter().filter(|(_, at)| **at <= now).map(|(id, _)| id.clone()).collect();
        let mut quiet = Vec::new();
        for id in due {
            self.due.remove(&id);
            let Some(state) = self.states.get(&id).copied() else { continue };
            let (notify, next) = evaluate(state, now, QUIET, MIN_BUSY);
            self.states.insert(id.clone(), next);
            if notify {
                quiet.push(id);
            }
        }
        quiet
    }

    /// The earliest quiet timer, for the app's next wake.
    pub fn next_due(&self) -> Option<f64> {
        self.due.values().copied().reduce(f64::min)
    }
}

/// The idle ping: the project's name (else "Troupe") over "<terminal> — agent finished".
pub fn idle_notice(terminal_id: &str, project_name: Option<&str>, terminal_name: &str) -> Notice {
    Notice {
        title: clean(project_name.unwrap_or("Troupe")),
        body: format!("{} — agent finished", clean(terminal_name)),
        target: Some(Target::Terminal(terminal_id.to_owned())),
        id: None,
    }
}

/// The exit ping: "<terminal> — DONE", or "— Failed (exit N)" for a non-zero code. An exit
/// with no code counts as -1, as the web transport reports it.
pub fn exit_notice(terminal_id: &str, project_name: Option<&str>, terminal_name: &str, exit_code: Option<i32>) -> Notice {
    let name = clean(terminal_name);
    let body = match exit_code.unwrap_or(-1) {
        0 => format!("{name} — DONE"),
        code => format!("{name} — Failed (exit {code})"),
    };
    Notice { title: clean(project_name.unwrap_or("Troupe")), body, target: Some(Target::Terminal(terminal_id.to_owned())), id: None }
}
