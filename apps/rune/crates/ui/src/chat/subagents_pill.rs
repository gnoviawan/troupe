//! The status rail's Subagents segment (`ChatStatusChips`' `SubagentsChip`,
//! `use-current-turn-subagents.ts`): the current turn's subagents plus the background ones still
//! running from older turns, as the bot glyph, the count and a spinner while one runs (a red dot
//! once one failed). Its popover lists them under a count summary; a row opens the subagent's
//! panel, and on the phone each row has a Stop that asks first (`SubagentRowStop`).

use std::rc::Rc;

use rune::{El, col, el, icon, row, text};
use serde_json::Value;
use theme::Tokens;
use theme::icons as i;

use super::Lenses;
use super::subagents::{ParentTurn, Status, can_stop, count_summary, row_view, status, subagent_id, title, tool_id};
use crate::overlay::dialog::{ConfirmDialog, ConfirmVariant};
use crate::overlay::{Placement, Popover};
use crate::type_::{TEXT_SM_SEMIBOLD, TEXT_TOUCH, TEXT_TOUCH_SEMIBOLD, TEXT_XS, TEXT_XS_MEDIUM};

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
    messages
        .iter()
        .rev()
        // A steered message joined the running turn: not a boundary.
        .find(|m| model::acp::queries::opens_turn(m))
        .map(|m| Boundary { seq: m.seq, timestamp: Some(m.timestamp) })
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

/// One row of the pill: the dispatch, where its turn stands and its status.
#[derive(Clone, Copy, Debug)]
pub struct PillRow<'a> {
    pub tool: &'a Object,
    pub parent: ParentTurn,
    pub status: Status,
}

/// What the Subagents segment shows (`useCurrentTurnSubagents`).
#[derive(Clone, Debug, Default)]
pub struct Pill<'a> {
    /// The current turn's subagents, then older-turn ones still running in the background.
    pub rows: Vec<PillRow<'a>>,
    /// Background subagents still running, from any turn.
    pub background_running: usize,
    /// The chat's turn runs (`activeTurn`).
    pub turn_active: bool,
}

/// The pill of `session_id`: subagents dispatched since the last user message, then the
/// background ones of older turns that still run (`withRunningBackground`). Each row's turn is
/// `Superseded` before the boundary, else `Active` while the chat's turn runs and `Ended` after
/// (`subagentParentTurn`).
/// `subagentParentTurn` for one tool call, as the pill judges its rows: `Superseded` before
/// the last user message, else `Active` while the chat's turn runs and `Ended` after.
pub fn parent_turn_of(state: &model::acp::State, session_id: &str, tool: &Object) -> ParentTurn {
    let messages = state.messages.get(session_id).map_or(&[][..], Vec::as_slice);
    let latest = last_user_boundary(messages).is_none_or(|b| after(tool, b));
    match (latest, super::turn_active(state, session_id)) {
        (false, _) => ParentTurn::Superseded,
        (true, true) => ParentTurn::Active,
        (true, false) => ParentTurn::Ended,
    }
}

pub fn pill<'a>(state: &'a model::acp::State, session_id: &str) -> Pill<'a> {
    let messages = state.messages.get(session_id).map_or(&[][..], Vec::as_slice);
    let tools = state.tool_calls.get(session_id).map_or(&[][..], Vec::as_slice);
    let turn_active = super::turn_active(state, session_id);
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
            PillRow { tool, parent, status: status(tool, parent, agent_live) }
        })
        .collect();
    Pill { rows, background_running: background.len(), turn_active }
}

impl Pill<'_> {
    pub fn statuses(&self) -> Vec<Status> {
        self.rows.iter().map(|r| r.status).collect()
    }

    /// "1 working, 2 done" (`subagentCountSummary`).
    pub fn summary(&self) -> String {
        count_summary(&self.statuses())
    }

    /// Background subagents the chat waits on after its turn ended (`useBackgroundWait`).
    pub fn waiting(&self) -> usize {
        if self.turn_active { 0 } else { self.background_running }
    }

    /// "Waiting on 2 background subagents", while the chat waits on any.
    pub fn waiting_label(&self) -> Option<String> {
        let n = self.waiting();
        (n > 0).then(|| format!("Waiting on {n} background subagent{}", if n == 1 { "" } else { "s" }))
    }

    /// The segment's accessible name: "Subagents: 1 working; waiting on 1 background subagent".
    pub fn label(&self) -> String {
        let mut parts = vec![self.summary()];
        parts.extend(self.waiting_label().map(|w| w.to_lowercase()));
        parts.retain(|p| !p.is_empty());
        format!("Subagents: {}", parts.join("; "))
    }

    /// Whether the row whose record is `id` is still in the pill and can be stopped
    /// (`useStopSubagent`'s `canStop`): a Stop confirm for any other is stale.
    pub fn stoppable(&self, id: &str) -> bool {
        self.rows.iter().any(|r| can_stop(r.tool, r.status) && subagent_id(r.tool).as_deref() == Some(id))
    }

    /// `subagentMark`: a spinner while one runs, else a failed dot once one failed.
    pub fn mark(&self) -> Option<Mark> {
        let statuses = self.statuses();
        if statuses.contains(&Status::Running) {
            Some(Mark::Spinner)
        } else if statuses.contains(&Status::Failed) {
            Some(Mark::Failed)
        } else {
            None
        }
    }
}

/// The segment's mark (`StatusMarkKind`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Spinner,
    Failed,
}

/// What the rail's live region says (`liveStatus`): the subagents' summary, or the waiting
/// label while the chat waits on background ones, then the running background commands.
pub fn live_status(pill: &Pill<'_>, commands_running: usize) -> String {
    let mut parts = Vec::new();
    if !pill.rows.is_empty() {
        parts.push(pill.waiting_label().unwrap_or_else(|| format!("Subagents: {}", pill.summary())));
    }
    if commands_running > 0 {
        let what = if commands_running == 1 { "1 command".to_owned() } else { format!("{commands_running} commands") };
        parts.push(format!("{what} running in the background"));
    }
    parts.join(". ")
}

/// The phone Stop waiting on the user's answer: the chat and the subagent's record id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StopAsk {
    pub session: String,
    pub subagent_id: String,
}

/// What the segment draws and what its controls do.
pub struct Spec<'a> {
    pub key: String,
    pub session: &'a str,
    pub pill: &'a Pill<'a>,
    pub open: bool,
    pub phone: bool,
    /// The Stop asking in this chat, if any.
    pub asking: Option<&'a StopAsk>,
}

/// The callbacks: open or close the popover, and ask (or stop asking) before a stop.
pub struct Actions<S> {
    pub open: OnOpen<S>,
    pub ask: OnAsk<S>,
}

/// Opens (true) or closes the popover.
pub type OnOpen<S> = Rc<dyn Fn(&mut S, bool)>;
/// Asks before a stop (`Some`), or stops asking.
pub type OnAsk<S> = Rc<dyn Fn(&mut S, Option<StopAsk>)>;

/// `SubagentRowStop`: the phone list's 44-point square beside a row, which asks first.
fn row_stop<S: 'static>(t: &'static Tokens, state: &S, spec: &Spec<'_>, r: &PillRow<'_>, lenses: Lenses<S>, actions: &Actions<S>) -> Option<El> {
    let c = &t.colors;
    let id = subagent_id(r.tool).filter(|id| !id.is_empty() && can_stop(r.tool, r.status))?;
    let stopping = (lenses.reader)(state).is_stopping(&id);
    let ask = actions.ask.clone();
    let session = spec.session.to_owned();
    let mut button = row()
        .key(format!("{}-stop-{}", spec.key, tool_id(r.tool)))
        .role("button")
        .label(format!("Stop {}", title(r.tool)))
        .size(44.0, 44.0)
        .center()
        .radius(12.0)
        .border(1.0, c.border)
        .child(el().size(10.0, 10.0).radius(2.0).fill(c.muted_foreground).a11y_hidden());
    if stopping {
        button = button.opacity(0.5).disabled(true);
    } else {
        button = button
            .hover(c.foreground.alpha(0.06))
            .focusable(true)
            .on_press(move |s: &mut S| ask(s, Some(StopAsk { session: session.clone(), subagent_id: id.clone() })));
    }
    Some(button)
}

/// The Subagents segment and its popover; the popover's layer elements, and the phone Stop's
/// confirm, go into `layer`.
pub fn segment<S: 'static>(t: &'static Tokens, state: &S, spec: Spec<'_>, lenses: Lenses<S>, actions: Actions<S>, layer: &mut Vec<El>) -> El {
    let c = &t.colors;
    let font = if spec.phone { TEXT_TOUCH } else { TEXT_XS };
    let open = spec.open;
    let toggle = actions.open.clone();
    let mut chip = row()
        .key(format!("{}-segment", spec.key))
        .role("button")
        .label(spec.pill.label())
        .w_full()
        .h(if spec.phone { 44.0 } else { 28.0 })
        .gap(4.0)
        .px(4.0)
        .center()
        .radius(14.0)
        .hover(c.rail_segment_hover)
        .focusable(true)
        .child(icon(&i::BOT, 14.0).color(if open { c.foreground } else { c.muted_foreground }).a11y_hidden())
        .child(text(format!("{}", spec.pill.rows.len())).font(TEXT_XS_MEDIUM).color(c.foreground))
        .on_press(move |s: &mut S| toggle(s, !open));
    match spec.pill.mark() {
        Some(Mark::Spinner) => chip = chip.child(icon(&i::LOADER_CIRCLE, 10.0).color(c.muted_foreground).a11y_hidden()),
        Some(Mark::Failed) => chip = chip.child(el().size(6.0, 6.0).radius(3.0).fill(c.destructive).a11y_hidden()),
        None => {}
    }
    if open {
        chip = chip.fill(c.rail_segment_active);
    }
    let now = super::subagents::now_ms();
    let mut list = col().key(format!("{}-list", spec.key)).w_full().max_h(if spec.phone { 360.0 } else { 288.0 }).scroll(rune::ScrollSpec { stick_bottom: false });
    // The pill's rows step among every subagent it lists (`ChatStatusChips`'s `subagentIds`).
    let siblings: Rc<[String]> = spec.pill.rows.iter().map(|r| tool_id(r.tool)).collect();
    for r in &spec.pill.rows {
        let close = actions.open.clone();
        let before: super::subagents::BeforeOpen<S> = Rc::new(move |s: &mut S| close(s, false));
        let opens = super::subagents::Opens { siblings: siblings.clone(), before: Some(before), popover: true };
        let row_el = row_view(t, state, spec.session, r.tool, r.status, lenses, now, opens);
        let mut item = row().key(format!("{}-item-{}", spec.key, tool_id(r.tool))).w_full().min_w(0.0).gap(4.0).items_center().child(col().grow(1.0).min_w(0.0).child(row_el));
        if spec.phone && let Some(stop) = row_stop(t, state, &spec, r, lenses, &actions) {
            item = item.child(stop);
        }
        list = list.child(item);
    }
    let mut panel = col()
        .w_full()
        .child(text("Subagents").font(if spec.phone { TEXT_TOUCH_SEMIBOLD } else { TEXT_SM_SEMIBOLD }).color(c.foreground).px(10.0).pt(6.0))
        .child(text(spec.pill.summary()).font(font).color(c.muted_foreground).px(10.0).pb(4.0));
    if let Some(note) = spec.pill.waiting_label() {
        panel = panel.child(text(note).font(font).color(c.muted_foreground).wrap().px(10.0).pt(4.0).pb(4.0));
    }
    let panel = panel.child(list);
    let close = actions.open.clone();
    let chip = Popover::new(format!("{}-popover", spec.key), chip)
        .label("Subagents")
        .child(panel)
        .open(open)
        .placement(if spec.phone { Placement::BottomEnd } else { Placement::LeftStart })
        .width(if spec.phone { 340.0 } else { 360.0 })
        .padding(8.0)
        .on_close(move |s: &mut S| close(s, false))
        .build(t, layer);
    if let Some(asking) = spec.asking.filter(|a| a.session == spec.session && spec.pill.stoppable(&a.subagent_id)) {
        let (cancel, confirm) = (actions.ask.clone(), actions.ask.clone());
        let ask = asking.clone();
        ConfirmDialog::new(format!("{}-stop-confirm", spec.key), "Stop agent?", "Its work so far is kept.")
            .variant(ConfirmVariant::Danger)
            .confirm_label("Stop")
            .open(true)
            .on_cancel(move |s: &mut S| cancel(s, None))
            .on_confirm(move |s: &mut S| {
                confirm(s, None);
                (lenses.stop_subagent)(s, ask.session.clone(), ask.subagent_id.clone());
            })
            .build(t, layer);
    }
    chip
}

#[cfg(test)]
#[path = "subagents_pill_tests.rs"]
mod tests;
