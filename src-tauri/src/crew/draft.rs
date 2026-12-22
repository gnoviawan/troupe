//! The words a member is about to send, taken from a message-like tool call
//! so the user can read and edit them. Redacted like a title and bounded.
//! Draft text is user content: it is never logged, not even through `Debug`.
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::approvals::{redact_after, secret_name};

/// Longest stored draft, in UTF-8 bytes.
pub const MAX_DRAFT_BYTES: usize = 4096;

/// Fields that hold a message, in order of preference.
const TEXT_FIELDS: [&str; 7] = ["text", "body", "message", "content", "reply", "caption", "comment"];

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct DraftText(String);

impl DraftText {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for DraftText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "[draft: {} bytes]", self.0.len())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    pub text: DraftText,
    pub truncated: bool,
}

impl Draft {
    /// The first message field of `raw`: top level first, then one level deep.
    #[must_use]
    pub fn from_raw(raw: &Value) -> Option<Self> {
        let top = raw.as_object()?;
        let text = TEXT_FIELDS.iter().find_map(|name| field(top, name)).or_else(|| {
            TEXT_FIELDS.iter().find_map(|name| {
                top.iter()
                    .filter(|(key, _)| !secret_name(key))
                    .filter_map(|(_, value)| value.as_object())
                    .find_map(|nested| field(nested, name))
            })
        })?;
        let (text, truncated) = redact_text(text, MAX_DRAFT_BYTES);
        Some(Self { text: DraftText(text), truncated })
    }
}

/// Whether a call of this kind may carry a draft. Commands, deletes and file
/// writes (`edit`, `move`) never do; neither does a call of unknown kind.
#[must_use]
pub fn may_draft(kind: Option<&str>, tool_name: Option<&str>) -> bool {
    !matches!(kind, None | Some("execute" | "delete" | "edit" | "move" | "switch_mode"))
        && !matches!(tool_name, Some("Bash" | "Write" | "Edit" | "MultiEdit" | "NotebookEdit"))
}

fn field<'a>(map: &'a Map<String, Value>, name: &str) -> Option<&'a str> {
    // `content` next to a path is a file's content, not a message.
    if name == "content" && ["path", "file_path", "filePath"].iter().any(|key| map.contains_key(*key)) {
        return None;
    }
    map.get(name)?.as_str().filter(|text| !text.trim().is_empty())
}

/// Redact `text` word by word, keeping its whitespace, and cut the result at
/// `max` bytes on a character boundary. Answers whether it was cut. Redaction
/// runs on whole words before the cut, so a cut never exposes part of a secret.
fn redact_text(text: &str, max: usize) -> (String, bool) {
    let mut out = String::new();
    let mut previous = "";
    for piece in text.split_inclusive(char::is_whitespace) {
        let word = piece.trim_end();
        if !word.is_empty() {
            out.push_str(&redact_after(previous, word));
            previous = word;
        }
        out.push_str(&piece[word.len()..]);
        if out.len() > max {
            let mut end = max;
            while !out.is_char_boundary(end) { end -= 1; }
            out.truncate(end);
            return (out, true);
        }
    }
    (out, false)
}

#[cfg(test)]
#[path = "draft_tests.rs"]
mod tests;
