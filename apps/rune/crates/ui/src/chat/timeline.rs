//! The transcript's rows (`components/chat/chat-timeline.ts`): messages, tool calls and agent
//! switch markers merged in arrival order (`buildTimeline`), runs of thoughts joined (`consolidateThoughtGroups`),
//! then each user turn split into the user's message, one activity row for the agent's work,
//! and the replies that stay visible (`groupTurnActivity`).
//!
//! Rows point into the session's message and tool call lists by index, so a row list is only
//! good for the lists it was built from.

use model::acp::types::{ChatMessage, Object, Role};
use serde_json::Value;

use crate::markdown::strip_plan_fences;

#[path = "timeline_followup.rs"]
mod followup;
pub(super) use followup::{is_row as is_followup_row, view as followup_divider};

/// One timeline entry inside a turn.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    /// A message, by its index in the session's messages.
    Message(usize),
    /// A tool call, by its index in the session's tool calls.
    Tool(usize),
    /// Adjacent thoughts, by index, oldest first.
    Thoughts(Vec<usize>),
    /// An agent switch marker; it never stays inside a turn.
    Switch(usize),
}

/// The disclosure that folds a turn's work: thoughts, tools and narration.
#[derive(Clone, Debug, PartialEq)]
pub struct Activity {
    pub items: Vec<Item>,
    /// The turn is still running.
    pub active: bool,
    pub duration_ms: Option<f64>,
    /// A tool call failed or never finished.
    pub attention: bool,
    /// A reply stays visible after the disclosure.
    pub has_final: bool,
    /// Where the turn stands (`activityParentTurn`).
    pub parent_turn: ParentTurn,
}

/// `ParentTurn`: a turn still running, ended with no user message after it, or followed by a
/// newer user turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParentTurn {
    Active,
    Ended,
    Superseded,
}

/// `activityParentTurn` for the activity row at `at`: `Active` while its turn runs, `Ended` for
/// the latest turn (no user message after it), else `Superseded`. A steered message joins the
/// running turn rather than opening one: it splits the turn's activity into rows, and every row
/// of that turn stands where its latest row does.
pub fn parent_turn(rows: &[Row], messages: &[ChatMessage], at: usize) -> ParentTurn {
    let Some(RowKind::Activity(group)) = rows.get(at).map(|r| &r.kind) else { return ParentTurn::Superseded };
    if group.active {
        return ParentTurn::Active;
    }
    // Whether the latest row of this turn (one after a steer) still runs.
    let mut latest_active = None;
    for (n, row) in rows.iter().enumerate().rev() {
        match &row.kind {
            RowKind::Activity(_) if n == at => {
                return if latest_active == Some(true) { ParentTurn::Active } else { ParentTurn::Ended };
            }
            RowKind::Activity(a) => {
                latest_active.get_or_insert(a.active);
            }
            RowKind::User(i) if messages.get(*i).is_some_and(is_steered) => {}
            // A switch or worktree row flushes the turn like a user message.
            RowKind::User(_) | RowKind::Fold { .. } | RowKind::Switch(_) | RowKind::Worktree => return ParentTurn::Superseded,
            RowKind::Reply { .. } | RowKind::Trace(_) => {}
        }
    }
    ParentTurn::Superseded
}

fn is_steered(message: &ChatMessage) -> bool {
    message.rest.get("steered").and_then(Value::as_bool) == Some(true)
}

/// Each subagent dispatch in `rows`: its index in the session's tool calls, its parent turn
/// and the index of the activity row holding it.
pub fn dispatch_turns(rows: &[Row], tools: &[Object]) -> Vec<(usize, ParentTurn, usize)> {
    let mut out = Vec::new();
    for (n, row) in rows.iter().enumerate() {
        let RowKind::Activity(a) = &row.kind else { continue };
        for item in &a.items {
            if let Item::Tool(i) = item
                && tools.get(*i).is_some_and(is_subagent)
            {
                out.push((*i, a.parent_turn, n));
            }
        }
    }
    out
}

#[derive(Clone, Debug, PartialEq)]
pub enum RowKind {
    User(usize),
    Activity(Activity),
    /// A visible agent reply; `tail` ends the turn and carries its copy action. `turn` lists
    /// the turn's agent messages (only on the tail), whose text its Copy joins (`turnText`).
    Reply { index: usize, tail: bool, turn: Vec<usize> },
    /// A run of messages that stands somewhere else as well, by the index of its first message
    /// ([`super::folds`]). `active` while the turn that goes on is a part of it.
    Fold { index: usize, active: bool },
    /// An agent switch marker, by its index in the session's switches: a row of its own
    /// between turns.
    Switch(usize),
    /// A notice or a compaction (`model::acp::tool_extras`), by its index in the session's
    /// tool calls: a row of its own beside the turn's work.
    Trace(usize),
    /// The `WorktreeCreationCard` of a chat launched into a new worktree, right after the
    /// first user message.
    Worktree,
}

/// One transcript row with the key that names it across commits.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub key: String,
    pub kind: RowKind,
}

/// The text of a message's text blocks, joined.
pub fn message_text(message: &ChatMessage) -> String {
    message
        .blocks
        .iter()
        .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
        .filter_map(|b| b.get("text").and_then(Value::as_str))
        .collect()
}

/// `joinedTurnText`: the turn's agent text, plan fences stripped, the non-empty parts joined
/// by a blank line; None when the turn has no text (Copy then takes the row's own text).
#[must_use]
pub fn turn_text(messages: &[ChatMessage], turn: &[usize]) -> Option<String> {
    let parts: Vec<String> = turn
        .iter()
        .filter_map(|&i| messages.get(i))
        .map(|m| strip_plan_fences(&message_text(m)))
        .filter(|part| !part.is_empty())
        .collect();
    (!parts.is_empty()).then(|| parts.join("\n\n"))
}

fn tool_ids(tools: &[Object]) -> std::collections::HashSet<&str> {
    tools.iter().map(tool_id).collect()
}

/// Whether the timeline leaves `tool` out: a restored summary, a plan tool, a child of a call
/// it holds (shown in its parent), or the agent's `subagent_start` whose run has its own card.
fn hidden_tool(tool: &Object, ids: &std::collections::HashSet<&str>) -> bool {
    tool.get("restoredSummary") == Some(&Value::Bool(true))
        || model::acp::is_plan_tool(tool)
        || str_field(tool, "parentToolCallId").is_some_and(|p| ids.contains(p))
        || super::tool_results::subagent_start_run_id(tool).is_some_and(|run| ids.contains(super::tool_results::subagent_dispatch_id(&run).as_str()))
}

/// Whether `tools` alone give the timeline a row: any call it does not leave out shows in its
/// turn's activity.
pub fn has_visible_tool(tools: &[Object]) -> bool {
    let ids = tool_ids(tools);
    tools.iter().any(|tool| !hidden_tool(tool, &ids))
}

/// Whether `messages` alone give the timeline a row, without building it: a user prompt, a
/// thought, or an agent message with text or media always shows (as its bubble, as its turn's
/// final text, or inside the turn's activity).
pub fn has_visible_message(messages: &[ChatMessage]) -> bool {
    messages.iter().any(|m| match m.role {
        Role::User | Role::Thought => true,
        Role::Agent => has_substantive_text(m) || has_media(m),
    })
}

/// Whether an idle session's timeline has no row, mostly without building it: a visible
/// message, a kept tool call or a switch always makes one. Only a streaming message (a live
/// tail keeps its row only at the end of its turn) needs the full build to tell.
pub fn idle_rows_empty(messages: &[ChatMessage], tools: &[Object], switches: &[Value]) -> bool {
    if !switches.is_empty() || has_visible_message(messages) || has_visible_tool(tools) {
        return false;
    }
    if messages.iter().any(|m| m.streaming) {
        return rows(messages, tools, switches, false).is_empty();
    }
    true
}

fn has_substantive_text(message: &ChatMessage) -> bool {
    message.blocks.iter().any(|b| {
        b.get("type").and_then(Value::as_str) == Some("text")
            && !strip_plan_fences(b.get("text").and_then(Value::as_str).unwrap_or("")).trim().is_empty()
    })
}

fn has_media(message: &ChatMessage) -> bool {
    message.blocks.iter().any(|b| b.get("type").and_then(Value::as_str) != Some("text"))
}

fn num(tool: &Object, field: &str) -> Option<f64> {
    tool.get(field).and_then(Value::as_f64)
}

fn str_field<'a>(tool: &'a Object, field: &str) -> Option<&'a str> {
    tool.get(field).and_then(Value::as_str)
}

/// A tool call's id.
pub fn tool_id(tool: &Object) -> &str {
    str_field(tool, "toolCallId").unwrap_or("")
}

fn switch_key(record: &Value) -> String {
    record.get("id").and_then(Value::as_str).unwrap_or("switch").to_owned()
}

fn is_subagent(tool: &Object) -> bool {
    tool.get("subagent").is_some_and(|v| !v.is_null())
}

enum Entry {
    Message(usize),
    Tool(usize),
    Switch(usize),
}

/// `buildTimeline`: seqless history first by timestamp, then by seq; source order breaks ties.
fn build(messages: &[ChatMessage], tools: &[Object], switches: &[Value]) -> Vec<Entry> {
    struct Stamped {
        entry: Entry,
        seq: Option<f64>,
        ts: f64,
        order: usize,
    }
    let ids = tool_ids(tools);
    let mut stamped: Vec<Stamped> = messages
        .iter()
        .enumerate()
        .map(|(i, m)| Stamped { entry: Entry::Message(i), seq: m.seq, ts: m.timestamp, order: i })
        .collect();
    for (i, tool) in tools.iter().enumerate() {
        if hidden_tool(tool, &ids) {
            continue;
        }
        stamped.push(Stamped {
            entry: Entry::Tool(i),
            seq: num(tool, "seq"),
            ts: num(tool, "timestamp").unwrap_or(0.0),
            order: 1000 + i,
        });
    }
    for (i, record) in switches.iter().enumerate() {
        stamped.push(Stamped {
            entry: Entry::Switch(i),
            seq: record.get("seq").and_then(Value::as_f64),
            ts: record.get("timestamp").and_then(Value::as_f64).unwrap_or(0.0),
            order: 2000 + i,
        });
    }
    stamped.sort_by(|a, b| match (a.seq, b.seq) {
        (Some(x), Some(y)) => x.total_cmp(&y),
        (Some(_), None) => std::cmp::Ordering::Greater,
        (None, Some(_)) => std::cmp::Ordering::Less,
        (None, None) => a.ts.total_cmp(&b.ts).then(a.order.cmp(&b.order)),
    });
    stamped.into_iter().map(|s| s.entry).collect()
}

/// The rows of a session: `active_turn` while the agent's turn runs.
pub fn rows(messages: &[ChatMessage], tools: &[Object], switches: &[Value], active_turn: bool) -> Vec<Row> {
    let mut items: Vec<Item> = Vec::new();
    for entry in build(messages, tools, switches) {
        match entry {
            Entry::Message(i) if messages[i].role == Role::Thought => match items.last_mut() {
                Some(Item::Thoughts(run)) => run.push(i),
                _ => items.push(Item::Thoughts(vec![i])),
            },
            Entry::Message(i) => items.push(Item::Message(i)),
            Entry::Tool(i) => items.push(Item::Tool(i)),
            // The chat before this line is only read when the reader gets there. Until then nothing
            // stands over the line, so it says nothing.
            Entry::Switch(i) if items.is_empty() && model::acp::does_read_on(&switches[i]) => {}
            Entry::Switch(i) => items.push(Item::Switch(i)),
        }
    }
    let mut out = Grouper { messages, tools, switches, out: Vec::new() }.group(items, active_turn);
    for n in 0..out.len() {
        let turn = parent_turn(&out, messages, n);
        if let RowKind::Activity(a) = &mut out[n].kind {
            a.parent_turn = turn;
        }
    }
    out
}

struct Grouper<'a> {
    messages: &'a [ChatMessage],
    tools: &'a [Object],
    switches: &'a [Value],
    out: Vec<Row>,
}

impl Grouper<'_> {
    fn item_key(&self, item: &Item) -> String {
        match item {
            Item::Message(i) => self.messages[*i].id.clone(),
            Item::Tool(i) => tool_id(&self.tools[*i]).to_owned(),
            Item::Thoughts(run) => self.messages[run[0]].id.clone(),
            Item::Switch(i) => switch_key(&self.switches[*i]),
        }
    }

    fn agent(&self, item: &Item) -> Option<&ChatMessage> {
        match item {
            Item::Message(i) if self.messages[*i].role == Role::Agent => Some(&self.messages[*i]),
            _ => None,
        }
    }

    fn timestamp(&self, item: &Item) -> Option<f64> {
        let ts = match item {
            Item::Message(i) => Some(self.messages[*i].timestamp),
            Item::Tool(i) => num(&self.tools[*i], "timestamp"),
            Item::Thoughts(run) => run.iter().map(|&i| self.messages[i].timestamp).reduce(f64::max),
            Item::Switch(_) => None,
        };
        ts.filter(|&t| t > 0.0)
    }

    fn needs_attention(&self, items: &[Item]) -> bool {
        items.iter().any(|item| match item {
            Item::Tool(i) => {
                let tool = &self.tools[*i];
                !is_subagent(tool) && matches!(str_field(tool, "status"), Some("failed" | "pending" | "in_progress"))
            }
            _ => false,
        })
    }

    fn group(mut self, items: Vec<Item>, active_turn: bool) -> Vec<Row> {
        let mut user: Option<usize> = None;
        let mut turn: Vec<Item> = Vec::new();
        let mut turn_index = 0;
        let last = items.len().checked_sub(1);
        for (n, item) in items.into_iter().enumerate() {
            match item {
                Item::Tool(i) if model::acp::opencode::turns::is_follow_up(&self.tools[i]) => {
                    if self.has_work(&turn) {
                        self.flush(&mut user, &mut turn, &mut turn_index, false);
                        self.out.push(followup::divider(tool_id(&self.tools[i]), i));
                    }
                }
                Item::Message(i) if self.messages[i].role == Role::User => {
                    if user.is_some() || !turn.is_empty() {
                        self.flush(&mut user, &mut turn, &mut turn_index, false);
                    }
                    user = Some(i);
                }
                // A switch flushes the open turn, as a user message does, and is its own row.
                Item::Switch(i) => {
                    self.flush(&mut user, &mut turn, &mut turn_index, false);
                    self.out.push(Row { key: switch_key(&self.switches[i]), kind: RowKind::Switch(i) });
                }
                other => turn.push(other),
            }
            if Some(n) == last {
                self.flush(&mut user, &mut turn, &mut turn_index, active_turn);
            }
        }
        if last.is_none() && active_turn {
            self.flush(&mut user, &mut turn, &mut turn_index, true);
        }
        self.out
    }

    fn flush(&mut self, user: &mut Option<usize>, turn: &mut Vec<Item>, turn_index: &mut usize, active: bool) {
        if user.is_none() && turn.is_empty() && !active {
            return;
        }
        let traces = self.take_traces(turn);
        let mut final_text = None;
        if !active {
            for (i, item) in turn.iter().enumerate().rev() {
                let Some(message) = self.agent(item) else { break };
                if has_substantive_text(message) {
                    final_text = Some(i);
                    break;
                }
            }
        }
        let visible: Vec<usize> = (0..turn.len())
            .filter(|&i| Some(i) == final_text || self.agent(&turn[i]).is_some_and(has_media))
            .collect();
        let count = turn.len();
        let activity: Vec<Item> = turn
            .iter()
            .enumerate()
            .filter(|(i, item)| {
                if visible.contains(i) {
                    return false;
                }
                // Only the trailing empty live tail stays (the caret lives there).
                !self.agent(item).is_some_and(|m| {
                    !has_substantive_text(m) && !has_media(m) && !(*i == count - 1 && m.streaming)
                })
            })
            .map(|(_, item)| item.clone())
            .collect();
        let user_index = user.take();
        if let Some(i) = user_index {
            self.out.push(Row { key: self.messages[i].id.clone(), kind: RowKind::User(i) });
        }
        // Traces from before the reply stand above the work; later ones below the reply.
        let split = if active { traces.len() } else { traces.partition_point(|&(at, _)| visible.first().is_some_and(|&first| at <= first)) };
        let mut trace_rows: Vec<Row> = traces.iter().map(|&(_, i)| Row { key: format!("trace:{}", tool_id(&self.tools[i])), kind: RowKind::Trace(i) }).collect();
        let below = trace_rows.split_off(split);
        let above = trace_rows;
        self.out.extend(above);
        if !activity.is_empty() || active {
            let started = user_index
                .map(|i| self.messages[i].timestamp)
                .filter(|&t| t > 0.0)
                .or_else(|| followup::started(&self.out, self.tools));
            let ended = turn.iter().filter_map(|item| self.timestamp(item)).reduce(f64::max);
            let duration_ms = match (active, started, ended) {
                (false, Some(s), Some(e)) if e > s => Some(e - s),
                _ => None,
            };
            let key = match (user_index, turn.first()) {
                (Some(i), _) => format!("activity:{}", self.messages[i].id),
                (None, Some(first)) => format!("activity:{}", self.item_key(first)),
                (None, None) => format!("activity:{turn_index}"),
            };
            let attention = self.needs_attention(&activity);
            self.out.push(Row {
                key,
                kind: RowKind::Activity(Activity {
                    items: activity,
                    active,
                    duration_ms,
                    attention,
                    has_final: !visible.is_empty(),
                    parent_turn: if active { ParentTurn::Active } else { ParentTurn::Superseded },
                }),
            });
        }
        let tail = visible
            .iter()
            .rposition(|&i| self.agent(&turn[i]).is_some_and(has_substantive_text))
            .or(visible.len().checked_sub(1));
        let agents: Vec<usize> = turn.iter().filter_map(|item| match item {
            Item::Message(i) if self.messages[*i].role == Role::Agent => Some(*i),
            _ => None,
        }).collect();
        for (n, &i) in visible.iter().enumerate() {
            let Item::Message(index) = turn[i] else { continue };
            let is_tail = Some(n) == tail;
            let turn_agents = if is_tail { agents.clone() } else { Vec::new() };
            self.out.push(Row { key: self.messages[index].id.clone(), kind: RowKind::Reply { index, tail: is_tail, turn: turn_agents } });
        }
        self.out.extend(below);
        turn.clear();
        *turn_index += 1;
    }

    /// Take the traces out of `turn`, each with the place it had among the items left.
    fn take_traces(&self, turn: &mut Vec<Item>) -> Vec<(usize, usize)> {
        let mut traces = Vec::new();
        let mut left = 0;
        turn.retain(|item| {
            if let Item::Tool(i) = item
                && model::acp::tool_extras::is_trace(&self.tools[*i])
            {
                traces.push((left, *i));
                return false;
            }
            left += 1;
            true
        });
        traces
    }
}
