//! Prompt history for the chat composer (`composer-history.ts`): ArrowUp and ArrowDown walk the
//! chat's earlier user prompts, the way a shell walks its command history.

use serde_json::Value;

use crate::acp::types::{ChatMessage, Role};

/// Where a browse stands. `index` is the position in the newest-first entry list, or `None`
/// while the user is not browsing; `draft` is the composer text from before the first step,
/// given back when the user walks past the newest entry.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Nav {
    pub index: Option<usize>,
    pub draft: String,
}

/// Which way a key walks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    /// ArrowUp.
    Older,
    /// ArrowDown.
    Newer,
}

/// A handled step: the state after it and what the composer shows next, or `None` when the
/// key is used but the composer keeps its text (ArrowUp on the oldest entry).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub nav: Nav,
    pub text: Option<String>,
}

/// `promptHistoryFromMessages`: the chat's user prompts, newest first. Each joins its text
/// blocks as the message row's Edit does, so pill tokens come back as pills. Prompts without
/// text (an image alone) are skipped, and so is what the host wrote; a
/// prompt sent twice in a row is listed once. `member_chat`: this is a crew member's home chat.
pub fn entries(messages: &[ChatMessage], member_chat: bool) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for message in messages.iter().rev() {
        if message.role != Role::User || crate::crew_posts::not_typed(&message.id, member_chat) {
            continue;
        }
        let text: String = message
            .blocks
            .iter()
            .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
            .map(|b| b.get("text").and_then(Value::as_str).unwrap_or_default())
            .collect();
        // What a message to a teammate answers is not a part of the words.
        let text = if member_chat { crate::crew_via::split(&text).1 } else { text.as_str() };
        if crate::js_trim(text).is_empty() || out.last().is_some_and(|last| last == text) {
            continue;
        }
        out.push(text.to_owned());
    }
    out
}

/// `stepPromptHistory`: one ArrowUp (`Older`) or ArrowDown (`Newer`) step. `None` when the key
/// is not for history, so the editor moves the caret as usual.
pub fn step(nav: &Nav, entries: &[String], direction: Direction, current: &str) -> Option<Step> {
    match (direction, nav.index) {
        (Direction::Older, _) if entries.is_empty() => None,
        (Direction::Older, None) => Some(Step {
            nav: Nav { index: Some(0), draft: current.to_owned() },
            text: Some(entries[0].clone()),
        }),
        (Direction::Older, Some(index)) => {
            let last = entries.len() - 1;
            // The list can shrink while browsing (a chat reload); clamp to the oldest.
            if index > last {
                return Some(Step { nav: Nav { index: Some(last), ..nav.clone() }, text: Some(entries[last].clone()) });
            }
            if index == last {
                return Some(Step { nav: nav.clone(), text: None });
            }
            Some(Step { nav: Nav { index: Some(index + 1), ..nav.clone() }, text: Some(entries[index + 1].clone()) })
        }
        (Direction::Newer, None) => None,
        (Direction::Newer, Some(index)) => {
            let next = index.min(entries.len()).checked_sub(1);
            match next {
                Some(n) if index > 0 => {
                    Some(Step { nav: Nav { index: Some(n), ..nav.clone() }, text: Some(entries[n].clone()) })
                }
                _ => Some(Step { nav: Nav::default(), text: Some(nav.draft.clone()) }),
            }
        }
    }
}

#[cfg(test)]
#[path = "prompt_history_tests.rs"]
mod tests;
