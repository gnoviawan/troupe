//! The turns of a chat as Troupe saved them and as Codex replays them, and
//! the cursor that cuts the replayed history after a saved turn.

use std::collections::HashSet;

use serde_json::Value;

use crate::acp::host_mcp::contract::without_notes;
use crate::acp::session_persistence::{is_subagent_chunk, PersistedEventRecord};

/// What Codex does with a prompt (`CodexCommands.classifyPrompt`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PromptKind {
    Prompt,
    /// The adapter answers it and Codex stores nothing.
    Local,
    /// Codex runs a turn that starts with no user message.
    Command,
}

pub(super) fn prompt_kind(blocks: &[Value]) -> PromptKind {
    let Some(first) = blocks.first().filter(|b| b["type"] == "text") else {
        return PromptKind::Prompt;
    };
    let Some(command) = first["text"]
        .as_str()
        .and_then(|text| text.trim().strip_prefix('/'))
        .map(str::trim)
    else {
        return PromptKind::Prompt;
    };
    let name = command.split_whitespace().next().unwrap_or_default();
    let rest = command[name.len()..].trim();
    match name.to_lowercase().as_str() {
        "plan" | "status" | "rename" | "logout" | "skills" | "mcp" => PromptKind::Local,
        "compact" | "review" => PromptKind::Command,
        "review-branch" | "review-commit" if rest.is_empty() => PromptKind::Local,
        "review-branch" | "review-commit" => PromptKind::Command,
        "goal" => {
            let goal = rest.to_lowercase();
            if goal.is_empty()
                || goal == "pause"
                || goal == "clear"
                || goal.encode_utf16().count() > 4000
            {
                PromptKind::Local
            } else {
                PromptKind::Command
            }
        }
        _ => PromptKind::Prompt,
    }
}

fn blocks_of(record: &PersistedEventRecord) -> &[Value] {
    record.payload["content"]
        .as_array()
        .map_or(&[], Vec::as_slice)
}

/// The adapter reports an MCP server that failed to start as a tool call.
/// It belongs to no turn.
fn is_startup_report(id: &Value) -> bool {
    id.as_str().is_some_and(|id| id.starts_with("mcp_startup."))
}

/// Whether Codex can have stored nothing of this transcript: every prompt was
/// a local command, or there was none.
pub(super) fn has_no_real_turn(records: &[PersistedEventRecord]) -> bool {
    records.iter().all(|record| match record.type_.as_str() {
        "user_prompt" => prompt_kind(blocks_of(record)) == PromptKind::Local,
        "user_steer" => false,
        "tool_call" => is_startup_report(&record.payload["toolCall"]["toolCallId"]),
        _ => true,
    })
}

#[derive(Debug, Default)]
struct Turn {
    prompt: String,
    reply: String,
    /// Ids of agent messages and tool calls, the same live and replayed.
    ids: HashSet<String>,
}

#[derive(Debug)]
pub(super) struct SavedTurn {
    /// The id clients know the turn's prompt by.
    id: String,
    kind: PromptKind,
    /// Read as pi-acp's turns.
    pi: bool,
    turn: Turn,
}

#[derive(Debug, Default)]
pub(super) struct ReplayedTurn {
    /// The cursor before this turn. The first turn has none.
    before: Option<String>,
    turn: Turn,
}

fn text_of(block: &Value) -> &str {
    block["text"].as_str().unwrap_or_default()
}

fn add_id(turn: &mut Turn, id: &Value) {
    if let Some(id) = id.as_str().filter(|id| !id.is_empty()) {
        turn.ids.insert(id.to_string());
    }
}

pub(super) fn saved_turns(records: &[PersistedEventRecord]) -> Vec<SavedTurn> {
    let mut turns: Vec<SavedTurn> = Vec::new();
    for record in records {
        let payload = &record.payload;
        if record.type_ == "user_prompt" {
            let id = match payload["turnId"].as_str().filter(|id| !id.is_empty()) {
                Some(id) => format!("turn:{id}"),
                None => format!("user:seq-{}", record.seq),
            };
            let blocks = blocks_of(record);
            turns.push(SavedTurn {
                id,
                kind: prompt_kind(blocks),
                pi: false,
                turn: Turn {
                    prompt: blocks.iter().map(text_of).collect(),
                    ..Turn::default()
                },
            });
            continue;
        }
        let Some(SavedTurn { turn, .. }) = turns.last_mut() else {
            continue;
        };
        match record.type_.as_str() {
            "message_chunk" if !is_subagent_chunk(payload) => {
                add_id(turn, &payload["messageId"]);
                if payload["role"] != "thought" {
                    turn.reply.push_str(text_of(&payload["content"]));
                }
            }
            "tool_call" if !is_startup_report(&payload["toolCall"]["toolCallId"]) => {
                add_id(turn, &payload["toolCall"]["toolCallId"]);
            }
            _ => {}
        }
    }
    turns
}

/// What pi-acp does with the same prompts: it serves its own commands, and
/// `/compact` stores no user message. A `/compact` that left no compaction
/// trace, and no reply as older chats keep, had nothing to do.
pub(super) fn as_pi(saved: &mut [SavedTurn]) {
    use crate::acp::session_trace::{id, is_trace, Kind};
    let compacted = id(Kind::Compaction, "");
    for turn in saved {
        let name = turn
            .turn
            .prompt
            .trim_start()
            .strip_prefix('/')
            .and_then(|rest| rest.split_whitespace().next())
            .unwrap_or_default();
        turn.pi = true;
        turn.kind = match name {
            "compact"
                if turn.turn.ids.iter().any(|id| id.starts_with(&compacted))
                    || turn.turn.reply.contains("Compaction completed.") =>
            {
                PromptKind::Command
            }
            name if crate::acp::vendor::PI_COMMANDS.contains(&name) => PromptKind::Local,
            _ => PromptKind::Prompt,
        };
        turn.turn.ids.retain(|id| !is_trace(id));
    }
}

/// Whether a prompt Pi left unanswered comes again later and is answered
/// there, and Pi's history lacks a copy of it. Pi stores nothing of a prompt
/// it refused, but keeps one that failed or was cancelled later.
fn retried(
    saved: &[SavedTurn],
    matched: &[Option<usize>],
    at: usize,
    to: usize,
    history: &[ReplayedTurn],
) -> bool {
    let turn = &saved[at];
    let silent = |t: &Turn| t.reply.is_empty() && t.ids.is_empty();
    if !turn.pi || !silent(&turn.turn) {
        return false;
    }
    let prompt = plain(&turn.turn.prompt);
    let copies = (at..to)
        .filter(|&i| saved[i].kind == PromptKind::Prompt && plain(&saved[i].turn.prompt) == prompt)
        .count();
    let stored = history
        .iter()
        .filter(|r| alike(&turn.turn.prompt, &r.turn.prompt))
        .count();
    stored < copies
        && (at + 1..to).any(|later| {
            let other = &saved[later].turn;
            matched[later].is_none()
                && !silent(other)
                && plain(&other.prompt) == plain(&turn.turn.prompt)
        })
}

fn fork_cursor(update: &Value) -> Option<&str> {
    (update["sessionUpdate"] == "cursor_update"
        && update["capabilities"]["fork"].is_object()
        && update["anchor"]["position"] == "before")
        .then(|| update["cursorId"].as_str())
        .flatten()
}

/// A cursor follows the user message that starts its turn.
pub(super) fn replayed_turns(updates: &[Value]) -> Vec<ReplayedTurn> {
    let starts: HashSet<&str> = updates
        .iter()
        .filter(|update| fork_cursor(update).is_some())
        .filter_map(|update| update["anchor"]["messageId"].as_str())
        .collect();
    let mut turns: Vec<ReplayedTurn> = Vec::new();
    let mut seen: HashSet<&str> = HashSet::new();
    let mut opening = true;
    for update in updates {
        let kind = update["sessionUpdate"].as_str().unwrap_or_default();
        if let Some(cursor) = fork_cursor(update) {
            if let Some(last) = turns.last_mut() {
                last.before = Some(cursor.to_string());
            }
            continue;
        }
        let message = update["messageId"].as_str();
        match kind {
            "tool_call" if is_startup_report(&update["toolCallId"]) => continue,
            "user_message_chunk" | "agent_message_chunk" | "agent_thought_chunk" | "tool_call" => {}
            _ => continue,
        }
        let starts_turn = kind == "user_message_chunk"
            && message.is_some_and(|id| starts.contains(id) && seen.insert(id));
        if turns.is_empty() || starts_turn {
            turns.push(ReplayedTurn::default());
            opening = true;
        }
        let Some(ReplayedTurn { turn, .. }) = turns.last_mut() else {
            continue;
        };
        match kind {
            "user_message_chunk" if opening => turn.prompt.push_str(text_of(&update["content"])),
            "user_message_chunk" => {}
            "tool_call" => {
                opening = false;
                add_id(turn, &update["toolCallId"]);
            }
            _ => {
                opening = false;
                add_id(turn, &update["messageId"]);
                if kind == "agent_message_chunk" {
                    turn.reply.push_str(text_of(&update["content"]));
                }
            }
        }
    }
    for replayed in &mut turns {
        replayed.turn.prompt = without_notes(&replayed.turn.prompt);
    }
    turns
}

fn plain(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn alike(a: &str, b: &str) -> bool {
    let (a, b) = (plain(a), plain(b));
    if a.is_empty() || b.is_empty() {
        return false;
    }
    // One side may carry framing the other lacks.
    a == b || (a.len().min(b.len()) >= 12 && (a.contains(&b) || b.contains(&a)))
}

/// For each saved turn, the replayed turn that is the same one.
fn align(saved: &[SavedTurn], replayed: &[ReplayedTurn]) -> Vec<Option<usize>> {
    let mut matched: Vec<Option<usize>> = vec![None; saved.len()];
    let mut next = 0;
    for (at, turn) in saved.iter().enumerate() {
        let found =
            (next..replayed.len()).find(|&r| !replayed[r].turn.ids.is_disjoint(&turn.turn.ids));
        if let Some(found) = found {
            matched[at] = Some(found);
            next = found + 1;
        }
    }
    // Between two anchors, match by text and then by place.
    let mut from = (0, 0);
    loop {
        let anchor = (from.0..saved.len()).find_map(|at| matched[at].map(|r| (at, r)));
        let to = anchor.unwrap_or((saved.len(), replayed.len()));
        let open: Vec<usize> = (from.0..to.0)
            .filter(|&at| saved[at].kind == PromptKind::Prompt)
            .collect();
        let mut free = from.1;
        let mut pending: Vec<usize> = Vec::new();
        for &at in &open {
            if retried(saved, &matched, at, to.0, &replayed[free..to.1]) {
                continue;
            }
            let turn = &saved[at].turn;
            let found = (free..to.1).find(|&r| {
                let other = &replayed[r].turn;
                alike(&turn.prompt, &other.prompt) || alike(&turn.reply, &other.reply)
            });
            if let Some(found) = found {
                pair_in_order(&mut matched, &pending, free..found);
                pending.clear();
                matched[at] = Some(found);
                free = found + 1;
            } else {
                pending.push(at);
            }
        }
        pair_in_order(&mut matched, &pending, free..to.1);
        match anchor {
            Some((at, r)) => from = (at + 1, r + 1),
            None => return matched,
        }
    }
}

/// Only an even count says which turn is which.
fn pair_in_order(matched: &mut [Option<usize>], open: &[usize], free: std::ops::Range<usize>) {
    if open.len() == free.len() {
        for (&at, r) in open.iter().zip(free) {
            matched[at] = Some(r);
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Cut {
    At(String),
    /// Nothing Codex stored comes after the turn.
    Whole,
}

pub(super) fn find_saved(saved: &[SavedTurn], id: &str) -> Option<usize> {
    saved.iter().rposition(|turn| turn.id == id)
}

/// Whether nothing Codex stores comes after the saved turn `at`.
pub(super) fn is_last_stored(saved: &[SavedTurn], at: usize) -> bool {
    saved[at + 1..]
        .iter()
        .all(|turn| turn.kind == PromptKind::Local)
}

/// Where the history ends when it keeps the saved turns up to `at`.
pub(super) fn cut_after(
    saved: &[SavedTurn],
    at: usize,
    replayed: &[ReplayedTurn],
) -> Result<Cut, &'static str> {
    let later = || (at + 1..saved.len()).filter(|&i| saved[i].kind != PromptKind::Local);
    if is_last_stored(saved, at) {
        return Ok(Cut::Whole);
    }
    let matched = align(saved, replayed);
    let kept = (0..=at).rev().find_map(|i| matched[i].map(|r| (i, r)));
    let dropped = (at + 1..saved.len()).find_map(|i| matched[i].map(|r| (i, r)));
    let unknown = || "Could not find this turn in the agent's history.";
    let gap_from = kept.map_or(0, |(_, r)| r + 1);
    let gap_to = dropped.map_or(replayed.len(), |(_, r)| r);
    let stored = |range: std::ops::Range<usize>| {
        range
            .filter(|&i| saved[i].kind == PromptKind::Prompt && !saved[i].turn.reply.is_empty())
            .count()
    };
    let cut = if gap_from == gap_to {
        gap_from
    } else {
        // Unmatched turns lie around the cut. Place it only when one side has none.
        let before = stored(kept.map_or(0, |(i, _)| i + 1)..at + 1);
        let after = stored(at + 1..dropped.map_or(saved.len(), |(i, _)| i));
        match (before, after) {
            (0, n) if n > 0 => gap_from,
            (n, 0) if n > 0 => gap_to,
            // Turns that got no reply may or may not be stored.
            _ => return Err(unknown()),
        }
    };
    // A command turn has no cursor of its own.
    let command_after = later()
        .take_while(|&i| dropped.is_none_or(|(d, _)| i < d))
        .any(|i| saved[i].kind == PromptKind::Command);
    if command_after {
        return Err(
            "A command such as /compact or /review follows this turn, so the chat cannot be forked here.",
        );
    }
    match replayed.get(cut) {
        None => Ok(Cut::Whole),
        Some(turn) if cut > 0 => turn.before.clone().map(Cut::At).ok_or_else(unknown),
        Some(_) => Err("The agent has no history up to this turn."),
    }
}
