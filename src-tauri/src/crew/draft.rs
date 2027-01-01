//! The words a member is about to send, taken from a message tool's input so
//! the user can read and edit them. A draft is the exact original text or it
//! does not exist: it is never redacted and never cut, because an edit sends
//! what the user saw back to the agent. Unsure always means no draft.
//!
//! [`DraftText`] is user content. It lives in memory only, while its request
//! waits for the user, and among the last few to be compared with the next one
//! (`requests/before.rs`): it has no `Serialize`, so it cannot reach the ledger
//! file, and its `Debug` hides the text, so it cannot reach a log.
use serde_json::{Map, Value};

use super::secrets::{contains_secret, names_secret};
use super::tool_name::{comments, sends_message, word_parts};

/// Longest edited message, and so the longest draft, in UTF-8 bytes.
pub const MAX_DRAFT_BYTES: usize = 8192;

/// Fields that hold a message, in order of preference.
const TEXT_FIELDS: [&str; 7] = ["text", "body", "message", "content", "reply", "caption", "comment"];

#[derive(Clone, PartialEq, Eq)]
pub struct DraftText(String);

impl DraftText {
    /// The message `tool_name` would send with the complete input `raw`.
    /// `None` when the call is not clearly a message, the text is longer than
    /// [`MAX_DRAFT_BYTES`], or it may hold a secret.
    #[must_use]
    pub fn for_call(kind: Option<&str>, tool_name: Option<&str>, raw: &Value) -> Option<Self> {
        // `other` is what an app's tool reports; the rest never send messages.
        if !matches!(kind, Some("other" | "fetch")) { return None; }
        let tool_name = tool_name.filter(|name| sends_message(name))?;
        let text = message(raw.as_object()?, comments(tool_name))?;
        Self::exact(text)
    }

    /// What the person wrote instead. `None` when it may hold a secret, or is
    /// longer than a draft.
    #[must_use]
    pub fn exact(text: &str) -> Option<Self> {
        (text.len() <= MAX_DRAFT_BYTES && !contains_secret(text)).then(|| Self(text.to_string()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Its size in a JSON frame, where escapes can take more than the text.
    #[must_use]
    pub fn wire_bytes(&self) -> usize {
        serde_json::to_string(&self.0).map_or(usize::MAX, |json| json.len())
    }
}

impl std::fmt::Debug for DraftText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "[draft: {} bytes]", self.0.len())
    }
}

/// The first message field: top level first, then one level deep.
fn message(top: &Map<String, Value>, comments: bool) -> Option<&str> {
    // Text beside a path is a file's content or a commit message, unless the
    // tool comments on that file.
    if names_file(top) && !comments { return None; }
    TEXT_FIELDS.iter().find_map(|name| field(top, name)).or_else(|| {
        TEXT_FIELDS.iter().find_map(|name| {
            top.iter()
                .filter(|(key, _)| !names_secret(key))
                .filter_map(|(_, value)| value.as_object())
                .filter(|nested| comments || !names_file(nested))
                .find_map(|nested| field(nested, name))
        })
    })
}

fn names_file(map: &Map<String, Value>) -> bool {
    map.keys().any(|key| matches!(word_parts(key).concat().as_str(), "path" | "file" | "filename" | "filepath" | "uri"))
}

fn field<'a>(map: &'a Map<String, Value>, name: &str) -> Option<&'a str> {
    if name == "content" && names_file(map) { return None; }
    map.get(name)?.as_str().filter(|text| !text.trim().is_empty())
}

#[cfg(test)]
#[path = "draft_tests.rs"]
mod tests;
