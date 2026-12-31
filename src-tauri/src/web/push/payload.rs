//! Privacy-safe JSON push payload builder bounded to RFC 8291's 3 KB cap.

use serde::{Deserialize, Serialize};
use troupe_crew_words::notices::Says;

use super::events::{Event, Kind, TurnEnd};

pub const PAYLOAD_VERSION: u32 = 1;
pub const MAX_PAYLOAD_BYTES: usize = 3072;
const VISIBLE_TITLE_MAX_CHARS: usize = 120;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Action {
    pub action: String,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Payload {
    pub v: u32,
    pub event_id: String,
    pub host_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chat_id: Option<String>,
    pub kind: Kind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<TurnEnd>,
    pub url: String,
    pub title: String,
    pub body: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actions: Option<Vec<Action>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub answer_token: Option<String>,
}

/// Build a same-origin relative path strictly from host-owned ids.
pub fn relative_url(chat_id: Option<&str>) -> String {
    match chat_id.filter(|id| !id.is_empty()) {
        Some(id) => format!("/?chat={}", percent_encode_query_value(id)),
        None => "/".to_string(),
    }
}

fn percent_encode_query_value(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            use std::fmt::Write;
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

pub(crate) fn sanitize_title(raw: &str) -> Option<String> {
    let mut collapsed = String::with_capacity(raw.len().min(VISIBLE_TITLE_MAX_CHARS * 4));
    let mut char_count = 0usize;
    let mut pending_space = false;
    let mut truncated = false;
    for ch in raw.chars() {
        if ch.is_control() || ch.is_whitespace() {
            if char_count > 0 {
                pending_space = true;
            }
            continue;
        }
        if pending_space {
            if char_count == VISIBLE_TITLE_MAX_CHARS {
                truncated = true;
                break;
            }
            collapsed.push(' ');
            char_count += 1;
            pending_space = false;
        }
        if char_count == VISIBLE_TITLE_MAX_CHARS {
            truncated = true;
            break;
        }
        collapsed.push(ch);
        char_count += 1;
    }
    if char_count == 0 {
        return None;
    }
    if !truncated {
        return Some(collapsed);
    }
    collapsed.pop();
    collapsed.push('…');
    Some(collapsed)
}

pub fn build(host_id: &str, event: &Event, hide_content: bool) -> Payload {
    build_with_answer(host_id, event, hide_content, None, false)
}

/// Build the payload with a per-device answer credential. The fixed action
/// labels are present exactly when the token is; devices without the approve
/// capability receive the same notification without either field.
pub fn build_with_answer(
    host_id: &str,
    event: &Event,
    hide_content: bool,
    answer_token: Option<String>,
    include_approve: bool,
) -> Payload {
    let answer_token = answer_token.filter(|_| event.kind == Kind::PermissionNeeded);
    let chat_id = match event.kind {
        Kind::DevicePaired | Kind::DeviceChangesRequested => None,
        _ => event
            .chat
            .as_deref()
            .filter(|id| !id.is_empty())
            .map(str::to_owned),
    };
    let url = relative_url(chat_id.as_deref());
    let (title, body) = if hide_content {
        let body = match event.kind {
            Kind::TurnFinished => "An agent finished",
            Kind::PermissionNeeded | Kind::QuestionWaiting => "An agent needs you",
            Kind::DevicePaired => "New device paired",
            Kind::DeviceChangesRequested => "A device wants to make changes",
        };
        ("Troupe".to_string(), body.to_string())
    } else {
        let title = match event.kind {
            Kind::DevicePaired | Kind::DeviceChangesRequested => "Troupe".to_string(),
            _ => event
                .chat_title
                .as_deref()
                .and_then(sanitize_title)
                .unwrap_or_else(|| "Troupe".to_string()),
        };
        let body = match event.kind {
            Kind::TurnFinished => "Agent finished".to_string(),
            Kind::PermissionNeeded => event
                .permission
                .as_ref()
                .and_then(|permission| {
                    let tool = permission.tool_title.as_ref();
                    let needed = tool.map(|tool| format!("Approval needed: {tool}"));
                    permission.look_first.clone().or(needed)
                })
                .unwrap_or_else(|| "Approval needed".to_string()),
            Kind::QuestionWaiting => "Question waiting".to_string(),
            Kind::DevicePaired => "New device paired".to_string(),
            Kind::DeviceChangesRequested => match event.chat_title.as_deref().and_then(sanitize_title) {
                Some(device) => format!("{device} wants to make changes"),
                None => "A device wants to make changes".to_string(),
            },
        };
        (title, body)
    };
    Payload {
        v: PAYLOAD_VERSION,
        event_id: event.id.clone(),
        host_id: host_id.to_string(),
        chat_id,
        kind: event.kind,
        end: event.end.map(TurnEnd::in_a_push),
        url,
        title,
        body,
        actions: answer_token.as_ref().map(|_| {
            let mut actions = Vec::new();
            if include_approve {
                actions.push(Action {
                    action: "approve".to_string(),
                    title: "Approve".to_string(),
                });
            }
            actions.push(Action {
                action: "reject".to_string(),
                title: "Reject".to_string(),
            });
            actions
        }),
        answer_token,
    }
}

fn truncate_field_to_fit(
    payload: &mut Payload,
    max_bytes: usize,
    is_body: bool,
) -> Result<Option<Vec<u8>>, &'static str> {
    let original = if is_body {
        std::mem::take(&mut payload.body)
    } else {
        std::mem::take(&mut payload.title)
    };
    let empty_bytes = serde_json::to_vec(payload).map_err(|_| "PUSH_PAYLOAD_ENCODE")?;
    if empty_bytes.len() > max_bytes {
        return Ok(None);
    }
    let boundaries: Vec<usize> = original.char_indices().map(|(idx, _)| idx).collect();
    if boundaries.is_empty() {
        return Ok(Some(empty_bytes));
    }
    let mut low = 0usize;
    let mut high = boundaries.len();
    let mut best_bytes = empty_bytes;
    let mut best_text = String::new();
    while low <= high {
        let mid = low + (high - low) / 2;
        let candidate = if mid == 0 {
            String::new()
        } else if mid == boundaries.len() {
            original.clone()
        } else {
            let mut s = original[..boundaries[mid]].to_string();
            s.push('…');
            s
        };
        if is_body {
            payload.body = candidate.clone();
        } else {
            payload.title = candidate.clone();
        }
        let encoded = serde_json::to_vec(payload).map_err(|_| "PUSH_PAYLOAD_ENCODE")?;
        if encoded.len() <= max_bytes {
            best_bytes = encoded;
            best_text = candidate;
            if mid == boundaries.len() {
                break;
            }
            low = mid + 1;
        } else if mid == 0 {
            break;
        } else {
            high = mid - 1;
        }
    }
    if is_body {
        payload.body = best_text;
    } else {
        payload.title = best_text;
    }
    Ok(Some(best_bytes))
}

/// Serialize `payload` to JSON guaranteed to stay within `max_bytes` by
/// truncating `body` and then `title` on UTF-8 boundaries when necessary.
pub fn encode_bounded(mut payload: Payload, max_bytes: usize) -> Result<Vec<u8>, &'static str> {
    let bytes = serde_json::to_vec(&payload).map_err(|_| "PUSH_PAYLOAD_ENCODE")?;
    if bytes.len() <= max_bytes {
        return Ok(bytes);
    }
    if let Some(fitted) = truncate_field_to_fit(&mut payload, max_bytes, true)? {
        return Ok(fitted);
    }
    if let Some(fitted) = truncate_field_to_fit(&mut payload, max_bytes, false)? {
        return Ok(fitted);
    }
    Err("PUSH_PAYLOAD_TOO_LARGE")
}

pub fn encode(host_id: &str, event: &Event, hide_content: bool) -> Result<Vec<u8>, &'static str> {
    encode_bounded(build(host_id, event, hide_content), MAX_PAYLOAD_BYTES)
}

/// [`encode_saying`] with the words of its kind.
pub fn encode_with_answer(
    host_id: &str,
    event: &Event,
    hide_content: bool,
    mint: impl Fn(bool) -> Option<String>,
) -> Result<Vec<u8>, &'static str> {
    encode_saying(host_id, event, hide_content, None, mint)
}

/// Encode a push that says what `says` has for this device, or else the words of
/// its kind. A permission push gets answer actions. `mint` issues the token for
/// the offered choices: `mint(true)` may approve or reject, `mint(false)` may
/// only reject. Approve is offered only when the notification shows, in full,
/// the tool it would approve; hidden content, a request without a tool title,
/// a title [`sanitize_title`] cut short, words that leave something out
/// ([`Says::is_all`]), a body cut to fit the cap and a request that needs a
/// screen get Reject alone.
pub fn encode_saying(
    host_id: &str,
    event: &Event,
    hide_content: bool,
    says: Option<&Says>,
    mint: impl Fn(bool) -> Option<String>,
) -> Result<Vec<u8>, &'static str> {
    let payload = |token: Option<String>, include_approve: bool| {
        let payload = build_with_answer(host_id, event, hide_content, token, include_approve);
        match says {
            Some(says) => Payload {
                body: says.on(hide_content).to_string(),
                ..payload
            },
            None => payload,
        }
    };
    let without_answer = || encode_bounded(payload(None, false), MAX_PAYLOAD_BYTES);
    let Some(permission) = event
        .permission
        .as_ref()
        .filter(|_| event.kind == Kind::PermissionNeeded)
    else {
        return without_answer();
    };
    // A cut title always ends in an ellipsis. One that ends so by itself is
    // treated the same: what it leaves out is not on show either.
    let whole_title = permission
        .tool_title
        .as_deref()
        .is_some_and(|title| !title.ends_with('…'));
    let is_all = whole_title && says.is_none_or(|says| says.is_all);
    if !hide_content && is_all && permission.look_first.is_none() {
        if let Some(token) = mint(true) {
            let bytes = serde_json::to_vec(&payload(Some(token), true))
                .map_err(|_| "PUSH_PAYLOAD_ENCODE")?;
            if bytes.len() <= MAX_PAYLOAD_BYTES {
                return Ok(bytes);
            }
        }
    }
    let Some(token) = mint(false) else {
        return without_answer();
    };
    match encode_bounded(payload(Some(token), false), MAX_PAYLOAD_BYTES) {
        Err("PUSH_PAYLOAD_TOO_LARGE") => without_answer(),
        encoded => encoded,
    }
}
