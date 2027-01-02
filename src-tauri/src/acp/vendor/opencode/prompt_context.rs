//! The context Troupe adds to a prompt, and how it reaches OpenCode apart
//! from the user's words.
//!
//! OpenCode joins every text block of a prompt and reads a slash command from
//! the start of that text. A text block for the `assistant` audience alone
//! goes to the model as separate context.

use serde_json::{json, Value};

use super::commands::for_model;
use super::skills::{HEADER as SKILLS, QUOTE_START as QUOTE};
use super::{list, object, text, CONTEXT_META};

const GUARD_OPEN: &str = "<<<TERMUL_READ_ONLY_GUARD>>>";
const GUARD_CLOSE: &str = "<<<END_TERMUL_READ_ONLY_GUARD>>>";
const HANDOFF: &str = "# Conversation handoff\n\n";
const DRAFT: &str = "\n\n---\n\n";
const NOTE: &str = "troupe-context";
const NOTE_INTRO: &str = "This is from Troupe, not from the user.";

/// What a crew member's chat adds to every turn.
const CREW: [&str; 2] = ["troupe-role", "troupe-memory"];
/// What the host puts before a crew turn, in the same block as its message.
const CREW_LEAD: [&str; 3] = ["troupe-group", "troupe-hand-offs", "troupe-routine-request"];
/// What the user mentioned in the composer.
const MENTIONED: [&str; 3] = ["termul-conversation", "troupe-note", "troupe-canvas"];

/// Whose context a block is. The order is the order in which one stays
/// visible when a prompt has nothing else to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Context {
    /// A chat, note or canvas the user mentioned.
    Mentioned,
    /// Marked with `_meta["troupe/context"]`.
    Marked,
    /// The summary of the conversation before an agent switch.
    Handoff,
    /// The rules of a read-only GitHub chat.
    Guard,
    /// A crew member's role and memory.
    Crew,
    /// Troupe's note about itself (`host_mcp::contract`).
    Note,
}

/// The text of a text block.
pub(super) fn words(block: &Value) -> Option<&str> {
    (text(block, "type") == Some("text"))
        .then(|| block["text"].as_str())
        .flatten()
}

pub(super) fn plain(words: &str) -> Value {
    json!({ "type": "text", "text": words })
}

/// A text block only the model reads.
pub(super) fn hidden(words: &str) -> Value {
    let mut block = plain(words.trim());
    hide(&mut block);
    block
}

pub(super) fn hide(block: &mut Value) {
    object(block, "annotations").insert("audience".into(), json!(["assistant"]));
}

/// Whether the block is meant for the user alone, which OpenCode leaves out.
pub(super) fn ignored(block: &Value) -> bool {
    let audience = list(&block["annotations"], "audience");
    audience.len() == 1 && audience[0] == "user"
}

/// Take the `troupe/context` mark off `block`. Whether it had one.
pub(super) fn take_mark(block: &mut Value) -> bool {
    let Some(meta) = block.get_mut("_meta").and_then(Value::as_object_mut) else {
        return false;
    };
    let mark = meta.remove(CONTEXT_META);
    if meta.is_empty() {
        if let Some(block) = block.as_object_mut() {
            block.remove("_meta");
        }
    }
    mark.is_some_and(|mark| !mark.is_null() && mark != json!(false))
}

/// The length of the `<tag …>…</tag>` envelope `words` starts with.
fn envelope(words: &str, tag: &str) -> Option<usize> {
    let rest = words.strip_prefix('<')?.strip_prefix(tag)?;
    if !rest.starts_with(['>', ' ']) {
        return None;
    }
    let close = format!("</{tag}>");
    Some(words.find(&close)? + close.len())
}

fn any_envelope(words: &str, tags: &[&str]) -> Option<usize> {
    tags.iter().find_map(|tag| envelope(words, tag))
}

/// Whether `words` is nothing but envelopes of `tags`.
fn only(words: &str, tags: &[&str]) -> bool {
    let mut rest = words.trim();
    if rest.is_empty() {
        return false;
    }
    while !rest.is_empty() {
        match any_envelope(rest, tags) {
            Some(len) => rest = rest[len..].trim_start(),
            None => return false,
        }
    }
    true
}

pub(super) fn is_note(words: &str) -> bool {
    let words = words.trim();
    only(words, &[NOTE]) && words[NOTE.len() + 2..].trim_start().starts_with(NOTE_INTRO)
}

/// Whether the user's words in a prompt start with `/`, past the context
/// before them. `blocks` are the prompt's text blocks, each with whether it
/// is marked as context.
pub(crate) fn leads_with_command<'a>(blocks: impl Iterator<Item = (&'a str, bool)>) -> bool {
    for (said, marked) in blocks {
        if marked || said.trim().is_empty() || context_of(said).is_some() {
            continue;
        }
        let mut rest = said;
        while let Some((_, after)) = split_lead(rest) {
            rest = after;
        }
        if context_of(rest).is_some() {
            continue;
        }
        return rest.trim_start().starts_with('/');
    }
    false
}

/// Whether `words` start with something this adapter takes off a prompt before
/// it looks for a command. So a command may stand behind it.
pub(crate) fn may_hide_a_command(words: &str) -> bool {
    let words = words.trim_start();
    let opens = [GUARD_OPEN, HANDOFF.trim_end(), SKILLS.trim_end(), QUOTE];
    opens.iter().any(|open| words.starts_with(open))
}

pub(super) fn context_of(words: &str) -> Option<Context> {
    let trimmed = words.trim();
    if is_note(trimmed) {
        Some(Context::Note)
    } else if only(trimmed, &CREW) {
        Some(Context::Crew)
    } else if only(trimmed, &MENTIONED) {
        Some(Context::Mentioned)
    } else if trimmed.starts_with(GUARD_OPEN) && trimmed.ends_with(GUARD_CLOSE) {
        Some(Context::Guard)
    } else if words.starts_with(HANDOFF) && !words.contains(DRAFT) {
        Some(Context::Handoff)
    } else {
        None
    }
}

/// Context that leads the user's words inside one block: the context and
/// the words after it.
pub(super) fn split_lead(words: &str) -> Option<(&str, &str)> {
    let (lead, rest) = if words.starts_with(GUARD_OPEN) {
        words.split_at(words.find(GUARD_CLOSE)? + GUARD_CLOSE.len())
    } else if words.starts_with(HANDOFF) {
        words.split_once(DRAFT)?
    } else {
        return None;
    };
    let rest = rest.trim();
    (!rest.is_empty()).then_some((lead, rest))
}

/// The text OpenCode inlines for a block that is no text block.
pub(super) fn inlined(block: &Value) -> Option<String> {
    match text(block, "type")? {
        "resource" => {
            let file = &block["resource"];
            let body = file["text"].as_str()?;
            let uri = file["uri"].as_str().unwrap_or_default();
            let parsed = url::Url::parse(uri).ok().filter(|u| u.scheme() == "file");
            let place = match parsed.as_ref().and_then(|u| u.to_file_path().ok()) {
                Some(path) => {
                    let path = path.to_string_lossy().replace('\\', "/");
                    let line: String = parsed
                        .as_ref()
                        .and_then(url::Url::fragment)
                        .and_then(|f| f.strip_prefix('L'))
                        .unwrap_or_default()
                        .chars()
                        .take_while(char::is_ascii_digit)
                        .collect();
                    if line.is_empty() {
                        path
                    } else {
                        format!("{path}:{line}")
                    }
                }
                None => uri.to_string(),
            };
            Some(format!("[{place}]\n{body}"))
        }
        "resource_link" => {
            let uri = block["uri"].as_str()?;
            let scheme = url::Url::parse(uri).ok();
            let attached = scheme.is_some_and(|u| {
                u.scheme() == "file"
                    || (u.scheme() == "zed"
                        && u.query_pairs().any(|(k, v)| k == "path" && !v.is_empty()))
            });
            if attached {
                return None;
            }
            Some(match text(block, "name") {
                Some(name) => format!("[{name}]({uri})"),
                None => uri.to_string(),
            })
        }
        _ => None,
    }
}

/// Whether `block` gives the prompt visible text.
pub(super) fn shows(block: &Value) -> bool {
    if for_model(block) || ignored(block) {
        return false;
    }
    match words(block) {
        Some(words) => !words.trim().is_empty(),
        None => inlined(block).is_some(),
    }
}

/// A replayed user message without the context Troupe added to it. Older
/// chats hold that context inside the message. The read-only guard and a
/// handoff stay: clients read both from the message.
pub(super) fn without_context(words: &str) -> String {
    let mut rest = words.trim_start();
    let mut cut = false;
    while let Some(len) = any_envelope(rest, &CREW_LEAD) {
        rest = rest[len..].trim_start();
        cut = true;
    }
    let mut kept = String::new();
    while !rest.is_empty() {
        if let Some(len) = any_envelope(rest, &CREW).or_else(|| any_envelope(rest, &MENTIONED)) {
            rest = rest[len..].trim_start_matches(['\r', '\n']);
            cut = true;
            continue;
        }
        let next = rest.find('\n').map_or(rest.len(), |at| at + 1);
        kept.push_str(&rest[..next]);
        rest = &rest[next..];
    }
    if cut {
        kept.trim_end().to_string()
    } else {
        words.to_string()
    }
}
