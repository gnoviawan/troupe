//! A chat in its own window (`#/popout/c/<sessionId>`), the same address the React
//! web client opens. The id is opaque: a slash stays, an empty id does not, and a
//! bad percent-encoding is not an id. The window name is `encodeURIComponent` of
//! the id, so two ids never share a browser window.

use crate::js_trim;

/// Hash prefix of a thread window.
pub const HASH_PREFIX: &str = "#/popout/c/";
/// `window.open` target prefix. One named window per chat.
pub const NAME_PREFIX: &str = "troupe-chat-";
/// Saved content size and outer position (`localStorage`), shared with the React client.
pub const BOUNDS_KEY: &str = "termul.threadWindow.bounds";

pub const DEFAULT_WIDTH: i32 = 720;
pub const DEFAULT_HEIGHT: i32 = 860;
pub const MIN_WIDTH: i32 = 320;
pub const MIN_HEIGHT: i32 = 360;
pub const CASCADE: i32 = 48;

/// A saved content size and the window's outer position.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bounds {
    pub width: i32,
    pub height: i32,
    pub left: i32,
    pub top: i32,
}

/// The screen area `window.open` must stay inside.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScreenArea {
    pub avail_width: i32,
    pub avail_height: i32,
    pub avail_left: i32,
    pub avail_top: i32,
}

/// The session a thread-window hash names, or none.
#[must_use]
pub fn session_of(hash: &str) -> Option<String> {
    let raw = crate::chat_route::hash_path(hash).strip_prefix("/popout/c/")?;
    if raw.is_empty() {
        return None;
    }
    let id = decode_strict(raw)?;
    (!js_trim(&id).is_empty()).then_some(id)
}

/// The hash of `session_id`.
#[must_use]
pub fn hash_of(session_id: &str) -> String {
    format!("{HASH_PREFIX}{}", encode_uri_component(session_id))
}

/// The browser window name of `session_id`. The same id always returns the same name.
#[must_use]
pub fn window_name(session_id: &str) -> String {
    format!("{NAME_PREFIX}{}", encode_uri_component(session_id))
}

/// `window.open` features: the saved content size, else the default, kept on screen.
#[must_use]
pub fn popup_features(
    saved: Option<Bounds>,
    opener_x: i32,
    opener_y: i32,
    screen: ScreenArea,
) -> String {
    let width = clamp(
        saved.map(|b| b.width).unwrap_or(DEFAULT_WIDTH),
        MIN_WIDTH,
        screen.avail_width,
    );
    let height = clamp(
        saved.map(|b| b.height).unwrap_or(DEFAULT_HEIGHT),
        MIN_HEIGHT,
        screen.avail_height,
    );
    let left = clamp(
        saved.map(|b| b.left).unwrap_or(opener_x + CASCADE),
        screen.avail_left,
        screen.avail_left + screen.avail_width - width,
    );
    let top = clamp(
        saved.map(|b| b.top).unwrap_or(opener_y + CASCADE),
        screen.avail_top,
        screen.avail_top + screen.avail_height - height,
    );
    format!("popup=yes,width={width},height={height},left={left},top={top}")
}

/// Reads a bounds record. A size below the minimum, or a bad record, is none.
#[must_use]
pub fn parse_bounds(raw: &str) -> Option<Bounds> {
    let value: serde_json::Value = serde_json::from_str(raw).ok()?;
    let width = value.get("width").and_then(serde_json::Value::as_i64)? as i32;
    let height = value.get("height").and_then(serde_json::Value::as_i64)? as i32;
    if width < MIN_WIDTH || height < MIN_HEIGHT {
        return None;
    }
    let left = value
        .get("left")
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(0) as i32;
    let top = value
        .get("top")
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(0) as i32;
    Some(Bounds {
        width,
        height,
        left,
        top,
    })
}

/// The record [`parse_bounds`] reads (`rememberThreadWindowBounds`). A size below
/// the minimum is not saved.
#[must_use]
pub fn bounds_json(bounds: Bounds) -> Option<String> {
    if bounds.width < MIN_WIDTH || bounds.height < MIN_HEIGHT {
        return None;
    }
    Some(
        serde_json::json!({
            "width": bounds.width,
            "height": bounds.height,
            "left": bounds.left,
            "top": bounds.top,
        })
        .to_string(),
    )
}

/// `encodeURIComponent`: unreserved characters stay, everything else is `%HH`.
#[must_use]
pub fn encode_uri_component(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        if b.is_ascii_alphanumeric()
            || matches!(
                b,
                b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
            )
        {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn decode_strict(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hi = hex(*bytes.get(i + 1)?)?;
            let lo = hex(*bytes.get(i + 2)?)?;
            out.push(hi * 16 + lo);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn clamp(value: i32, min: i32, max: i32) -> i32 {
    value.clamp(min, min.max(max))
}

#[cfg(test)]
#[path = "thread_window_tests.rs"]
mod tests;
