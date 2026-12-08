//! Privacy-safe JSON push payload builder bounded to RFC 8291's 3 KB cap.

use serde::{Deserialize, Serialize};

use super::events::{Event, Kind};

pub const PAYLOAD_VERSION: u32 = 1;
pub const MAX_PAYLOAD_BYTES: usize = 3072;
const VISIBLE_TITLE_MAX_CHARS: usize = 120;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Payload {
    pub v: u32,
    pub event_id: String,
    pub host_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chat_id: Option<String>,
    pub kind: Kind,
    pub url: String,
    pub title: String,
    pub body: String,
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
    let chat_id = match event.kind {
        Kind::DevicePaired => None,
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
        };
        ("Troupe".to_string(), body.to_string())
    } else {
        let title = match event.kind {
            Kind::DevicePaired => "Troupe".to_string(),
            _ => event
                .chat_title
                .as_deref()
                .and_then(sanitize_title)
                .unwrap_or_else(|| "Troupe".to_string()),
        };
        let body = match event.kind {
            Kind::TurnFinished => "Agent finished",
            Kind::PermissionNeeded => "Approval needed",
            Kind::QuestionWaiting => "Question waiting",
            Kind::DevicePaired => "New device paired",
        };
        (title, body.to_string())
    };
    Payload {
        v: PAYLOAD_VERSION,
        event_id: event.id.clone(),
        host_id: host_id.to_string(),
        chat_id,
        kind: event.kind,
        url,
        title,
        body,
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
