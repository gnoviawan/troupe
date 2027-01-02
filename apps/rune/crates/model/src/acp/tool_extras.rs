//! What a tool call keeps beyond the ported bounds of `clamp` and `tool_call`.
//!
//! - `_meta.terminal_output` (Claude Agent ACP) is the whole output of a command: it replaces
//!   what `terminal_output_delta` chunks built up.
//! - An image the host marked (`_meta["troupe/keepImage"]` on the block) has a budget of its
//!   own, so a screenshot stays a picture. Unmarked images keep the ported bound.

use serde_json::{Value, json};

use super::js;
use super::types::Object;

const TERMINAL_CHARS: usize = 64 * 1024;
const CUT_HEAD: &str = "[termul: tool call content truncated]\n";

/// The marker the host puts on an image block of a tool call.
const KEEP_IMAGE: &str = "troupe/keepImage";
/// Base64 characters of the marked images of one call.
const CALL_IMAGE_CHARS: usize = 12 * 1024 * 1024;
/// Base64 characters of the marked images of one chat. The oldest calls give theirs up.
const CHAT_IMAGE_CHARS: usize = 48 * 1024 * 1024;
const OMITTED: &str = "[termul: oversized tool call content item omitted]";

/// The whole output `incoming` carries, within the bound. The end of a long one stays: it
/// says how the command ended.
pub(super) fn replaced_output(incoming: &Object) -> Option<String> {
    let data = incoming.get("_meta")?.get("terminal_output")?.get("data")?.as_str()?;
    if data.len() <= TERMINAL_CHARS || js::len(data) <= TERMINAL_CHARS {
        return Some(data.to_owned());
    }
    Some(format!("{CUT_HEAD}{}", js::tail(data, TERMINAL_CHARS - CUT_HEAD.len())))
}

/// Take the long replacement out of `_meta`: `terminalOutput` holds it, and a second copy
/// would push the call over its total bound.
pub(super) fn drop_replaced(call: &mut Object) {
    if let Some(Value::Object(meta)) = call.get_mut("_meta")
        && meta.get("terminal_output").and_then(|o| o.get("data")).is_some_and(Value::is_string)
    {
        meta.shift_remove("terminal_output");
    }
}

/// `merged` without the output an empty replacement cleared.
pub(super) fn clear_replaced(merged: &mut Object, cleared: bool) {
    if cleared {
        merged.shift_remove("terminalOutput");
    }
}

fn marked_len(item: &Value) -> Option<usize> {
    let block = item.get("content")?;
    if block.get("_meta")?.get(KEEP_IMAGE)? != &Value::Bool(true)
        || item.get("type")?.as_str()? != "content"
        || block.get("type")?.as_str()? != "image"
    {
        return None;
    }
    block.get("data")?.as_str().map(str::len)
}

fn omitted() -> Value {
    json!({ "type": "content", "content": { "type": "text", "text": OMITTED } })
}

/// The bytes of a call's marked images, held aside while the call is clamped.
#[derive(Default)]
pub(super) struct HeldImages(Vec<(usize, Value)>);

/// Hold the marked images of `call` aside. Those past the call's budget stay in place and
/// meet the usual bound.
pub(super) fn hold_images(call: &mut Object) -> HeldImages {
    let mut held = HeldImages::default();
    let Some(Value::Array(items)) = call.get_mut("content") else { return held };
    let mut used = 0;
    for (at, item) in items.iter_mut().enumerate() {
        let Some(len) = marked_len(item) else { continue };
        if used + len > CALL_IMAGE_CHARS {
            continue;
        }
        used += len;
        held.0.push((at, std::mem::replace(&mut item["content"]["data"], json!(""))));
    }
    held
}

impl HeldImages {
    /// Put the bytes back. A call whose content the clamp dropped has no place for them.
    pub(super) fn restore(self, call: &mut Object) {
        if self.0.is_empty() {
            return;
        }
        let Some(Value::Array(items)) = call.get_mut("content") else { return };
        for (at, data) in self.0 {
            if let Some(item) = items.get_mut(at).filter(|item| marked_len(item) == Some(0)) {
                item["content"]["data"] = data;
            }
        }
    }
}

fn call_images(call: &Object) -> usize {
    call.get("content").and_then(Value::as_array).map_or(0, |items| items.iter().filter_map(marked_len).sum())
}

/// Keep the chat's marked images within their budget, newest calls first. `at` is the call
/// just stored.
pub(super) fn bound_chat_images(calls: &mut [Object], at: usize) {
    if calls.get(at).is_none_or(|call| call_images(call) == 0) {
        return;
    }
    let mut used = call_images(&calls[at]);
    for (n, call) in calls.iter_mut().enumerate().rev() {
        if n == at {
            continue;
        }
        let len = call_images(call);
        if len == 0 {
            continue;
        }
        if used + len <= CHAT_IMAGE_CHARS {
            used += len;
            continue;
        }
        if let Some(Value::Array(items)) = call.get_mut("content") {
            for item in items.iter_mut().filter(|item| marked_len(item).is_some()) {
                *item = omitted();
            }
        }
    }
}

/// `calls` for a snapshot on disk, without the bytes of marked images.
#[must_use]
pub fn without_images(mut calls: Vec<Object>) -> Vec<Object> {
    for call in &mut calls {
        if let Some(Value::Array(items)) = call.get_mut("content") {
            for item in items.iter_mut().filter(|item| marked_len(item).is_some()) {
                *item = omitted();
            }
        }
    }
    calls
}

// Notices of the agent and the trace a compaction leaves. The host records each as a
// finished tool call whose id starts with [`PREFIX`] (`acp::session_trace` in the host), so
// it has a place in the transcript and survives a reload. It is no work of the agent: the
// transcript draws it as a row of its own.


/// How the id of a trace starts: `troupe-trace:<kind>:<id>`.
pub const PREFIX: &str = "troupe-trace:";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TraceKind {
    Info,
    Warning,
    Error,
    Compaction,
    /// A chat went on in a new session of its agent.
    Handoff,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trace {
    pub kind: TraceKind,
    pub title: String,
    /// A notice's detail, or the summary a compaction kept.
    pub detail: String,
    /// The compaction failed.
    pub failed: bool,
}

fn kind(call: &Object) -> Option<TraceKind> {
    let mut id = call.get("toolCallId")?.as_str()?;
    // An agent switch carries the rows of the earlier session over.
    while let Some(spliced) = id.strip_prefix(super::splice::SPLICE_PREFIX) {
        id = spliced.split_once(':')?.1;
    }
    let rest = id.strip_prefix(PREFIX)?;
    if rest.starts_with(super::opencode_sessions::HANDOFF_TRACE) {
        return Some(TraceKind::Handoff);
    }
    match rest.split(':').next()? {
        "info" => Some(TraceKind::Info),
        "warning" => Some(TraceKind::Warning),
        "error" => Some(TraceKind::Error),
        "compaction" => Some(TraceKind::Compaction),
        _ => None,
    }
}

#[must_use]
pub fn is_trace(call: &Object) -> bool {
    kind(call).is_some()
}

#[must_use]
pub fn parse(call: &Object) -> Option<Trace> {
    let kind = kind(call)?;
    let text = |key: &str| call.get(key).and_then(Value::as_str).unwrap_or_default();
    let detail = call
        .get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| item.get("content")?.get("text")?.as_str())
        .collect::<Vec<_>>()
        .join("\n\n");
    Some(Trace {
        kind,
        title: text("title").to_owned(),
        detail: detail.trim().to_owned(),
        failed: text("status") == "failed",
    })
}
