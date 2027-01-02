//! The summary a chat's new OpenCode session starts from. It has the shape
//! and the limits of the handoff summary of an agent switch
//! (`model::acp::handoff` of the Rune client).

use serde_json::Value;

use crate::acp::session_payload::{MaterializedChatMessage, MaterializedToolCallSummary};

const MAX_TURNS: usize = 12;
const MAX_BODY: usize = 4000;
const MAX_FRAGMENT: usize = 200;
const TRUNCATED: &str = "[… summary truncated …]";
const HEADER: &str = "# Conversation handoff";
const PREAMBLE: &str = "You are taking over a conversation previously handled by OpenCode. Summary of the prior conversation:";

#[derive(Default)]
struct Turn {
    user: Option<String>,
    lines: Vec<String>,
}

impl Turn {
    fn text(&self) -> String {
        self.user
            .iter()
            .map(|user| format!("User: {user}"))
            .chain(self.lines.iter().cloned())
            .collect::<Vec<_>>()
            .join("\n")
    }
}

fn len(text: &str) -> usize {
    text.chars().count()
}

fn fragment(text: &str) -> String {
    let clean: String = text
        .chars()
        .filter(|c| !matches!(c, '\u{e000}'..='\u{e007}' | '\u{1f}' | '\u{2007}'))
        .collect();
    let line = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(MAX_FRAGMENT) {
        Some((cut, _)) => format!("{}…", &line[..cut]),
        None => line,
    }
}

fn is_text(block: &Value) -> bool {
    block["type"] == "text"
}

fn words(message: &MaterializedChatMessage) -> String {
    let all: String = message
        .blocks
        .iter()
        .filter(|block| is_text(block))
        .filter_map(|block| block["text"].as_str())
        .collect();
    fragment(&all)
}

fn tool_line(call: &MaterializedToolCallSummary) -> Option<String> {
    if call.kind == "think" || crate::acp::session_trace::is_trace(&call.tool_call_id) {
        return None;
    }
    let verb = match call.kind.as_str() {
        "read" => "Read",
        "edit" => "Edited",
        "delete" => "Deleted",
        "move" => "Moved",
        "search" => "Searched",
        "execute" => "Ran",
        "fetch" => "Fetched",
        "switch_mode" => "Switched mode",
        _ => "",
    };
    let what = call
        .title
        .as_deref()
        .filter(|title| !title.trim().is_empty())
        .or_else(|| call.locations.first().map(|at| at.path.as_str()))?;
    let line = fragment(&format!("{verb} {what}"));
    (!line.is_empty()).then(|| format!("- {line}"))
}

enum Item {
    User(Option<String>),
    Line(String),
}

fn turns(messages: &[MaterializedChatMessage], tools: &[MaterializedToolCallSummary]) -> Vec<Turn> {
    let mut items: Vec<(u64, Item)> = Vec::new();
    for message in messages {
        let said = words(message);
        match message.role {
            "user" => {
                let attached = message.blocks.iter().any(|block| !is_text(block));
                let user = match (said.is_empty(), attached) {
                    (false, _) => Some(said),
                    (true, true) => Some("[shared an attachment]".to_string()),
                    (true, false) => None,
                };
                items.push((message.seq, Item::User(user)));
            }
            "agent" if !said.is_empty() => {
                items.push((message.seq, Item::Line(format!("Agent: {said}"))));
            }
            _ => {}
        }
    }
    items.extend(
        tools
            .iter()
            .filter_map(|call| Some((call.seq, Item::Line(tool_line(call)?)))),
    );
    items.sort_by_key(|(seq, _)| *seq);
    let mut turns: Vec<Turn> = Vec::new();
    for (_, item) in items {
        match item {
            Item::User(user) => turns.push(Turn {
                user,
                lines: Vec::new(),
            }),
            Item::Line(line) => {
                if turns.is_empty() {
                    turns.push(Turn::default());
                }
                if let Some(turn) = turns.last_mut() {
                    turn.lines.push(line);
                }
            }
        }
    }
    turns.retain(|turn| turn.user.is_some() || !turn.lines.is_empty());
    turns
}

/// Over the limit, the front and the first user line stay, then as many of
/// the newest lines as fit.
fn fit(front: &[String], sections: &[String]) -> String {
    let whole = [front, sections].concat().join("\n\n");
    if len(&whole) <= MAX_BODY {
        return whole;
    }
    let lines: Vec<&str> = sections.iter().flat_map(|s| s.split('\n')).collect();
    let first = lines.iter().position(|line| line.starts_with("User: "));
    let mut pinned: Vec<&str> = front.iter().map(String::as_str).collect();
    pinned.extend(first.map(|at| lines[at]));
    let pinned = pinned.join("\n");
    let rest: Vec<&str> = lines
        .iter()
        .enumerate()
        .filter(|(at, _)| Some(*at) != first)
        .map(|(_, line)| *line)
        .collect();
    let mut used = len(&pinned) + len(TRUNCATED) + 1;
    let mut kept = Vec::new();
    for line in rest.iter().rev() {
        used += len(line) + 1;
        if used > MAX_BODY {
            break;
        }
        kept.push(*line);
    }
    let mut out = vec![pinned.as_str()];
    if kept.len() < rest.len() {
        out.push(TRUNCATED);
    }
    out.extend(kept.into_iter().rev());
    out.join("\n")
}

/// The summary of a transcript, or `None` when it holds nothing to tell.
pub(super) fn summary(
    messages: &[MaterializedChatMessage],
    tools: &[MaterializedToolCallSummary],
) -> Option<String> {
    let turns = turns(messages, tools);
    if turns.is_empty() {
        return None;
    }
    let from = turns.len().saturating_sub(MAX_TURNS);
    let mut front = Vec::new();
    if from > 0 {
        let anchor = turns
            .iter()
            .position(|turn| turn.user.is_some())
            .filter(|at| *at < from)
            .and_then(|at| turns[at].user.as_ref());
        front.extend(anchor.map(|user| format!("User: {user}")));
        let dropped = from - usize::from(anchor.is_some());
        if dropped > 0 {
            let plural = if dropped == 1 { "" } else { "s" };
            front.push(format!("[… {dropped} earlier turn{plural} omitted …]"));
        }
    }
    let sections: Vec<String> = turns[from..].iter().map(Turn::text).collect();
    Some(format!(
        "{HEADER}\n\n{PREAMBLE}\n\n{}",
        fit(&front, &sections)
    ))
}

/// `summary` without its framing.
pub(super) fn body(summary: &str) -> &str {
    summary
        .strip_prefix(HEADER)
        .and_then(|rest| rest.trim_start().strip_prefix(PREAMBLE))
        .map_or(summary, str::trim_start)
}

#[cfg(test)]
#[path = "opencode_handoff_tests.rs"]
mod tests;
