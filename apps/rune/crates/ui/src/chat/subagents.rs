//! Subagent records (`subagent-strip.ts`) and the rows nested inside the subagent panel
//! (`SubagentRow`), with the record helpers the panel (`subagent_panel`) and the agents tray
//! (`agents_tray*.rs`) share. The host's record rides on the dispatch tool call as `subagent`. A
//! dispatch draws nothing in the transcript: its row is the tray's.

use rune::{El, el, icon, row, text};
use serde_json::Value;
use theme::Tokens;
use theme::icons as i;

use super::tray_motion;
pub use super::timeline::ParentTurn;
use crate::type_::TEXT_XS;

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

/// `words` with every run of whitespace as one space, as CSS `white-space: nowrap` shows it.
/// `single_line()` only turns wrapping off: a newline in the text still starts a line, and the
/// row grows by it.
pub(super) fn one_line(words: &str) -> String {
    words.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `subagentTitle`.
pub fn title(tool: &model::acp::types::Object) -> String {
    one_line(record_str(tool, &["title"]).or_else(|| tool.get("title").and_then(Value::as_str)).unwrap_or("Subagent"))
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
    out.child(text(word).font(TEXT_XS).color(tone(t, status, waiting)))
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

thread_local! {
    static FIXED_MS: std::cell::Cell<Option<f64>> = const { std::cell::Cell::new(None) };
}

/// The clock that the chat's timers read ([`now_ms`]), held still for a test: it moves only when
/// the test moves it, so a slow machine changes nothing. Holds for this thread, until dropped.
#[must_use]
pub struct FixedClock(());

impl FixedClock {
    pub fn at(ms: f64) -> Self {
        FIXED_MS.set(Some(ms));
        Self(())
    }

    /// Lets `ms` go by.
    pub fn pass(&self, ms: f64) {
        FIXED_MS.set(FIXED_MS.get().map(|now| now + ms));
    }
}

impl Drop for FixedClock {
    fn drop(&mut self) {
        FIXED_MS.set(None);
    }
}

/// The wall clock, in epoch milliseconds, that the chat's timers read: subagents' elapsed times,
/// reveal rings, the tap guard and the enter window.
pub fn now_ms() -> f64 {
    FIXED_MS.get().unwrap_or_else(wall_ms)
}

fn wall_ms() -> f64 {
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
    Some(text(label).font(TEXT_XS).color(t.colors.muted_foreground).single_line().min_w(30.0))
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
/// counts. Settled: the error or the result's first line, else what the run used. It names no child agent or model.
pub fn detail(tool: &model::acp::types::Object, status: Status, children: &[&model::acp::types::Object], stopping: bool) -> Option<(String, bool)> {
    let mut parts: Vec<String> = Vec::new();
    let failed = status == Status::Failed;
    match status {
        Status::Running => {
            if !stopping {
                // A subagent it started says its own work in its own row.
                let progress = match children.iter().rev().find(|c| record(c).is_none()) {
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
            if parts.is_empty() {
                parts.extend(usage_parts(tool, children));
            }
        }
    }
    parts.retain(|p| !p.is_empty());
    (!parts.is_empty()).then(|| (one_line(&parts.join(" · ")), failed))
}

/// The dispatch that started this subagent (`parentToolCallId`), for one another subagent runs.
#[must_use]
pub fn parent_id(tool: &model::acp::types::Object) -> Option<&str> {
    tool.get("parentToolCallId").and_then(Value::as_str).filter(|id| !id.is_empty())
}

/// The subagent that started `tool`, while the chat still holds its dispatch.
#[must_use]
pub fn parent_of<'a>(tools: &'a [model::acp::types::Object], tool: &model::acp::types::Object) -> Option<&'a model::acp::types::Object> {
    held(tools, parent_id(tool)?)
}

/// The subagent dispatch `id`, while the chat still holds it.
pub(super) fn held<'a>(tools: &'a [model::acp::types::Object], id: &str) -> Option<&'a model::acp::types::Object> {
    tools.iter().find(|t| t.get("toolCallId").and_then(Value::as_str) == Some(id) && record(t).is_some())
}

/// True while the subagent is still going and will report to this chat when it ends: a
/// foreground run, or an orchestrated one (its settle card lands in the chat). A background launch
/// reports to the agent, not to this chat (`reportsBackToChat`), and one another subagent started
/// reports to that subagent.
pub fn reports_back(tool: &model::acp::types::Object, status: Status) -> bool {
    status == Status::Running && record(tool).is_some() && parent_id(tool).is_none() && (!background(tool) || record_str(tool, &["source"]) == Some("orchestrated"))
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
    /// Which way the last Previous or Next stepped in `session`.
    pub fn subagent_step(&self, session: &str) -> tray_motion::Dir {
        self.subagent_steps.get(session).map_or(tray_motion::Dir::Next, |(dir, _)| *dir)
    }

    /// Whether the avatar flies between its tray row and the detail's header icon: only until the
    /// detail steps to a sibling (the swap there is the body's, not the avatar's).
    pub fn subagent_avatar_flies(&self, session: &str) -> bool {
        !self.subagent_steps.contains_key(session)
    }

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
