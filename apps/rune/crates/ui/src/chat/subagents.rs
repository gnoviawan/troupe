//! Subagents in the transcript (`SubagentGroup`, `SubagentRow`) and the panel a row opens
//! (`SubagentPanel`, docked on the right of a desktop chat), with its Stop
//! (`useStopSubagent`). The host's record rides on the dispatch tool call as `subagent`.

use rune::{El, col, el, icon, row, text};
use serde_json::Value;
use theme::Tokens;
use theme::icons as i;

use super::Lenses;
pub use super::timeline::ParentTurn;
use crate::type_::sans;
use crate::{Button, ButtonSize, ButtonVariant, IconActionButton, IconActionSize};

/// `SubagentStatus`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Running,
    Done,
    Failed,
    Stopped,
}

impl Status {
    /// `SUBAGENT_STATUS_WORD`.
    pub fn word(self) -> &'static str {
        match self {
            Status::Running => "Working",
            Status::Done => "Done",
            Status::Failed => "Failed",
            Status::Stopped => "Stopped",
        }
    }

    fn count_word(self) -> &'static str {
        match self {
            Status::Running => "working",
            Status::Done => "done",
            Status::Failed => "failed",
            Status::Stopped => "stopped",
        }
    }
}

fn record(tool: &model::acp::types::Object) -> Option<&Value> {
    tool.get("subagent").filter(|v| !v.is_null())
}

fn record_str<'a>(tool: &'a model::acp::types::Object, path: &[&str]) -> Option<&'a str> {
    path.iter().try_fold(record(tool)?, |v, k| v.get(*k))?.as_str()
}

/// `isSubagentRunning` then `subagentStatus`, for a dispatch whose parent turn stands at
/// `parent`. A live-progress source runs until it reports its end; a background launch whose
/// call completed runs until a newer user turn starts; any other runs only while its turn does.
pub fn status(tool: &model::acp::types::Object, parent: ParentTurn) -> Status {
    let Some(rec) = record(tool) else { return Status::Stopped };
    let activity = rec.get("activity").and_then(Value::as_str).unwrap_or("unknown");
    let live = rec.pointer("/caps/liveProgress").and_then(Value::as_bool).unwrap_or(false);
    let background = rec.get("background").and_then(Value::as_bool).unwrap_or(false);
    let completed = tool.get("status").and_then(Value::as_str) == Some("completed");
    let running = if live {
        true
    } else if background && completed {
        parent != ParentTurn::Superseded
    } else {
        parent == ParentTurn::Active
    };
    if matches!(activity, "running" | "requires_action") && running {
        return Status::Running;
    }
    match activity {
        "idle" => match rec.pointer("/end/reason").and_then(Value::as_str) {
            Some("completed") => Status::Done,
            Some("failed") => Status::Failed,
            _ => Status::Stopped,
        },
        "running" | "requires_action" if background => Status::Done,
        _ => Status::Stopped,
    }
}

/// One subagent dispatch of a session, with where its turn stands and the activity row (`turn`)
/// that holds it.
pub struct Dispatch<'a> {
    pub tool: &'a model::acp::types::Object,
    pub parent: ParentTurn,
    pub turn: usize,
}

/// The session's subagent dispatches in transcript order (`groupTurnActivity`).
pub fn dispatches<'a>(state: &'a model::acp::State, session_id: &str) -> Vec<Dispatch<'a>> {
    let messages = state.messages.get(session_id).map_or(&[][..], Vec::as_slice);
    let tools = state.tool_calls.get(session_id).map_or(&[][..], Vec::as_slice);
    let switches = state.agent_switches.get(session_id).map_or(&[][..], Vec::as_slice);
    let rows = super::timeline::rows(messages, tools, switches, super::turn_active(state, session_id));
    super::timeline::dispatch_turns(&rows, tools)
        .into_iter()
        .map(|(i, parent, turn)| Dispatch { tool: &tools[i], parent, turn })
        .collect()
}

/// What the session's ticking timers show at `now` (epoch ms): per subagent group with a running
/// member (`SubagentGroup`, split at narration), what each running row's elapsed label reads
/// and, for a group of two or more, its span's (`background::elapsed_step`: seconds under an
/// hour, minutes after); and the milliseconds until the next label changes. Settled rows show a fixed total and a settled group a fixed span, so they
/// add nothing, even in a turn that still runs. A running background command ticks its card
/// and its Background row. Nothing running, nothing ticks.
pub fn clock(state: &model::acp::State, session_id: &str, now: f64) -> (Vec<u64>, Option<f64>) {
    let messages = state.messages.get(session_id).map_or(&[][..], Vec::as_slice);
    let tools = state.tool_calls.get(session_id).map_or(&[][..], Vec::as_slice);
    let switches = state.agent_switches.get(session_id).map_or(&[][..], Vec::as_slice);
    let rows = super::timeline::rows(messages, tools, switches, super::turn_active(state, session_id));
    let mut ticking: Vec<f64> = Vec::new();
    for row in &rows {
        let super::timeline::RowKind::Activity(a) = &row.kind else { continue };
        for slot in super::rows::layout(&a.items, |n| super::rows::is_dispatch(tools, n)) {
            let super::rows::Slot::Group(calls) = slot else { continue };
            let members: Vec<_> = calls.iter().filter_map(|n| tools.get(*n)).map(|tool| (tool, status(tool, a.parent_turn))).collect();
            if !members.iter().any(|(_, st)| *st == Status::Running) {
                continue;
            }
            ticking.extend(members.iter().filter(|(_, st)| *st == Status::Running).filter_map(|(tool, st)| duration_ms(tool, *st, now)));
            if members.len() > 1 {
                ticking.extend(span_ms(&members, now));
            }
        }
    }
    // A running background command's card and Background row tick too (`BackgroundCommandElapsed`);
    // one with no start stamp has no elapsed time to count.
    if let Some(session) = state.sessions.get(session_id) {
        ticking.extend(super::background::commands(session).iter().filter(|c| c.running && c.started_ms > 0.0).map(|c| now - c.started_ms));
    }
    let (mut shown, mut next): (Vec<u64>, Option<f64>) = (Vec::new(), None);
    for ms in ticking {
        let (label, due) = super::background::elapsed_step(ms);
        shown.push(label);
        next = Some(next.map_or(due, |n: f64| n.min(due)));
    }
    (shown, next)
}

/// `subagentTitle`.
pub fn title(tool: &model::acp::types::Object) -> String {
    record_str(tool, &["title"])
        .or_else(|| tool.get("title").and_then(Value::as_str))
        .unwrap_or("Subagent")
        .to_owned()
}

/// The record's id, which `stop_subagent` names.
pub fn subagent_id(tool: &model::acp::types::Object) -> Option<String> {
    record_str(tool, &["id"]).map(str::to_owned)
}

/// The agent offers Troupe a stop for this subagent (`caps.stop === 'session-cancel'`).
pub fn can_stop(tool: &model::acp::types::Object, status: Status) -> bool {
    status == Status::Running && record_str(tool, &["caps", "stop"]) == Some("session-cancel")
}

pub(crate) fn tool_id(tool: &model::acp::types::Object) -> String {
    tool.get("toolCallId").and_then(Value::as_str).unwrap_or_default().to_owned()
}

pub(crate) fn waiting(tool: &model::acp::types::Object, status: Status) -> bool {
    status == Status::Running && record_str(tool, &["activity"]) == Some("requires_action")
}

fn tone(t: &Tokens, status: Status, waiting: bool) -> rune::Color {
    let c = &t.colors;
    if waiting {
        return c.warning;
    }
    match status {
        Status::Done => c.success,
        Status::Failed => c.destructive,
        Status::Running | Status::Stopped => c.muted_foreground,
    }
}

/// `SubagentStatusIcon`: a still loader while it runs (a turning glyph freezes the web
/// client's CPU canvas at the pin), a check when done, a cross otherwise.
fn status_icon(t: &Tokens, status: Status, waiting: bool, size: f32) -> El {
    let glyph: &'static rune::Icon = match status {
        Status::Running => &i::LOADER_CIRCLE,
        Status::Done => &i::CHECK,
        Status::Failed | Status::Stopped => &i::X,
    };
    icon(glyph, size).color(tone(t, status, waiting))
}

/// `SubagentStatusLabel`: the icon and "Working", "Needs input", "Done", "Failed" or
/// "Stopped".
fn status_label(t: &Tokens, status: Status, waiting: bool) -> El {
    let word = if waiting { "Needs input" } else { status.word() };
    row()
        .gap(4.0)
        .items_center()
        .child(status_icon(t, status, waiting, 14.0))
        .child(text(word).font(sans(12.0, 400.0, 16.0)).color(tone(t, status, waiting)))
}

/// The agent's glyph in a 32-point (28 small) circle with the status mark.
fn avatar_frame(t: &Tokens, glyph: El, status: Status, waiting: bool, small: bool) -> El {
    let c = &t.colors;
    let size = if small { 28.0 } else { 32.0 };
    let mark = if status == Status::Running && !waiting {
        row().size(10.0, 10.0).center().radius(5.0).fill(c.card).child(icon(&i::LOADER_CIRCLE, 10.0).color(c.muted_foreground))
    } else {
        el().size(10.0, 10.0).radius(5.0).fill(tone(t, status, waiting)).border(2.0, c.card)
    };
    row()
        .size(size, size)
        .center()
        .radius(size / 2.0)
        .border(1.0, c.border)
        .fill(c.muted)
        .child(glyph)
        .child(mark.pin(None, Some(-2.0), Some(-2.0), None))
        .a11y_hidden()
}

/// Which glyph a subagent's avatar wears (`SubagentAvatar`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Glyph<'a> {
    /// An orchestrated run's own child agent.
    Agent { agent_id: &'a str, config_id: Option<&'a str>, name: Option<&'a str> },
    /// A subagent the chat's own agent runs natively wears the chat agent's icon.
    Chat(&'a str),
    /// Neither resolves: the generic `Bot`.
    Bot,
}

/// The record's child agent, else the chat's agent (`chat_agent`), else `Bot`.
pub fn glyph_of<'a>(tool: &'a model::acp::types::Object, chat_agent: &'a str) -> Glyph<'a> {
    if record(tool).and_then(|r| r.get("agent")).is_some_and(|a| !a.is_null()) {
        return Glyph::Agent {
            agent_id: record_str(tool, &["agent", "agentId"]).unwrap_or_default(),
            config_id: record_str(tool, &["agent", "configId"]),
            name: record_str(tool, &["agent", "name"]),
        };
    }
    if chat_agent.is_empty() { Glyph::Bot } else { Glyph::Chat(chat_agent) }
}

/// `SubagentAvatar`: the dispatch's resolved agent glyph in its status frame.
fn avatar<S>(t: &Tokens, state: &S, session: &str, tool: &model::acp::types::Object, lenses: Lenses<S>, status: Status, small: bool) -> El {
    let waiting = waiting(tool, status);
    let chat_agent = (lenses.acp)(state).sessions.get(session).map_or("", |s| s.agent_id.as_str());
    let glyph = match glyph_of(tool, chat_agent) {
        Glyph::Agent { agent_id, config_id, name } => (lenses.agent_glyph)(state, t, agent_id, config_id, name, 16.0),
        Glyph::Chat(agent_id) => (lenses.agent_glyph)(state, t, agent_id, None, None, 16.0),
        Glyph::Bot => crate::agent_icon::bot(t, 16.0),
    };
    avatar_frame(t, glyph, status, waiting, small)
}

/// The wall clock, in epoch milliseconds, that running subagents' timers read.
pub fn now_ms() -> f64 {
    #[cfg(target_arch = "wasm32")]
    {
        js_sys::Date::now()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_millis() as f64)
    }
}

fn record_num(tool: &model::acp::types::Object, path: &str) -> Option<f64> {
    record(tool)?.pointer(path)?.as_f64()
}

fn background(tool: &model::acp::types::Object) -> bool {
    record(tool).and_then(|r| r.get("background")).and_then(Value::as_bool).unwrap_or(false)
}

/// The host's start stamp, else the call's arrival.
fn started_at(tool: &model::acp::types::Object) -> Option<f64> {
    record_num(tool, "/startedAt").or_else(|| tool.get("timestamp").and_then(Value::as_f64))
}

/// `subagentDurationMs`: live elapsed while running; otherwise the agent's own total, else the
/// host's end stamp. Rune keeps no observed settle time, so a record with neither shows none.
pub fn duration_ms(tool: &model::acp::types::Object, status: Status, now: f64) -> Option<f64> {
    let started = started_at(tool);
    if status == Status::Running {
        return started.map(|s| now - s);
    }
    let total = record_num(tool, "/usage/durationMs");
    if total.is_some() && !background(tool) {
        return total;
    }
    let Some(started) = started else { return total };
    record_num(tool, "/endedAt").map(|end| (end - started).max(0.0)).or(total)
}

/// `SubagentSpanElapsed`: first start to last end across a group.
pub fn span_ms(members: &[(&model::acp::types::Object, Status)], now: f64) -> Option<f64> {
    let mut span: Option<(f64, f64)> = None;
    for (tool, status) in members {
        let (Some(start), Some(ms)) = (started_at(tool), duration_ms(tool, *status, now)) else { continue };
        span = Some(span.map_or((start, start + ms), |(a, b)| (a.min(start), b.max(start + ms))));
    }
    span.map(|(a, b)| b - a)
}

/// `SubagentElapsed`: `42s`, `3m 05s`, `1h 02m` in the muted tabular tone.
fn elapsed_text(t: &Tokens, ms: Option<f64>) -> Option<El> {
    let label = super::background::elapsed(ms?);
    Some(text(label).font(sans(12.0, 400.0, 16.0)).color(t.colors.muted_foreground).single_line().min_w(30.0))
}

/// `subagentType`: the role the agent names, else its stated purpose (`role ?? description`);
/// an empty one draws no chip.
pub fn type_chip(tool: &model::acp::types::Object) -> Option<&str> {
    record_str(tool, &["role"]).or_else(|| record_str(tool, &["description"])).filter(|s| !s.is_empty())
}

/// `subagentWorkspaceChip`: "worktree · troupe/sub/sub-9f2c1a".
pub fn workspace_chip(tool: &model::acp::types::Object) -> Option<String> {
    let ws = record(tool)?.get("workspace").filter(|w| !w.is_null())?;
    let parts: Vec<&str> = ["mode", "branch"].iter().filter_map(|k| ws.get(*k)?.as_str()).filter(|p| !p.is_empty()).collect();
    Some(parts.join(" · "))
}

/// The row's chips: an orchestrated run shows its workspace; an agent-reported record its type
/// and "background".
pub fn chips(tool: &model::acp::types::Object) -> Vec<String> {
    if record(tool).and_then(|r| r.get("agent")).is_some_and(|a| !a.is_null()) {
        return workspace_chip(tool).into_iter().collect();
    }
    let mut out: Vec<String> = type_chip(tool).map(str::to_owned).into_iter().collect();
    if background(tool) {
        out.push("background".to_owned());
    }
    out
}

/// `SubagentTypeChip`: an outline chip that gives way before the title.
fn chip(t: &Tokens, label: String) -> El {
    let c = &t.colors;
    row()
        .shrink()
        .min_w(0.0)
        .max_w(192.0)
        .px(6.0)
        .radius(6.0)
        .border(1.0, c.border)
        .child(text(label).font(sans(crate::type_::MICRO, 400.0, 16.0)).color(c.muted_foreground).single_line().truncate().min_w(0.0))
}

/// `subagentChildCalls`: the tool calls the subagent made, in arrival order.
pub fn child_calls<'a>(tools: &'a [model::acp::types::Object], dispatch_id: &str) -> Vec<&'a model::acp::types::Object> {
    tools.iter().filter(|t| t.get("parentToolCallId").and_then(Value::as_str) == Some(dispatch_id)).collect()
}

fn first_line(s: &str) -> Option<&str> {
    s.lines().map(str::trim).find(|l| !l.is_empty())
}

fn last_line(s: &str) -> Option<&str> {
    s.lines().map(str::trim).rfind(|l| !l.is_empty())
}

/// `lastSubagentMessage`: the subagent's newest message, parent follow-ups excluded.
fn last_message(tool: &model::acp::types::Object) -> Option<&str> {
    let messages = tool.get("subagentMessages")?.as_array()?;
    messages.iter().rev().find_map(|m| {
        let sent = m.get("sender").is_some_and(|s| s.as_str().map_or(!s.is_null(), |s| !s.is_empty()));
        let text = m.get("text").and_then(Value::as_str)?;
        (!sent && !text.trim().is_empty()).then_some(text)
    })
}

/// `subagentResultText`: the call's text result, else its raw output, else the last message a
/// background launch streamed.
fn result_text(tool: &model::acp::types::Object) -> Option<String> {
    let streamed = last_message(tool);
    if background(tool) && record_str(tool, &["source"]) != Some("orchestrated") {
        return streamed.map(str::to_owned);
    }
    let blocks: Vec<&str> = tool
        .get("content")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter(|item| item.get("type").and_then(Value::as_str) == Some("content"))
                .filter_map(|item| item.get("content").filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))?.get("text")?.as_str())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let joined = blocks.join("\n\n");
    if !joined.trim().is_empty() {
        return Some(joined);
    }
    let raw = super::tool_call::readable_output(tool.get("rawOutput"));
    if raw.trim().is_empty() { streamed.map(str::to_owned) } else { Some(raw) }
}

/// `subagentDetail`: the row's one line, who runs it and what it is doing, and whether it
/// reads destructive. While running: the newest tool call (else the newest line of text) and
/// the tool count; settled: the error or the result's first line.
pub fn detail(tool: &model::acp::types::Object, status: Status, children: &[&model::acp::types::Object]) -> Option<(String, bool)> {
    let mut parts: Vec<String> = Vec::new();
    if let Some(name) = record_str(tool, &["agent", "name"]) {
        parts.push(name.to_owned());
        parts.extend(record_str(tool, &["model"]).map(str::to_owned));
    }
    let failed = status == Status::Failed;
    match status {
        Status::Running => {
            let progress = match children.last() {
                Some(latest) => {
                    let d = super::tool_call::describe(latest);
                    Some(format!("{} {}", d.verb, d.primary).trim().to_owned())
                }
                None => last_message(tool).and_then(last_line).map(str::to_owned),
            };
            parts.extend(progress);
            let uses = record_num(tool, "/usage/toolUses").map_or(0, |n| n.max(0.0) as usize);
            let count = children.len().max(uses);
            if count > 0 {
                parts.push(format!("{count} {}", if count == 1 { "tool" } else { "tools" }));
            }
        }
        _ => {
            let error = if failed && record_str(tool, &["activity"]) == Some("idle") {
                record_str(tool, &["end", "error"]).and_then(first_line).map(str::to_owned)
            } else {
                None
            };
            parts.extend(error.or_else(|| result_text(tool).as_deref().and_then(first_line).map(str::to_owned)));
        }
    }
    parts.retain(|p| !p.is_empty());
    (!parts.is_empty()).then(|| (parts.join(" · "), failed))
}

/// `SubagentRow`: avatar, title with its chips over one detail line, status, elapsed time, and
/// the chevron that opens the panel.
fn subagent_row<S: 'static>(t: &'static Tokens, state: &S, session: &str, tool: &model::acp::types::Object, parent: ParentTurn, lenses: Lenses<S>, now: f64) -> El {
    row_view(t, state, session, tool, status(tool, parent), lenses, now, None)
}

/// What a row opening the panel runs first: the status pill closes its popover
/// (`SubagentRow`'s `onOpen`), and its rows take the popover's stronger hover wash.
pub(crate) type BeforeOpen<S> = std::rc::Rc<dyn Fn(&mut S)>;

/// `SubagentRow` at status `st`; `before_open` marks the row as the pill's (`surface="popover"`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn row_view<S: 'static>(
    t: &'static Tokens,
    state: &S,
    session: &str,
    tool: &model::acp::types::Object,
    st: Status,
    lenses: Lenses<S>,
    now: f64,
    before_open: Option<BeforeOpen<S>>,
) -> El {
    let c = &t.colors;
    let wait = waiting(tool, st);
    let name = title(tool);
    let (session_id, id) = (session.to_owned(), tool_id(tool));
    let tools = (lenses.acp)(state).tool_calls.get(session).map(Vec::as_slice).unwrap_or_default();
    let children = child_calls(tools, &id);
    let mut head = row()
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .items_center()
        .child(text(name.clone()).font(sans(14.0, 500.0, 20.0)).color(c.foreground).single_line().truncate().min_w(0.0));
    for label in chips(tool) {
        head = head.child(chip(t, label));
    }
    let mut middle = col().grow(1.0).min_w(0.0).child(head);
    if let Some((line, destructive)) = detail(tool, st, &children) {
        let ink = if destructive { c.destructive } else { c.muted_foreground };
        middle = middle.child(text(line).font(sans(12.0, 400.0, 16.0)).color(ink).single_line().truncate().min_w(0.0));
    }
    let mut out = row()
        .key(format!("subagent-row-{id}"))
        .role("button")
        .label(name)
        .w_full()
        .min_h(44.0)
        .gap(12.0)
        .px(10.0)
        .py(8.0)
        .items_center()
        .radius(8.0)
        .hover(c.foreground.alpha(if before_open.is_some() { 0.06 } else { 0.03 }))
        .focusable(true)
        .child(avatar(t, state, session, tool, lenses, st, false))
        .child(middle)
        .child(status_label(t, st, wait));
    if let Some(time) = elapsed_text(t, duration_ms(tool, st, now)) {
        out = out.child(time.key(format!("subagent-elapsed-{id}")));
    }
    out.child(icon(&i::CHEVRON_RIGHT, 14.0).color(c.muted_foreground))
        .on_press(move |s: &mut S| {
            if let Some(before) = &before_open {
                before(s);
            }
            (lenses.reader_mut)(s).open_subagent(&session_id, &id)
        })
}

/// Avatars a group header shows before its "+N".
const MAX_AVATARS: usize = 3;

/// "1 working, 2 done" (`subagentCountSummary`), or `sep`-joined for the header.
fn count_parts(statuses: &[Status]) -> Vec<(Status, String)> {
    [Status::Running, Status::Done, Status::Failed, Status::Stopped]
        .into_iter()
        .filter_map(|s| {
            let n = statuses.iter().filter(|x| **x == s).count();
            (n > 0).then(|| (s, format!("{n} {}", s.count_word())))
        })
        .collect()
}

/// `subagentCountSummary`.
pub fn count_summary(statuses: &[Status]) -> String {
    count_parts(statuses).into_iter().map(|(_, s)| s).collect::<Vec<_>>().join(", ")
}

/// `SubagentGroup`: one card per launch batch. Several get a header with their avatars (three,
/// then "+N"), the counts and the span they ran; the list stays open while any runs and folds,
/// dimmed, once all settle. `key` is the group's first dispatch.
pub fn group<S: 'static>(t: &'static Tokens, state: &S, session: &str, tools: &[&model::acp::types::Object], parent: ParentTurn, lenses: Lenses<S>) -> El {
    let c = &t.colors;
    let now = now_ms();
    let rows: Vec<El> = tools.iter().map(|tool| subagent_row(t, state, session, tool, parent, lenses, now)).collect();
    let card = col().w_full().gap(2.0).padding(4.0).radius(12.0).border(1.0, c.border).fill(c.card).children(rows);
    if tools.len() < 2 {
        return col().w_full().my(6.0).child(card);
    }
    let statuses: Vec<Status> = tools.iter().map(|tool| status(tool, parent)).collect();
    let live = statuses.contains(&Status::Running);
    // Dispatch ids are per session, and the reader is shared across chats.
    let key = format!("subagent-group-{session}-{}", tools.first().map(|t| tool_id(t)).unwrap_or_default());
    let open = (lenses.reader)(state).is_subagent_group_open(&key, live);
    let mut avatars = row().items_center().children(tools.iter().zip(&statuses).take(MAX_AVATARS).enumerate().map(|(n, (tool, st))| {
        let a = avatar(t, state, session, tool, lenses, *st, true);
        if n > 0 { a.ml(-8.0) } else { a }
    }));
    let extra = tools.len().saturating_sub(MAX_AVATARS);
    if extra > 0 {
        avatars = avatars.child(
            row()
                .size(28.0, 28.0)
                .ml(-8.0)
                .center()
                .radius(14.0)
                .border(1.0, c.border)
                .fill(c.muted)
                .child(text(format!("+{extra}")).font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground)),
        );
    }
    let mut counts = row().gap(4.0).items_center().min_w(0.0);
    for (n, (st, part)) in count_parts(&statuses).into_iter().enumerate() {
        if n > 0 {
            counts = counts.child(text("·").font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground).a11y_hidden());
        }
        let ink = match st {
            Status::Done => c.muted_foreground,
            other => tone(t, other, false),
        };
        counts = counts.child(text(part).font(sans(12.0, 400.0, 16.0)).color(ink));
    }
    let members: Vec<_> = tools.iter().copied().zip(statuses.iter().copied()).collect();
    let mut header = row()
        .key(format!("{key}-toggle"))
        .role("button")
        .label(format!("{} subagents: {}", tools.len(), count_summary(&statuses)))
        .expanded(open)
        .w_full()
        .min_h(44.0)
        .gap(12.0)
        .px(10.0)
        .py(6.0)
        .items_center()
        .radius(8.0)
        .hover(c.foreground.alpha(0.03))
        .focusable(true)
        .child(avatars.a11y_hidden())
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(text(format!("{} subagents", tools.len())).font(sans(14.0, 500.0, 20.0)).color(c.foreground))
                .child(counts),
        );
    if let Some(time) = elapsed_text(t, span_ms(&members, now)) {
        header = header.child(time.key(format!("{key}-elapsed")));
    }
    // A down chevron, not a rotated right one: a rotated icon stops the CPU canvas (pin).
    header = header.child(icon(if open { &i::CHEVRON_DOWN } else { &i::CHEVRON_RIGHT }, 14.0).color(c.muted_foreground).a11y_hidden());
    let toggled = key.clone();
    let header = header.on_press(move |s: &mut S| (lenses.reader_mut)(s).toggle_subagent_group(&toggled, live));
    let mut frame = col().key(key).w_full().my(6.0).min_w(0.0).child(header);
    if open {
        frame = frame.child(card.mt(4.0));
    } else if !live {
        frame = frame.opacity(0.6);
    }
    frame
}

/// What the open panel shows: the dispatch, its place among its siblings, and whether a stop
/// is on its way.
pub struct PanelSpec<'a> {
    pub session: &'a str,
    pub tool: &'a model::acp::types::Object,
    pub index: usize,
    pub total: usize,
    /// Where the dispatch's turn stands.
    pub parent: ParentTurn,
    pub stopping: bool,
    pub agent_name: &'a str,
    /// The subagent agent's glyph, resolved by the host.
    pub glyph: El,
}

/// `SubagentPanel`: Back, "Subagent of this chat · i of n" and Close; the avatar, title and
/// status with Stop; the task and the work; "You can't message it." and Back to chat.
pub fn panel<S: 'static>(t: &'static Tokens, p: PanelSpec, lenses: Lenses<S>) -> El {
    let c = &t.colors;
    let st = status(p.tool, p.parent);
    let wait = waiting(p.tool, st);
    let close = |label: &'static str| {
        let session = p.session.to_owned();
        move |s: &mut S| {
            let _ = label;
            (lenses.reader_mut)(s).close_subagent(&session);
        }
    };
    let mut place = "Subagent of this chat".to_owned();
    if p.total > 1 {
        place.push_str(&format!(" · {} of {}", p.index + 1, p.total));
    }
    let top = row()
        .w_full()
        .gap(4.0)
        .px(6.0)
        .pt(6.0)
        .items_center()
        .child(IconActionButton::new(&i::ARROW_LEFT, "Back").size(IconActionSize::Sm).build(t).on_press(close("back")))
        .child(text(place).font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground).single_line().truncate().min_w(0.0).grow(1.0))
        .child(IconActionButton::new(&i::X, "Close").size(IconActionSize::Sm).build(t).on_press(close("close")));
    let mut actions = row().gap(8.0).items_center().child(status_label(t, st, wait));
    if let Some(time) = elapsed_text(t, duration_ms(p.tool, st, now_ms())) {
        actions = actions.child(text("·").font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground).a11y_hidden()).child(time);
    }
    if can_stop(p.tool, st)
        && let Some(id) = subagent_id(p.tool).filter(|id| !id.is_empty())
    {
        let session = p.session.to_owned();
        let label = if p.stopping { "Stopping" } else { "Stop" };
        actions = actions.child(el().grow(1.0)).child(
            Button::new(label)
                .icon(&i::SQUARE)
                .variant(ButtonVariant::Outline)
                .size(ButtonSize::Xs)
                .disabled(p.stopping)
                .build(t)
                .key(format!("subagent-stop-{}", tool_id(p.tool)))
                .on_press(move |s: &mut S| (lenses.stop_subagent)(s, session.clone(), id.clone())),
        );
    }
    let head = row()
        .w_full()
        .gap(12.0)
        .px(16.0)
        .pb(12.0)
        .items_center()
        .border_sides([0.0, 0.0, 1.0, 0.0], c.border)
        .child(avatar_frame(t, p.glyph, st, wait, false))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(6.0)
                .child(text(title(p.tool)).font(sans(14.0, 600.0, 20.0)).color(c.foreground).wrap())
                .child(actions),
        );
    let prompt = record_str(p.tool, &["prompt"]).filter(|s| !s.trim().is_empty());
    let task = match prompt {
        Some(prompt) => crate::Bubble::new(prompt.to_owned()).variant(crate::BubbleVariant::Tinted).align(crate::BubbleAlign::End).build(t),
        None => text(format!("{} did not share the task it gave this subagent.", p.agent_name))
            .font(sans(12.0, 400.0, 16.0))
            .color(c.muted_foreground)
            .wrap(),
    };
    let empty = p.tool.get("content").and_then(Value::as_array).is_none_or(|c| c.is_empty());
    let mut work = col().w_full().min_w(0.0).child(task);
    if empty {
        // The work section (`Steps`) before the subagent wrote anything.
        work = work.child(text("Nothing to show yet.").font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground));
    }
    let body = col().w_full().grow(1.0).min_h(0.0).gap(20.0).px(16.0).py(16.0).child(work);
    let foot = row()
        .w_full()
        .gap(8.0)
        .px(16.0)
        .py(8.0)
        .items_center()
        .border_sides([1.0, 0.0, 0.0, 0.0], c.border)
        .child(icon(&i::CLOCK, 14.0).color(c.muted_foreground))
        .child(text("You can't message it.").font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground).grow(1.0))
        .child(
            Button::new("Back to chat")
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Xs)
                .build(t)
                .on_press(close("back to chat")),
        );
    col()
        .key(format!("subagent-panel-{}", tool_id(p.tool)))
        .role("complementary")
        .label("Subagent")
        .h_full()
        .min_h(0.0)
        .fill(c.card)
        .child(top)
        .child(head)
        .child(body)
        .child(foot)
}

#[cfg(test)]
#[path = "subagents_tests.rs"]
mod tests;
