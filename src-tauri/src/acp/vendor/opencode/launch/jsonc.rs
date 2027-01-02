//! OpenCode reads its config as JSON with comments and trailing commas.

use serde_json::Value;

/// The value in `text`, or `None` when it is no JSONC.
pub(super) fn parse(text: &str) -> Option<Value> {
    let text = text.trim_start_matches('\u{feff}');
    if let Ok(value) = serde_json::from_str(text) {
        return Some(value);
    }
    serde_json::from_slice(&plain(text.as_bytes())?).ok()
}

/// `text` without comments and trailing commas.
fn plain(text: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len());
    let mut at = 0;
    // Where a comma stands that nothing but space followed yet.
    let mut comma: Option<usize> = None;
    while at < text.len() {
        let byte = text[at];
        let next = text.get(at + 1).copied();
        match (byte, next) {
            (b'/', Some(b'/')) => {
                while at < text.len() && !matches!(text[at], b'\n' | b'\r') {
                    at += 1;
                }
                continue;
            }
            (b'/', Some(b'*')) => {
                let len = text[at + 2..].windows(2).position(|w| w == b"*/")?;
                at += len + 4;
                out.push(b' ');
                continue;
            }
            (b'"', _) => {
                comma = None;
                out.push(byte);
                at += 1;
                loop {
                    let inner = *text.get(at)?;
                    out.push(inner);
                    at += 1;
                    match inner {
                        b'\\' => {
                            out.push(*text.get(at)?);
                            at += 1;
                        }
                        b'"' => break,
                        _ => {}
                    }
                }
                continue;
            }
            (b',', _) => comma = Some(out.len()),
            (b'}' | b']', _) => {
                if let Some(comma) = comma.take() {
                    out[comma] = b' ';
                }
            }
            (b' ' | b'\t' | b'\n' | b'\r', _) => {}
            _ => comma = None,
        }
        out.push(byte);
        at += 1;
    }
    Some(out)
}
