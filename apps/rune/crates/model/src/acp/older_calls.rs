//! The tool calls of an older transcript page (`older-tool-calls.ts`). A page
//! of the host carries the calls between its messages; scroll-up lands them
//! with those messages, and trimming the page away takes them along.

use std::collections::BTreeSet;

use serde_json::Value;

use super::State;
use super::history_install::project_page_calls;
use super::js;
use super::types::{ChatMessage, Object};
use super::window::{MAX_LIVE_TOOL_CALLS, file_change_summary};

fn is_summary(call: &Object) -> bool {
    call.get("restoredSummary").is_some_and(js::truthy)
}

fn id_of(call: &Object) -> &str {
    call.get("toolCallId").and_then(Value::as_str).unwrap_or_default()
}

/// How many calls `calls` holds above the live bound.
fn over_bound(calls: &[Object]) -> usize {
    calls.iter().filter(|call| !is_summary(call)).count().saturating_sub(MAX_LIVE_TOOL_CALLS)
}

impl State {
    /// `trimSessionToolCalls`' bound: the live one plus what scroll-up holds.
    pub(super) fn tool_call_bound(&self, session_id: &str) -> usize {
        MAX_LIVE_TOOL_CALLS + self.book.backfill_calls.get(session_id).copied().unwrap_or(0)
    }

    /// `pageToolCalls`: the page's calls from `from`, the seq of its oldest
    /// shown message, up to `before`, where the window starts.
    pub(super) fn page_tool_calls(&mut self, payload: &Value, from: Option<f64>, before: f64) -> Vec<Object> {
        let Some(from) = from else { return Vec::new() };
        let mut calls = project_page_calls(self, payload);
        calls.retain(|call| js::finite(call.get("seq")).is_some_and(|seq| seq >= from && seq < before));
        calls
    }

    /// `prependToolCalls`: a call the window shows stays as it is; one it kept
    /// only as a file-change summary becomes its card.
    pub(super) fn prepend_tool_calls(&mut self, session_id: &str, mut page: Vec<Object>) {
        let shown: BTreeSet<&str> = self
            .tool_calls
            .get(session_id)
            .into_iter()
            .flatten()
            .filter(|call| !is_summary(call))
            .map(id_of)
            .collect();
        page.retain(|call| !shown.contains(id_of(call)));
        if page.is_empty() {
            return;
        }
        let added: BTreeSet<String> = page.iter().map(|call| id_of(call).to_owned()).collect();
        let calls = self.tool_calls.entry(session_id.to_owned()).or_default();
        page.extend(calls.drain(..).filter(|call| !added.contains(id_of(call))));
        *calls = page;
        let held = over_bound(calls);
        self.book.backfill_calls.insert(session_id.to_owned(), held);
    }

    /// `dropCallsBefore`: the window dropped its messages before its head. A
    /// dropped turn takes its calls along, except a subagent and its calls, and
    /// a file change, which stays as its summary.
    pub(super) fn drop_calls_before_head(&mut self, session_id: &str) {
        let head = self.messages.get(session_id).and_then(|list| list.first());
        let from = head.and_then(|head: &ChatMessage| head.seq);
        let Some(calls) = self.tool_calls.get(session_id) else { return };
        let Some(from) = from else { return };
        let outside = |call: &Object| {
            js::finite(call.get("seq")).is_some_and(|seq| seq < from)
                && matches!(call.get("status").and_then(Value::as_str), Some("completed" | "failed"))
                && !is_summary(call)
                && !call.contains_key("subagent")
                && !call.contains_key("parentToolCallId")
        };
        let kept: Vec<Object> = calls
            .iter()
            .filter_map(|call| if outside(call) { file_change_summary(call) } else { Some(call.clone()) })
            .collect();
        let held = over_bound(&kept);
        self.book.backfill_calls.insert(session_id.to_owned(), held);
        self.tool_calls.insert(session_id.to_owned(), kept);
    }
}
