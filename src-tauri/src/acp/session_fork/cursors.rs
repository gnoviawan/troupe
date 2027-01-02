//! Finds the cursor Claude keeps before a user message of Troupe's history.
//!
//! Troupe names a prompt by its own turn id and Claude by a uuid of its own,
//! so the two lists of prompts are lined up. The ids of the replies and tool
//! calls that follow a prompt are the same on both sides and decide first.
//! Between those, the text decides, and then the place, where nothing speaks
//! against it.

use std::collections::{HashMap, HashSet};

use serde_json::Value;

use crate::acp::host_mcp::contract::without_notes;
use crate::acp::session_persistence::{is_subagent_chunk, PersistedEventRecord};

/// How much of a prompt's text is compared.
const COMPARED_CHARS: usize = 2000;
/// The most pairs one stretch between two sure matches is searched for.
const MAX_CELLS: usize = 250_000;

/// One user message and what followed it up to the next one.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Turn {
    /// The text blocks, without whitespace.
    text: String,
    /// The first text block, without whitespace.
    first: String,
    /// The ids of the replies, thoughts and tool calls after it.
    after: Vec<String>,
    /// A slash command, which Claude may not keep.
    command: bool,
    /// Claude Code's own note that a turn was stopped.
    stopped: bool,
}

impl Turn {
    fn add_block(&mut self, block: &Value) {
        if block.get("type").and_then(Value::as_str) != Some("text") {
            return;
        }
        let raw = without_notes(
            block
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or_default(),
        );
        let raw = raw.trim();
        // The adapter adds the content of an attached file this way.
        if raw.is_empty() || raw.starts_with("<context ref=\"") {
            return;
        }
        let squeezed: String = raw.chars().filter(|c| !c.is_whitespace()).collect();
        if self.text.is_empty() {
            self.stopped = raw.starts_with("[Request interrupted by user");
            self.command = raw.starts_with('/') && !raw[1..].starts_with(char::is_whitespace);
            self.first = squeezed.chars().take(COMPARED_CHARS).collect();
        }
        let room = COMPARED_CHARS.saturating_sub(self.text.chars().count());
        self.text.extend(squeezed.chars().take(room));
    }

    fn add_after(&mut self, kind: &str, id: Option<&str>) {
        let Some(id) = id.filter(|id| !id.is_empty()) else {
            return;
        };
        let key = format!("{kind}:{id}");
        if self.after.last() != Some(&key) {
            self.after.push(key);
        }
    }
}

/// A user message of Troupe's history.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SavedTurn {
    /// The id clients know the message by (`session_payload`).
    pub(crate) id: String,
    pub(crate) seq: u64,
    pub(crate) steered: bool,
    turn: Turn,
}

fn text_at<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

/// The user messages of a seq-sorted log.
pub(crate) fn saved_turns(records: &[PersistedEventRecord]) -> Vec<SavedTurn> {
    let mut turns: Vec<SavedTurn> = Vec::new();
    for record in records {
        let payload = &record.payload;
        match record.type_.as_str() {
            "user_prompt" | "user_steer" => {
                let steered = record.type_ == "user_steer";
                let (key, named, unnamed) = if steered {
                    ("steerId", "steer", "steer")
                } else {
                    ("turnId", "turn", "user")
                };
                let id = match text_at(payload, key).filter(|id| !id.is_empty()) {
                    Some(id) => format!("{named}:{id}"),
                    None => format!("{unnamed}:seq-{}", record.seq),
                };
                let mut turn = Turn::default();
                let blocks = payload.get("content").and_then(Value::as_array);
                for block in blocks.into_iter().flatten() {
                    turn.add_block(block);
                }
                turns.push(SavedTurn {
                    id,
                    seq: record.seq,
                    steered,
                    turn,
                });
            }
            "message_chunk" if !is_subagent_chunk(payload) => {
                if let Some(last) = turns.last_mut() {
                    last.turn.add_after("m", text_at(payload, "messageId"));
                }
            }
            "tool_call" => {
                let call = &payload["toolCall"];
                let child = call.pointer("/_meta/claudeCode/parentToolUseId").is_some();
                if let (Some(last), false) = (turns.last_mut(), child) {
                    last.turn.add_after("t", text_at(call, "toolCallId"));
                }
            }
            _ => {}
        }
    }
    turns
}

/// A user message Claude replayed.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct ReplayedTurn {
    message_id: Option<String>,
    pub(crate) cursor: Option<String>,
    turn: Turn,
}

#[cfg(test)]
impl ReplayedTurn {
    pub(super) fn text(&self) -> &str {
        &self.turn.text
    }
}

/// What a replay of one session showed.
#[derive(Debug, Default)]
pub(crate) struct Replay {
    turns: Vec<ReplayedTurn>,
    cursors: HashMap<String, String>,
    /// The last update was a chunk of the last user message.
    in_user: bool,
}

impl Replay {
    pub(crate) fn push(&mut self, update: &Value) {
        let kind = text_at(update, "sessionUpdate").unwrap_or_default();
        if kind == "cursor_update" {
            // It may come before or after the message it names.
            let anchor = &update["anchor"];
            let forks = update
                .pointer("/capabilities/fork")
                .is_some_and(Value::is_object);
            if forks
                && text_at(anchor, "type") == Some("user_message")
                && text_at(anchor, "position") == Some("before")
            {
                if let (Some(message), Some(cursor)) =
                    (text_at(anchor, "messageId"), text_at(update, "cursorId"))
                {
                    self.cursors.insert(message.to_string(), cursor.to_string());
                }
            }
            return;
        }
        if update
            .pointer("/_meta/claudeCode/parentToolUseId")
            .is_some_and(|id| !id.is_null())
        {
            return;
        }
        match kind {
            "user_message_chunk" => {
                let id = text_at(update, "messageId").map(str::to_owned);
                let goes_on =
                    self.in_user && self.turns.last().is_some_and(|last| last.message_id == id);
                if !goes_on {
                    self.turns.push(ReplayedTurn {
                        message_id: id,
                        ..Default::default()
                    });
                }
                if let Some(last) = self.turns.last_mut() {
                    last.turn.add_block(&update["content"]);
                }
                self.in_user = true;
            }
            "agent_message_chunk" | "agent_thought_chunk" => {
                self.in_user = false;
                if let Some(last) = self.turns.last_mut() {
                    last.turn.add_after("m", text_at(update, "messageId"));
                }
            }
            "tool_call" => {
                self.in_user = false;
                if let Some(last) = self.turns.last_mut() {
                    last.turn.add_after("t", text_at(update, "toolCallId"));
                }
            }
            "compaction_update" => self.in_user = false,
            _ => {}
        }
    }

    pub(crate) fn finish(self) -> Vec<ReplayedTurn> {
        let mut turns: Vec<ReplayedTurn> = Vec::with_capacity(self.turns.len());
        for mut turn in self.turns {
            if turn.turn.stopped {
                if let Some(before) = turns.last_mut() {
                    before.turn.after.append(&mut turn.turn.after);
                }
                continue;
            }
            turn.cursor = turn
                .message_id
                .as_ref()
                .and_then(|id| self.cursors.get(id).cloned());
            turns.push(turn);
        }
        turns
    }
}

/// Why no cursor was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NoCursor {
    /// Claude has nothing before this message.
    First,
    /// Claude did not keep this message, or it cannot be told apart.
    Unknown,
}

/// The cursor before `saved[target]`.
pub(crate) fn cursor_before(
    saved: &[SavedTurn],
    replayed: &[ReplayedTurn],
    target: usize,
) -> Result<String, NoCursor> {
    let left: Vec<&Turn> = saved.iter().map(|saved| &saved.turn).collect();
    let right: Vec<&Turn> = replayed.iter().map(|replayed| &replayed.turn).collect();
    let at = align(&left, &right)
        .get(target)
        .copied()
        .flatten()
        .ok_or(NoCursor::Unknown)?;
    match &replayed[at].cursor {
        Some(cursor) => Ok(cursor.clone()),
        None if at == 0 => Err(NoCursor::First),
        None => Err(NoCursor::Unknown),
    }
}

/// For each turn of `left`, the turn of `right` that is the same.
fn align(left: &[&Turn], right: &[&Turn]) -> Vec<Option<usize>> {
    let mut pairs = vec![None; left.len()];
    let sure = sure_pairs(left, right);
    let (mut l, mut r) = (0, 0);
    let mut bounded = false;
    for &(next_l, next_r) in &sure {
        fill_gap(left, right, (l, next_l), (r, next_r), true, &mut pairs);
        pairs[next_l] = Some(next_r);
        (l, r) = (next_l + 1, next_r + 1);
        bounded = true;
    }
    fill_gap(
        left,
        right,
        (l, left.len()),
        (r, right.len()),
        bounded,
        &mut pairs,
    );
    pairs
}

/// The turn each id belongs to; `None` for an id of several turns.
fn owners<'a>(turns: &[&'a Turn]) -> HashMap<&'a str, Option<usize>> {
    let mut owners = HashMap::new();
    for (at, turn) in turns.iter().enumerate() {
        for id in &turn.after {
            owners
                .entry(id.as_str())
                .and_modify(|owner| {
                    if *owner != Some(at) {
                        *owner = None;
                    }
                })
                .or_insert(Some(at));
        }
    }
    owners
}

/// The pairs that share ids, in order on both sides. Where they cross, the
/// longest run that does not cross is kept.
fn sure_pairs(left: &[&Turn], right: &[&Turn]) -> Vec<(usize, usize)> {
    let (mine, theirs) = (owners(left), owners(right));
    let mut found = Vec::new();
    for (at, turn) in left.iter().enumerate() {
        let mut votes: HashMap<usize, usize> = HashMap::new();
        let ids: HashSet<&str> = turn.after.iter().map(String::as_str).collect();
        for id in ids {
            if mine.get(id) == Some(&Some(at)) {
                if let Some(Some(other)) = theirs.get(id) {
                    *votes.entry(*other).or_default() += 1;
                }
            }
        }
        // Work Claude did on its own may sit in another turn on one side.
        // The most shared ids win, then the earliest turn.
        if let Some((other, _)) = votes
            .into_iter()
            .max_by_key(|(other, count)| (*count, std::cmp::Reverse(*other)))
        {
            found.push((at, other));
        }
    }
    longest_rising(&found)
}

/// The longest run of `pairs` (rising on the left) that rises on the right.
fn longest_rising(pairs: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut tails: Vec<usize> = Vec::new();
    let mut before = vec![None; pairs.len()];
    for (at, (_, right)) in pairs.iter().enumerate() {
        let place = tails.partition_point(|&tail| pairs[tail].1 < *right);
        before[at] = place.checked_sub(1).map(|p| tails[p]);
        if place == tails.len() {
            tails.push(at);
        } else {
            tails[place] = at;
        }
    }
    let mut run = Vec::with_capacity(tails.len());
    let mut next = tails.last().copied();
    while let Some(at) = next {
        run.push(pairs[at]);
        next = before[at];
    }
    run.reverse();
    run
}

fn likeness(a: &Turn, b: &Turn) -> u32 {
    if a.text.is_empty() || b.text.is_empty() {
        // Messages of attachments alone look alike.
        return if a.text.is_empty() && b.text.is_empty() {
            2
        } else {
            0
        };
    }
    if a.text == b.text {
        return 4;
    }
    if a.first == b.first || a.text.starts_with(&b.first) || b.text.starts_with(&a.first) {
        return 3;
    }
    // A handoff or a guard stands before the text on one side.
    let (short, long) = if a.text.len() < b.text.len() {
        (&a.text, &b.text)
    } else {
        (&b.text, &a.text)
    };
    if short.chars().count() >= 8 && long.contains(short.as_str()) {
        return 2;
    }
    0
}

/// Pairs the turns between two sure pairs.
fn fill_gap(
    left: &[&Turn],
    right: &[&Turn],
    (l0, l1): (usize, usize),
    (r0, r1): (usize, usize),
    bounded: bool,
    pairs: &mut [Option<usize>],
) {
    let (n, m) = (l1 - l0, r1 - r0);
    if n == 0 || m == 0 {
        return;
    }
    let matched = if n.saturating_mul(m) <= MAX_CELLS {
        best_matches(&left[l0..l1], &right[r0..r1])
    } else {
        Vec::new()
    };
    let (mut l, mut r) = (0, 0);
    let mut inside = bounded || !matched.is_empty();
    for (i, j) in matched.into_iter().chain([(n, m)]) {
        fill_by_place(
            &left[l0..l1],
            &right[r0..r1],
            (l, i),
            (r, j),
            inside,
            |a, b| {
                pairs[l0 + a] = Some(r0 + b);
            },
        );
        if i < n {
            pairs[l0 + i] = Some(r0 + j);
        }
        (l, r) = (i + 1, j + 1);
        inside = true;
    }
}

/// The rising pairs with the most likeness in all.
fn best_matches(left: &[&Turn], right: &[&Turn]) -> Vec<(usize, usize)> {
    let (n, m) = (left.len(), right.len());
    let width = m + 1;
    let mut best = vec![0u32; (n + 1) * width];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            let like = likeness(left[i], right[j]);
            let take = if like > 0 {
                like + best[(i + 1) * width + j + 1]
            } else {
                0
            };
            best[i * width + j] = take
                .max(best[(i + 1) * width + j])
                .max(best[i * width + j + 1]);
        }
    }
    let (mut i, mut j, mut out) = (0, 0, Vec::new());
    while i < n && j < m {
        let like = likeness(left[i], right[j]);
        let here = best[i * width + j];
        if like > 0 && here == like + best[(i + 1) * width + j + 1] {
            out.push((i, j));
            i += 1;
            j += 1;
        } else if here == best[(i + 1) * width + j] {
            i += 1;
        } else {
            j += 1;
        }
    }
    out
}

/// Turns whose text differs on both sides (Troupe kept other words than it
/// sent) pair by place, when as many are left on each side and a match
/// nearby shows that the two lists are the same conversation.
fn fill_by_place(
    left: &[&Turn],
    right: &[&Turn],
    (l0, l1): (usize, usize),
    (r0, r1): (usize, usize),
    trusted: bool,
    mut pair: impl FnMut(usize, usize),
) {
    if !trusted || l0 == l1 {
        return;
    }
    let mut mine: Vec<usize> = (l0..l1).collect();
    if mine.len() > r1 - r0 {
        mine.retain(|&i| !left[i].command);
    }
    if mine.len() != r1 - r0 {
        return;
    }
    for (i, j) in mine.into_iter().zip(r0..r1) {
        if left[i].command == right[j].command {
            pair(i, j);
        }
    }
}

#[cfg(test)]
#[path = "cursors_tests.rs"]
mod tests;
