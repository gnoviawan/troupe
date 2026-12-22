//! What the agents tray shows (`use-agents-tray.ts`, `use-current-turn-subagents.ts`,
//! `ChatStatusChips`' old Subagents and Background segments): every subagent and every background
//! command of a chat, in one tray above the composer. The tray replaces the status rail and the
//! inline subagent cards, so this module only selects and words the rows (a past turn's subagents,
//! which it no longer lists, fold into that turn: `past_agents.rs`); `agents_tray_view.rs`
//! draws them (desktop) and `agents_tray_sheet.rs` draws the phone sheet.
//!
//! - Subagents: the current turn's, then the background ones of older turns that still run.
//! - Commands: what the agent left running, plus the ended ones until the next prompt turn
//!   starts (the host drops them then).
//! - Hidden when both lists are empty.
//! - A subagent another subagent started sits under it, one level in (`nest`): parents keep the
//!   order above and so do the children of one parent.

use serde_json::Value;

use super::background::Command;
use super::subagents::{ParentTurn, Status, can_stop, count_parts, duration_ms, parent_id, status, subagent_id, tool_id};

type Object = model::acp::types::Object;

/// The latest user message as a turn boundary (`lastUserBoundary`): its `seq` and timestamp.
/// A subagent's wake prompt to its parent (`_meta["troupe.dev/subagentUpdate"]` on a block) is
/// not a user turn.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Boundary {
    seq: Option<f64>,
    timestamp: Option<f64>,
}

fn last_user_boundary(messages: &[model::acp::types::ChatMessage]) -> Option<Boundary> {
    // A steered message joined the running turn: not a boundary.
    messages.iter().rev().find(|m| model::acp::queries::opens_turn(m)).map(|m| Boundary { seq: m.seq, timestamp: Some(m.timestamp) })
}

/// `isAfterBoundary`: by `seq`, else by timestamp; an unstamped boundary hides nothing, and a
/// call that still cannot be compared is old history.
fn after(tool: &Object, boundary: Boundary) -> bool {
    let num = |k: &str| tool.get(k).and_then(Value::as_f64);
    if let (Some(call), Some(b)) = (num("seq"), boundary.seq) {
        return call > b;
    }
    if let (Some(call), Some(b)) = (num("timestamp"), boundary.timestamp) {
        return call > b;
    }
    boundary.seq.is_none() && boundary.timestamp.is_none()
}

fn record(tool: &Object) -> Option<&Value> {
    tool.get("subagent").filter(|v| !v.is_null())
}

fn restored(tool: &Object) -> bool {
    tool.get("restoredSummary").is_some_and(|v| v.as_bool().unwrap_or(!v.is_null()))
}

/// One subagent row of the tray: the dispatch, where its turn stands and its status.
#[derive(Clone, Copy, Debug)]
pub struct TrayRow<'a> {
    pub tool: &'a Object,
    pub parent: ParentTurn,
    pub status: Status,
    pub nest: Nest<'a>,
}

/// How many levels a row can sit in: a chat's own subagent and three below it, the host's limit.
/// A deeper one stays on the last level, so its words keep their room.
pub const MAX_INDENT: usize = 3;

/// A row's place under the subagent that started it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Nest<'a> {
    /// Levels in from the chat's own subagents, at most [`MAX_INDENT`].
    pub depth: usize,
    /// The dispatch that started this one, when it is a row too.
    pub under: Option<&'a Object>,
    /// How many of the tray's rows this one started itself.
    pub children: usize,
    /// Per level, whether its guide line runs on to a row further down.
    pub runs_on: [bool; MAX_INDENT],
}

/// What the tray shows for one chat (`AgentsTrayData`).
#[derive(Clone, Debug, Default)]
pub struct Tray<'a> {
    /// The current turn's subagents, then older-turn ones still running in the background.
    pub rows: Vec<TrayRow<'a>>,
    /// The background commands the agent left running, and the ended ones.
    pub commands: Vec<Command>,
    /// Background subagents still running, from any turn.
    pub background_running: usize,
    /// The chat's turn runs (`activeTurn`).
    pub turn_active: bool,
}

/// `subagentParentTurn` for one tool call, as the tray judges its rows: `Superseded` before the
/// last user message, else `Active` while the chat's turn runs and `Ended` after.
pub fn parent_turn_of(state: &model::acp::State, session_id: &str, tool: &Object) -> ParentTurn {
    let messages = state.messages.get(session_id).map_or(&[][..], Vec::as_slice);
    let latest = last_user_boundary(messages).is_none_or(|b| after(tool, b));
    match (latest, super::turn_active(state, session_id)) {
        (false, _) => ParentTurn::Superseded,
        (true, true) => ParentTurn::Active,
        (true, false) => ParentTurn::Ended,
    }
}

/// The tray of `session_id`: subagents dispatched since the last user message, then the
/// background ones of older turns that still run (`withRunningBackground`), then the commands.
/// Each row's turn is `Superseded` before the boundary, else `Active` while the chat's turn runs
/// and `Ended` after (`subagentParentTurn`).
pub fn tray<'a>(state: &'a model::acp::State, session_id: &str) -> Tray<'a> {
    let messages = state.messages.get(session_id).map_or(&[][..], Vec::as_slice);
    let tools = state.tool_calls.get(session_id).map_or(&[][..], Vec::as_slice);
    let turn_active = super::turn_active(state, session_id);
    // Nothing runs once the chat's agent is gone.
    let agent_live = state.session_agent_live(session_id);
    let boundary = last_user_boundary(messages);
    let latest = |tool: &Object| boundary.is_none_or(|b| after(tool, b));
    let parent = |tool: &Object| match (latest(tool), turn_active) {
        (false, _) => ParentTurn::Superseded,
        (true, true) => ParentTurn::Active,
        (true, false) => ParentTurn::Ended,
    };
    let current: Vec<&Object> = tools.iter().filter(|t| !restored(t) && record(t).is_some() && latest(t)).collect();
    // `runningBackgroundSubagents`: a background launch, or one its source reports live, that
    // has not ended; judged against the latest turn as ended, never active.
    let background: Vec<&Object> = tools
        .iter()
        .filter(|t| {
            let Some(rec) = record(t) else { return false };
            let active = matches!(rec.get("activity").and_then(Value::as_str), Some("running" | "requires_action"));
            let live = rec.pointer("/caps/liveProgress").and_then(Value::as_bool).unwrap_or(false);
            let launch = rec.get("background").and_then(Value::as_bool).unwrap_or(false) || (live && active);
            launch && !restored(t) && status(t, if latest(t) { ParentTurn::Ended } else { ParentTurn::Superseded }, agent_live) == Status::Running
        })
        .collect();
    let ids: Vec<String> = current.iter().map(|t| tool_id(t)).collect();
    let earlier = background.iter().copied().filter(|t| !ids.contains(&tool_id(t)));
    let rows = current
        .iter()
        .copied()
        .chain(earlier)
        .map(|tool| {
            let parent = parent(tool);
            TrayRow { tool, parent, status: status(tool, parent, agent_live), nest: Nest::default() }
        })
        .collect();
    let rows = nest(rows);
    let commands = state.sessions.get(session_id).map(super::background::commands).unwrap_or_default();
    Tray { rows, commands, background_running: background.len(), turn_active }
}

/// Puts each row under the row whose dispatch started it (`parentToolCallId`), depth first, with
/// every list of siblings in the order it came in. A row whose parent is no row (trimmed, or
/// settled in an older turn) is flat, and so is one whose parents never reach a top row.
pub(super) fn nest(rows: Vec<TrayRow<'_>>) -> Vec<TrayRow<'_>> {
    let ids: std::collections::HashMap<String, usize> = rows.iter().enumerate().rev().map(|(n, r)| (tool_id(r.tool), n)).collect();
    let up: Vec<Option<usize>> = rows.iter().map(|r| parent_id(r.tool).and_then(|id| ids.get(id)).copied()).collect();
    let reaches_top = |row: usize| std::iter::successors(Some(row), |n| up[*n]).take(rows.len() + 1).count() <= rows.len();
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); rows.len()];
    let mut tops: Vec<usize> = Vec::new();
    for (row, parent) in up.iter().enumerate() {
        match *parent {
            Some(parent) if reaches_top(row) => children[parent].push(row),
            _ => tops.push(row),
        }
    }
    let mut out: Vec<TrayRow<'_>> = Vec::with_capacity(rows.len());
    let mut next: Vec<(usize, usize, Option<usize>)> = tops.into_iter().rev().map(|n| (n, 0, None)).collect();
    while let Some((n, depth, under)) = next.pop() {
        let nest = Nest { depth, under: under.map(|p| rows[p].tool), children: children[n].len(), ..Nest::default() };
        out.push(TrayRow { nest, ..rows[n] });
        next.extend(children[n].iter().rev().map(|child| (*child, (depth + 1).min(MAX_INDENT), Some(n))));
    }
    // From the last row up: a level's line runs on while a row of that level follows before the
    // tree steps out past it.
    let mut open = [false; MAX_INDENT];
    for row in out.iter_mut().rev() {
        let depth = row.nest.depth;
        row.nest.runs_on[..depth].copy_from_slice(&open[..depth]);
        open[depth..].fill(false);
        if depth > 0 {
            open[depth - 1] = true;
        }
    }
    out
}

fn plural(count: usize, noun: &str) -> String {
    format!("{count} {noun}{}", if count == 1 { "" } else { "s" })
}

impl Tray<'_> {
    /// Neither a subagent nor a command: the tray is not drawn.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty() && self.commands.is_empty()
    }

    pub fn statuses(&self) -> Vec<Status> {
        self.rows.iter().map(|r| r.status).collect()
    }

    /// Commands still running.
    #[must_use]
    pub fn commands_running(&self) -> usize {
        self.commands.iter().filter(|c| c.running).count()
    }

    /// A subagent or a command still runs (`anyRunning`): the spinner shows.
    #[must_use]
    pub fn any_running(&self) -> bool {
        self.rows.iter().any(|r| r.status == Status::Running) || self.commands_running() > 0
    }

    /// The tray has rows and none of them runs (`allSettled`): the avatars dim.
    #[must_use]
    pub fn all_settled(&self) -> bool {
        !self.is_empty() && !self.any_running()
    }

    /// The header's count words (`agentsTraySummary`), dot separated: subagents alone "3 working
    /// · 1 done · 1 failed"; with commands the first subagent count names its noun ("3 agents
    /// working · 2 commands running"); commands alone "2 commands running". Empty when the tray
    /// has no rows.
    #[must_use]
    pub fn summary(&self) -> String {
        let has_commands = !self.commands.is_empty();
        let running = self.commands_running();
        let ended = self.commands.len() - running;
        let mut parts: Vec<String> = Vec::new();
        for (status, count) in count_parts(&self.statuses()) {
            let word = status.count_word();
            parts.push(if has_commands && parts.is_empty() { format!("{} {word}", plural(count, "agent")) } else { format!("{count} {word}") });
        }
        if running > 0 {
            parts.push(format!("{} running", plural(running, "command")));
        }
        // Ended commands are not counted while others still run.
        if ended > 0 && running == 0 {
            parts.push(format!("{} ended", plural(ended, "command")));
        }
        parts.join(" · ")
    }

    /// Background subagents the chat waits on after its turn ended (`useBackgroundWait`).
    #[must_use]
    pub fn waiting(&self) -> usize {
        if self.turn_active { 0 } else { self.background_running }
    }

    /// "Waiting on 2 background subagents", while the chat waits on any.
    #[must_use]
    pub fn waiting_label(&self) -> Option<String> {
        let n = self.waiting();
        (n > 0).then(|| format!("Waiting on {}", plural(n, "background subagent")))
    }

    /// What the live region says (`liveText`, from `liveStatus`): the subagents' counts, or the
    /// waiting label while the chat waits on background ones, then the running commands.
    #[must_use]
    pub fn live_status(&self) -> String {
        let mut parts = Vec::new();
        if !self.rows.is_empty() {
            let counts = count_parts(&self.statuses()).into_iter().map(|(status, n)| format!("{n} {}", status.count_word())).collect::<Vec<_>>().join(", ");
            parts.push(self.waiting_label().unwrap_or_else(|| format!("Subagents: {counts}")));
        }
        let running = self.commands_running();
        if running > 0 {
            let what = if running == 1 { "1 command".to_owned() } else { format!("{running} commands") };
            parts.push(format!("{what} running in the background"));
        }
        parts.join(". ")
    }

    /// Whether the row whose record is `id` is still in the tray and can be stopped
    /// (`useStopSubagent`'s `canStop`): a Stop confirm for any other is stale.
    #[must_use]
    pub fn stoppable(&self, id: &str) -> bool {
        self.rows.iter().any(|r| can_stop(r.tool, r.status) && subagent_id(r.tool).as_deref() == Some(id))
    }
}

/// What the session's ticking timers show at `now` (epoch ms): each running subagent row's
/// elapsed label while its tray shows (`rows_shown`: expanded, or the phone sheet open), and each
/// running background command's, which also ticks its tool card, as the seconds (or minutes
/// after an hour) the label stands for (`background::elapsed_step`); and the milliseconds until
/// the next label changes. Settled rows show a fixed total, so they add nothing, even in a turn
/// that still runs. Nothing running, nothing ticks.
pub fn clock(state: &model::acp::State, session_id: &str, now: f64, rows_shown: bool) -> (Vec<u64>, Option<f64>) {
    let tray = tray(state, session_id);
    let mut ticking: Vec<f64> = Vec::new();
    if rows_shown {
        ticking.extend(tray.rows.iter().filter(|r| r.status == Status::Running).filter_map(|r| duration_ms(r.tool, r.status, now)));
    }
    ticking.extend(tray.commands.iter().filter(|c| c.running && c.started_ms > 0.0).map(|c| now - c.started_ms));
    let (mut shown, mut next): (Vec<u64>, Option<f64>) = (Vec::new(), None);
    for ms in ticking {
        let (label, due) = super::background::elapsed_step(ms);
        shown.push(label);
        next = Some(next.map_or(due, |n: f64| n.min(due)));
    }
    (shown, next)
}

/// The phone Stop waiting on the user's answer: the chat and the subagent's record id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StopAsk {
    pub session: String,
    pub subagent_id: String,
}
