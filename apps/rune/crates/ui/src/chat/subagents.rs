//! Subagent records (`subagent-strip.ts`) and the rows nested inside the subagent panel
//! (`SubagentRow`), with the record helpers the panel (`subagent_panel`) and the agents tray
//! (`agents_tray*.rs`) share. The host's record rides on the dispatch tool call as `subagent`. A
//! dispatch draws nothing in the transcript: its row is the tray's.

use rune::{El, col, el, icon, row, text};
use serde_json::Value;
use theme::Tokens;
use theme::icons as i;

use super::Lenses;
pub use super::timeline::ParentTurn;
use crate::type_::sans;

/// A stop the agent never confirms frees the button again after this long
/// (`STOP_CONFIRM_TIMEOUT_MS`).
pub const STOP_CONFIRM_TIMEOUT_MS: f64 = 15_000.0;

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

    /// The word its count wears in a summary (`COUNT_WORD`).
    pub fn count_word(self) -> &'static str {
        match self {
            Status::Running => "working",
            Status::Done => "done",
            Status::Failed => "failed",
            Status::Stopped => "stopped",
        }
    }
}

pub(super) fn record(tool: &model::acp::types::Object) -> Option<&Value> {
    tool.get("subagent").filter(|v| !v.is_null())
}

pub(super) fn record_str<'a>(tool: &'a model::acp::types::Object, path: &[&str]) -> Option<&'a str> {
    path.iter().try_fold(record(tool)?, |v, k| v.get(*k))?.as_str()
}

/// `isSubagentRunning` then `subagentStatus`, for a dispatch whose parent turn stands at
/// `parent`. A live-progress source runs until it reports its end; a background launch whose
/// call completed runs until a newer user turn starts; any other runs only while its turn does.
/// Nothing runs once the chat's agent is gone (`agent_live`).
pub fn status(tool: &model::acp::types::Object, parent: ParentTurn, agent_live: bool) -> Status {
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
    if agent_live && matches!(activity, "running" | "requires_action") && running {
        return Status::Running;
    }
    match activity {
        "idle" => match rec.pointer("/end/reason").and_then(Value::as_str) {
            Some("completed") => Status::Done,
            Some("failed") => Status::Failed,
            _ => Status::Stopped,
        },
        "running" | "requires_action" if background && agent_live => Status::Done,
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

/// `SubagentStatusIcon`: the comet `Spinner` while it runs (held still under reduced motion), a
/// check when done, a cross otherwise.
fn status_icon(t: &Tokens, status: Status, waiting: bool, size: f32) -> El {
    let ink = tone(t, status, waiting);
    let glyph: &'static rune::Icon = match status {
        Status::Running => return crate::Spinner::new().size(size).decorative().build(ink, crate::base::shimmer_text::reduced_motion()),
        Status::Done => &i::CHECK,
        Status::Failed | Status::Stopped => &i::X,
    };
    icon(glyph, size).color(ink)
}

/// `SubagentStatusLabel`: the icon and "Working", "Needs input", "Done", "Failed" or
/// "Stopped".
pub(super) fn status_label(t: &Tokens, status: Status, waiting: bool) -> El {
    status_label_word(t, status, waiting, true)
}

/// [`status_label`], with its word only when `word` (`wordClassName="@max-[36rem]:sr-only"`:
/// a narrow row keeps the icon; the row's label still names it).
fn status_label_word(t: &Tokens, status: Status, waiting: bool, word: bool) -> El {
    let out = row().gap(4.0).items_center().child(status_icon(t, status, waiting, 14.0));
    if !word {
        return out;
    }
    let word = if waiting { "Needs input" } else { status.word() };
    out.child(text(word).font(sans(12.0, 400.0, 16.0)).color(tone(t, status, waiting)))
}

/// The agent's glyph in a 32-point (28 small) circle with the status mark.
pub(super) fn avatar_frame(t: &Tokens, glyph: El, status: Status, waiting: bool, small: bool) -> El {
    let c = &t.colors;
    let size = if small { 28.0 } else { 32.0 };
    let mark = if status == Status::Running && !waiting {
        let spinner = crate::Spinner::new().size(10.0).decorative().build(c.muted_foreground, crate::base::shimmer_text::reduced_motion());
        row().size(10.0, 10.0).center().radius(5.0).fill(c.card).child(spinner)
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

pub(super) fn record_num(tool: &model::acp::types::Object, path: &str) -> Option<f64> {
    record(tool)?.pointer(path)?.as_f64()
}

pub(super) fn background(tool: &model::acp::types::Object) -> bool {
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

/// `SubagentElapsed`: `42s`, `3m 05s`, `1h 02m` in the muted tabular tone.
pub(super) fn elapsed_text(t: &Tokens, ms: Option<f64>) -> Option<El> {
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

pub(super) fn first_line(s: &str) -> Option<&str> {
    s.lines().map(str::trim).find(|l| !l.is_empty())
}

fn last_line(s: &str) -> Option<&str> {
    s.lines().map(str::trim).rfind(|l| !l.is_empty())
}

/// `lastSubagentMessage`: the subagent's newest message, parent follow-ups excluded.
pub(super) fn last_message(tool: &model::acp::types::Object) -> Option<&str> {
    let messages = tool.get("subagentMessages")?.as_array()?;
    messages.iter().rev().find_map(|m| {
        let sent = m.get("sender").is_some_and(|s| s.as_str().map_or(!s.is_null(), |s| !s.is_empty()));
        let text = m.get("text").and_then(Value::as_str)?;
        (!sent && !text.trim().is_empty()).then_some(text)
    })
}

/// `subagentResultText`: the call's text result, else its raw output, else the last message a
/// background launch streamed.
pub(super) fn result_text(tool: &model::acp::types::Object) -> Option<String> {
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

/// `formatTokens`: `842 tok`, `37.8k tok`, `1.2M tok`.
#[must_use]
pub fn format_tokens(tokens: f64) -> String {
    let n = tokens.max(0.0).round();
    let compact = |value: f64, unit: &str| {
        let text = format!("{value:.1}");
        format!("{}{unit} tok", text.strip_suffix(".0").unwrap_or(&text))
    };
    if n < 1000.0 {
        format!("{n} tok")
    } else if n < 1_000_000.0 {
        compact(n / 1000.0, "k")
    } else {
        compact(n / 1_000_000.0, "M")
    }
}

/// `subagentUsageParts`: "14 tools" and "48.2k tok", the work a subagent has reported so far.
/// Empty when it reported none.
#[must_use]
pub fn usage_parts(tool: &model::acp::types::Object, children: &[&model::acp::types::Object]) -> Vec<String> {
    let uses = record_num(tool, "/usage/toolUses").map_or(0, |n| n.max(0.0) as usize);
    let count = children.len().max(uses);
    let tokens = record_num(tool, "/usage/totalTokens").filter(|t| *t > 0.0);
    [(count > 0).then(|| format!("{count} {}", if count == 1 { "tool" } else { "tools" })), tokens.map(format_tokens)].into_iter().flatten().collect()
}

/// `subagentDetail`: the row's one line, what the subagent is doing, and whether it reads
/// destructive. While running: the newest tool call (else the newest line of text), then its
/// tool and token counts; a subagent being stopped (`stopping`) drops the progress and keeps the
/// counts. Settled: the error or the result's first line. It names no child agent or model.
pub fn detail(tool: &model::acp::types::Object, status: Status, children: &[&model::acp::types::Object], stopping: bool) -> Option<(String, bool)> {
    let mut parts: Vec<String> = Vec::new();
    let failed = status == Status::Failed;
    match status {
        Status::Running => {
            if !stopping {
                let progress = match children.last() {
                    Some(latest) => {
                        let d = super::tool_call::describe(latest);
                        Some(format!("{} {}", d.verb, d.primary).trim().to_owned())
                    }
                    None => last_message(tool).and_then(last_line).map(str::to_owned),
                };
                parts.extend(progress);
            }
            parts.extend(usage_parts(tool, children));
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

/// What a row opening the panel runs first: the status pill closes its popover
/// (`SubagentRow`'s `onOpen`); a row inside a panel stacks that panel.
pub(crate) type BeforeOpen<S> = std::rc::Rc<dyn Fn(&mut S)>;

/// How a row opens its panel (`SubagentRow`'s `siblings` and `onOpen`): the list it sits in,
/// which the panel's Previous and Next walk, what runs first, and whether it is the pill's row
/// (`surface="popover"`, the stronger hover wash).
pub(crate) struct Opens<S> {
    pub siblings: std::rc::Rc<[String]>,
    pub before: Option<BeforeOpen<S>>,
    pub popover: bool,
}

/// `SubagentRow` at status `st`, opening as `opens` says.
#[allow(clippy::too_many_arguments)]
pub(crate) fn row_view<S: 'static>(
    t: &'static Tokens,
    state: &S,
    session: &str,
    tool: &model::acp::types::Object,
    st: Status,
    lenses: Lenses<S>,
    now: f64,
    opens: Opens<S>,
) -> El {
    let c = &t.colors;
    let wait = waiting(tool, st);
    let name = title(tool);
    let (session_id, id) = (session.to_owned(), tool_id(tool));
    let tools = (lenses.acp)(state).tool_calls.get(session).map(Vec::as_slice).unwrap_or_default();
    let children = child_calls(tools, &id);
    let reader = (lenses.reader)(state);
    // `@container` on the row: under 36rem its chips hide and its status keeps only the icon.
    let width_key = format!("{}{id}", if opens.popover { "popover-" } else { "card-" });
    let narrow = reader.is_subagent_row_narrow(session, &width_key);
    // The row whose panel is open wears the keycap (`selected`), in the transcript only.
    let selected = !opens.popover && reader.subagent_panel(session) == Some(id.as_str());
    let mut head = row()
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .items_center()
        .child(text(name.clone()).font(sans(14.0, 500.0, 20.0)).color(c.foreground).single_line().truncate().min_w(0.0));
    if !narrow {
        for label in chips(tool) {
            head = head.child(chip(t, label));
        }
    }
    let mut middle = col().grow(1.0).min_w(0.0).child(head);
    if let Some((line, destructive)) = detail(tool, st, &children, false) {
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
        .focusable(true)
        .child(avatar(t, state, session, tool, lenses, st, false))
        .child(middle)
        .child(status_label_word(t, st, wait, !narrow));
    out = if selected {
        crate::paint::shadows(out.fill(c.keycap_fill), &t.shadows.keycap_shadow)
    } else {
        out.hover(c.foreground.alpha(if opens.popover { 0.06 } else { 0.03 }))
    };
    if let Some(time) = elapsed_text(t, duration_ms(tool, st, now)) {
        out = out.child(time.key(format!("subagent-elapsed-{id}")));
    }
    let measured = session_id.clone();
    out.child(icon(&i::CHEVRON_RIGHT, 14.0).color(c.muted_foreground))
        .on_layout_tx(move |s: &mut S, [_, _, w, _]: [f32; 4], tx: &mut rune::Tx| {
            // Only crossing 36rem changes the row; a scroll or a resize within a side runs no view.
            if !(lenses.reader_mut)(s).set_subagent_row_width(&measured, &width_key, w) {
                tx.live_only();
            }
        })
        .on_press(move |s: &mut S| {
            if let Some(before) = &opens.before {
                before(s);
            }
            (lenses.reader_mut)(s).open_subagent(&session_id, &id, &opens.siblings)
        })
}


/// The non-zero counts, in `COUNT_ORDER` (working, done, failed, stopped).
pub(crate) fn count_parts(statuses: &[Status]) -> Vec<(Status, usize)> {
    [Status::Running, Status::Done, Status::Failed, Status::Stopped]
        .into_iter()
        .filter_map(|s| {
            let n = statuses.iter().filter(|x| **x == s).count();
            (n > 0).then_some((s, n))
        })
        .collect()
}

/// "1 working, 2 done" (`subagentCountSummary`).
pub fn count_summary(statuses: &[Status]) -> String {
    count_parts(statuses).into_iter().map(|(s, n)| format!("{n} {}", s.count_word())).collect::<Vec<_>>().join(", ")
}

impl super::Reader {
    /// Whether the subagent row `row` in `session` last laid out under 36rem (576 pt). A row
    /// not yet measured counts as wide.
    pub fn is_subagent_row_narrow(&self, session: &str, row: &str) -> bool {
        self.subagent_narrow.contains(&(session.to_owned(), row.to_owned()))
    }

    /// Records the row's laid-out width; true when it crossed 36rem.
    pub fn set_subagent_row_width(&mut self, session: &str, row: &str, width: f32) -> bool {
        let entry = (session.to_owned(), row.to_owned());
        if width < NARROW_BELOW { self.subagent_narrow.insert(entry) } else { self.subagent_narrow.remove(&entry) }
    }
}

/// `@max-[36rem]`: rows narrower than this hide their chips and status word.
pub const NARROW_BELOW: f32 = 576.0;

#[cfg(test)]
#[path = "subagents_tests.rs"]
mod tests;
