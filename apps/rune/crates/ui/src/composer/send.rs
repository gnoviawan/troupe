//! What Send dispatches for a composer document and its attachments
//! (`useChatComposer.buildPromptParts`, then `composer-send-blocks.ts` `buildComposerSend`):
//! a plain text prompt, or content blocks with the display blocks the transcript keeps.

use std::collections::BTreeMap;

use model::notes::js_len;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::doc::{Doc, Pill, js_trim};
use super::uri::{encode_uri, encode_uri_component};
use super::wire::{self, Gap};

/// A staged attachment (`PendingAttachment`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum Attachment {
    Image {
        id: String,
        name: String,
        mime_type: String,
        base64: String,
    },
    FileRef {
        id: String,
        name: String,
        mime_type: String,
        path: String,
        /// A `data:` thumbnail when the linked file is an image.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        preview_url: Option<String>,
        /// The app wrote this temp file (a pasted image for an agent that reads by path):
        /// removing the attachment deletes it.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        app_owned_temp: bool,
    },
    FileEmbed {
        id: String,
        name: String,
        mime_type: String,
        text: String,
        #[serde(default)]
        size: usize,
    },
    /// A binary file sent as an embedded `resource` blob (a PDF for Claude).
    FileBlob {
        id: String,
        name: String,
        mime_type: String,
        base64: String,
    },
}

impl Attachment {
    /// `attachmentToBlock`.
    pub fn block(&self) -> Value {
        match self {
            Attachment::Image { mime_type, base64, .. } => {
                json!({ "type": "image", "mimeType": mime_type, "data": base64 })
            }
            Attachment::FileRef {
                name, mime_type, path, ..
            } => {
                json!({ "type": "resource_link", "uri": file_url(path), "name": name, "mimeType": mime_type })
            }
            Attachment::FileEmbed {
                name, mime_type, text, ..
            } => json!({
                "type": "resource",
                "resource": {
                    "uri": format!("attachment:///{}", encode_uri_component(name)),
                    "mimeType": mime_type,
                    "text": text,
                },
            }),
            Attachment::FileBlob { name, mime_type, base64, .. } => json!({
                "type": "resource",
                "resource": {
                    "uri": format!("attachment:///{}", encode_uri_component(name)),
                    "mimeType": mime_type,
                    "blob": base64,
                },
            }),
        }
    }
}

/// Transcripts resolved for the chats a draft mentions (`ConversationContexts`).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct ChatContexts {
    pub gaps: BTreeMap<String, Gap>,
    pub blocks: Vec<Value>,
    /// Why mentioned canvas layers have no details (`canvasGaps`), when they were read; their
    /// `<troupe-canvas>` envelopes ride in `blocks`.
    #[serde(skip)]
    pub canvas_gaps: Option<BTreeMap<String, model::canvas_mention::Gap>>,
}

/// What Send dispatches (`ComposerSend`).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Send {
    Text {
        text: String,
    },
    Blocks {
        wire: Vec<Value>,
        #[serde(skip_serializing_if = "Option::is_none")]
        display: Option<Vec<Value>>,
    },
}

/// A skill pill whose path neither the pick nor the agent's skills list knows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MissingSkillPath(pub String);

impl std::fmt::Display for MissingSkillPath {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Skill '{}' is missing a path", self.0)
    }
}

/// The send for `doc`, or None when there is nothing to send. `skills` is the agent's skills
/// list (name, path); `chats` the resolved transcripts of mentioned chats, if any.
pub fn compose(
    doc: &Doc,
    skills: &[(String, String)],
    chats: Option<&ChatContexts>,
    attachments: &[Attachment],
) -> Result<Option<Send>, MissingSkillPath> {
    let value = doc.display_text();
    let picked = |name: &str| {
        doc.pills().find_map(|p| match p {
            Pill::Skill { name: n, path } if n == name && !path.is_empty() => Some(path.clone()),
            _ => None,
        })
    };
    let mut framed = Vec::new();
    for name in wire::skill_names(&value) {
        let path = picked(&name)
            .or_else(|| skills.iter().find(|(n, _)| *n == name).map(|(_, p)| p.clone()))
            .filter(|p| !p.is_empty())
            .ok_or_else(|| MissingSkillPath(name.clone()))?;
        framed.push((name, path));
    }
    let wire_text = wire::wire_text(&value, &framed, chats.map(|c| &c.gaps), chats.and_then(|c| c.canvas_gaps.as_ref()));
    let file_blocks = file_mention_blocks(&value);
    let context_blocks = chats.map(|c| c.blocks.clone()).unwrap_or_default();
    let has_command = !wire::command_names(&value).is_empty();
    let has_contexts = wire::has_contexts(&value);
    let has_chats = !wire::conversation_refs(&value).is_empty() || !wire::canvas_refs(&value).is_empty();
    let has_tools = wire::has_tools(&value);
    let wire_trimmed = js_trim(&wire_text);
    let display_trimmed = js_trim(&value);
    let has_files = !file_blocks.is_empty();
    if wire_trimmed.is_empty() && attachments.is_empty() && !has_files {
        return Ok(None);
    }
    let text_block = |text: &str| json!({ "type": "text", "text": text });
    if !attachments.is_empty() {
        let with_attachments = |text: &str| -> Vec<Value> {
            let lead = (!js_trim(text).is_empty()).then(|| text_block(text));
            lead.into_iter()
                .chain(attachments.iter().map(Attachment::block))
                .collect()
        };
        let mut wire = with_attachments(&wire_text);
        wire.extend(file_blocks);
        wire.extend(context_blocks);
        let wire = dedupe(wire);
        if !(!framed.is_empty() || has_files || has_command || has_contexts || has_chats || has_tools) {
            return Ok(Some(Send::Blocks { wire, display: None }));
        }
        return Ok(Some(Send::Blocks {
            wire,
            display: Some(dedupe(with_attachments(&value))),
        }));
    }
    let only_if = |trimmed: &str, block: Value| if trimmed.is_empty() { vec![] } else { vec![block] };
    if !framed.is_empty() || has_files || has_chats {
        let mut wire = only_if(wire_trimmed, text_block(&wire_text));
        wire.extend(file_blocks);
        wire.extend(context_blocks);
        return Ok(Some(Send::Blocks {
            wire: dedupe(wire),
            display: Some(only_if(display_trimmed, text_block(&value))),
        }));
    }
    if has_command || has_contexts || has_tools {
        return Ok(Some(Send::Blocks {
            wire: only_if(wire_trimmed, text_block(wire_trimmed)),
            display: Some(only_if(display_trimmed, text_block(display_trimmed))),
        }));
    }
    Ok(Some(Send::Text {
        text: wire_trimmed.to_owned(),
    }))
}

/// Whether a user message's display blocks carry pill tokens (private-use characters).
pub fn has_pill_tokens(display: &[Value]) -> bool {
    let token = |c: char| ('\u{E000}'..='\u{E011}').contains(&c);
    display
        .iter()
        .any(|b| b["type"] == "text" && b["text"].as_str().is_some_and(|t| t.contains(token)))
}

/// The token text of a user message's display blocks: its text blocks joined.
pub fn display_token_text(display: &[Value]) -> String {
    display
        .iter()
        .filter(|b| b["type"] == "text")
        .map(|b| b["text"].as_str().unwrap_or_default())
        .collect()
}

/// The skill paths a live Retry frames its skill pills with (`AgentChatPanel` retry): each
/// skill pill's own path, else the agent's skills list (name, path). Skill paths are not kept
/// with the message, so a skill that no longer resolves (uninstalled) stops the retry.
pub fn retry_skills(display: &[Value], skills: &[(String, String)]) -> Result<Vec<(String, String)>, MissingSkillPath> {
    let token_text = display_token_text(display);
    let doc = super::parse_display(&token_text);
    let mut framed = Vec::new();
    for name in wire::skill_names(&token_text) {
        let own = doc.pills().find_map(|p| match p {
            Pill::Skill { name: n, path } if *n == name && !path.is_empty() => Some(path.clone()),
            _ => None,
        });
        let path = own
            .or_else(|| skills.iter().find(|(n, _)| *n == name).map(|(_, p)| p.clone()))
            .filter(|p| !p.is_empty())
            .ok_or_else(|| MissingSkillPath(name.clone()))?;
        framed.push((name, path));
    }
    Ok(framed)
}

/// `retryWireBlocks`: the wire for sending a user message again from its display (token)
/// blocks, built like a fresh send: the wire text, the original non-text blocks, and a
/// `resource_link` per mentioned file. `skills` frames each skill pill with its path (see
/// [`retry_skills`]); a skill without one reads `(name)`, as a crashed chat's retry sends it.
/// Mentioned chats get no transcript (as the composer's send). A message without pill tokens
/// goes again as it was, so its text and other blocks keep their order.
pub fn retry_wire_blocks(display: &[Value], skills: &[(String, String)]) -> Vec<Value> {
    retry_wire(display, skills, None)
}

/// The canvas layers a Retry read again: each readable ref's `<troupe-canvas>` block, and why
/// the others have no details (`resolveCanvasContexts`).
pub type CanvasRetry = (Vec<Value>, BTreeMap<String, model::canvas_mention::Gap>);

/// [`retry_wire_blocks`] with the canvas pills' contexts: with none read, a canvas pill says
/// the canvas is not open.
fn retry_wire(display: &[Value], skills: &[(String, String)], canvas: Option<&CanvasRetry>) -> Vec<Value> {
    if !has_pill_tokens(display) {
        return display.to_vec();
    }
    let token_text = display_token_text(display);
    let wire_text = wire::wire_text(&token_text, skills, None, canvas.map(|(_, gaps)| gaps));
    let mut blocks = Vec::new();
    if !js_trim(&wire_text).is_empty() {
        let mut block = json!({ "type": "text", "text": wire_text });
        // Who wrote the words goes with them.
        if let Some(meta) = display.iter().filter(|b| b["type"] == "text").find_map(|b| b.get("_meta")) {
            block["_meta"] = meta.clone();
        }
        blocks.push(block);
    }
    blocks.extend(display.iter().filter(|b| b["type"] != "text").cloned());
    blocks.extend(file_mention_blocks(&token_text));
    blocks.extend(canvas.map(|(blocks, _)| blocks.clone()).unwrap_or_default());
    dedupe(blocks)
}

/// `retry_wire_blocks` plus the canvas layers read again (`canvas`) and the current
/// `<troupe-note>` envelopes of its live note pills.
/// A pill whose note was deleted is dropped from the wire (`liveNoteIds`).
pub fn retry_wire_blocks_with_notes(display: &[Value], skills: &[(String, String)], notes: &[model::notes::ThreadNote], canvas: Option<&CanvasRetry>) -> Vec<Value> {
    let pruned: Vec<Value> = display
        .iter()
        .map(|block| match block.get("text").and_then(Value::as_str).filter(|_| block["type"] == "text") {
            Some(text) => {
                let kept = wire::replace_note_tokens(text, |title, id| {
                    if notes.iter().any(|note| note.id == id) { super::doc::note_token(title, id) } else { String::new() }
                });
                let mut block = block.clone();
                block["text"] = Value::String(kept);
                block
            }
            None => block.clone(),
        })
        .collect();
    let display = pruned.as_slice();
    let mut blocks = retry_wire(display, skills, canvas);
    if has_pill_tokens(display) {
        let token_text = display_token_text(display);
        blocks.extend(resolve_note_contexts(&token_text, notes));
    }
    // A prompt that was only a deleted note's pill leaves nothing to send: no empty block.
    blocks.retain(|b| b["type"] != "text" || b["text"].as_str().is_some_and(|t| !js_trim(t).is_empty()));
    dedupe(blocks)
}

/// `fileMentionBlocks`: a `resource_link` per mentioned file (not folder), once per path.
pub fn file_mention_blocks(value: &str) -> Vec<Value> {
    let mut seen = Vec::new();
    let mut blocks = Vec::new();
    for seg in wire::file_segments(&wire::replace_commands(&wire::serialize_contexts(value))) {
        let wire::FileSeg::File { display, abs_path } = seg else {
            continue;
        };
        if abs_path.ends_with('/') || seen.contains(&abs_path) {
            continue;
        }
        let mime = guess_mime_type(&display);
        blocks.push(
            Attachment::FileRef {
                id: abs_path.clone(),
                name: display,
                mime_type: mime.to_owned(),
                path: abs_path.clone(),
                preview_url: None,
                app_owned_temp: false,
            }
            .block(),
        );
        seen.push(abs_path);
    }
    blocks
}


/// `NOTE_CONTEXT_CHARS`: total note characters (UTF-16 units, JS `length`) one send carries across all note pills.
pub const NOTE_CONTEXT_CHARS: usize = 16_000;

/// The longest prefix of `text` within `max` UTF-16 units, ending on a char boundary
/// (never half a surrogate pair).
fn js_prefix(text: &str, max: usize) -> &str {
    let mut units = 0;
    for (at, c) in text.char_indices() {
        units += c.len_utf16();
        if units > max {
            return &text[..at];
        }
    }
    text
}

/// `clip`: `text` cut to `max` UTF-16 units, an ellipsis marking the cut.
fn clip(text: &str, max: usize) -> String {
    if js_len(text) <= max {
        return text.to_owned();
    }
    if max == 0 {
        return String::new();
    }
    format!("{}…", js_prefix(text, max - 1).trim_end())
}

/// `fairShares`: split `budget` max-min fairly across items of `sizes`.
pub fn fair_shares(sizes: &[usize], budget: usize) -> Vec<usize> {
    let mut shares = vec![0; sizes.len()];
    let mut left = budget;
    let mut remaining = sizes.len();
    let mut order: Vec<usize> = (0..sizes.len()).collect();
    order.sort_by_key(|i| sizes[*i]);
    for index in order {
        if remaining == 0 {
            break;
        }
        let share = sizes[index].min(left / remaining);
        shares[index] = share;
        left = left.saturating_sub(share);
        remaining -= 1;
    }
    shares
}

fn format_note_body(note: &model::notes::ThreadNote, excerpt: &str, comment: &str, cut: usize) -> String {
    let mut lines = Vec::<String>::new();
    if note.kind == model::notes::NoteKind::Excerpt && note.excerpt.as_deref().is_some_and(|e| !e.is_empty()) {
        lines.push(match note.source_author.as_deref().filter(|a| !a.is_empty()) {
            Some(author) => format!("Excerpt (from {author}):"),
            None => "Excerpt:".to_owned(),
        });
        if note.is_code {
            let mut longest = 2usize;
            let mut run = 0usize;
            for c in excerpt.chars().chain(std::iter::once('x')) {
                if c == '`' {
                    run += 1;
                } else {
                    longest = longest.max(run);
                    run = 0;
                }
            }
            let fence = "`".repeat(longest + 1);
            lines.push(fence.clone());
            lines.push(excerpt.to_owned());
            lines.push(fence);
        } else {
            lines.extend(excerpt.split('\n').map(|line| format!("> {line}")));
        }
    }
    if !comment.is_empty() {
        if !lines.is_empty() {
            lines.push(String::new());
            lines.push("User note:".to_owned());
        }
        lines.push(comment.to_owned());
    }
    if cut > 0 {
        lines.push(String::new());
        lines.push(format!("[This note was shortened to fit the message: {cut} characters left out.]"));
    }
    lines.join("\n")
}

/// `noteEnvelopeBody`: the excerpt/source/comment body in at most `limit` UTF-16 units, shortened never dropped.
pub fn note_envelope_body(note: &model::notes::ThreadNote, limit: usize) -> String {
    let excerpt = if note.kind == model::notes::NoteKind::Excerpt { note.excerpt.as_deref().unwrap_or("") } else { "" };
    let comment = note.comment.trim();
    let full = format_note_body(note, excerpt, comment, 0);
    if js_len(&full) <= limit {
        return full;
    }
    // Fair-share the text room after the fixed labels and line quoting. Iterate because a
    // shortened body carries its closing count line too.
    let fixed = js_len(&format_note_body(note, "", "", js_len(excerpt) + js_len(comment)));
    // React's `excerpt.split('\n').length * 2`, for code and empty excerpts too.
    let quote_lines = excerpt.split('\n').count() * 2;
    let mut room = limit.saturating_sub(fixed + quote_lines);
    let mut body = full;
    for _ in 0..4 {
        let shares = fair_shares(&[js_len(excerpt), js_len(comment)], room);
        let kept_excerpt = clip(excerpt, shares[0]);
        let kept_comment = clip(comment, shares[1]);
        let cut = js_len(excerpt) + js_len(comment) - js_len(&kept_excerpt) - js_len(&kept_comment);
        body = format_note_body(note, &kept_excerpt, &kept_comment, cut.max(1));
        if js_len(&body) <= limit || room == 0 {
            break;
        }
        room = room.saturating_sub(js_len(&body).saturating_sub(limit));
    }
    body
}

fn escape_attr(value: &str) -> String {
    value.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;").replace('>', "&gt;")
}

/// `noteEnvelope`: `<troupe-note>` plus intro, body and close tag.
pub fn note_envelope(label: &str, note_id: &str, body: &str) -> String {
    let safe = body.replace("</troupe-note>", "<\\/troupe-note>");
    format!(
        "<troupe-note id=\"{note_id}\" label=\"{}\">\nA note the user kept from this chat and mentioned in the message.\n{safe}\n</troupe-note>",
        escape_attr(&crate::composer::doc::note_label_text(label))
    )
}

/// `resolveNoteContexts`: one envelope text block per mentioned note still in `notes`, capped together.
pub fn resolve_note_contexts(value: &str, notes: &[model::notes::ThreadNote]) -> Vec<serde_json::Value> {
    let live: Vec<((String, String), &model::notes::ThreadNote, String)> = wire::note_refs(value)
        .into_iter()
        .filter_map(|r| {
            notes.iter().find(|n| n.id == r.1).map(|note| {
                let text = note_envelope(&r.0, &r.1, &note_envelope_body(note, usize::MAX));
                (r, note, text)
            })
        })
        .collect();
    if live.is_empty() {
        return Vec::new();
    }
    let sizes: Vec<usize> = live.iter().map(|(_, _, text)| js_len(text)).collect();
    let shares = fair_shares(&sizes, NOTE_CONTEXT_CHARS);
    live.iter()
        .enumerate()
        .map(|(i, ((label, id), note, text))| {
            let text = if js_len(text) <= shares[i] {
                text.clone()
            } else {
                let wrapper = js_len(&note_envelope(label, id, ""));
                note_envelope(label, id, &note_envelope_body(note, shares[i].saturating_sub(wrapper)))
            };
            serde_json::json!({ "type": "text", "text": text })
        })
        .collect()
}

/// `dedupeAttachmentBlocks`: one `resource_link` per uri.
fn dedupe(blocks: Vec<Value>) -> Vec<Value> {
    let mut seen = Vec::new();
    blocks
        .into_iter()
        .filter(|b| {
            if b["type"] != "resource_link" {
                return true;
            }
            match b["uri"].as_str().filter(|u| !u.is_empty()) {
                Some(uri) if seen.iter().any(|s| s == uri) => false,
                Some(uri) => {
                    seen.push(uri.to_owned());
                    true
                }
                None => true,
            }
        })
        .collect()
}

/// `pathToFileUrl`.
pub fn file_url(path: &str) -> String {
    let norm = path.replace('\\', "/");
    let with_slash = if norm.starts_with('/') {
        norm
    } else {
        format!("/{norm}")
    };
    format!("file://{}", encode_uri(&with_slash))
}

pub(super) fn basename(path: &str) -> &str {
    path.rsplit(['/', '\\'])
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(path)
}

const MEDIA_MIME: &[(&str, &str)] = &[
    ("png", "image/png"),
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("gif", "image/gif"),
    ("webp", "image/webp"),
    ("bmp", "image/bmp"),
    ("avif", "image/avif"),
    ("ico", "image/x-icon"),
    ("svg", "image/svg+xml"),
    ("mp4", "video/mp4"),
    ("m4v", "video/mp4"),
    ("webm", "video/webm"),
    ("mov", "video/quicktime"),
    ("ogv", "video/ogg"),
    ("pdf", "application/pdf"),
];

const EXT_MIME: &[(&str, &str)] = &[
    ("txt", "text/plain"),
    ("md", "text/markdown"),
    ("mdx", "text/markdown"),
    ("csv", "text/csv"),
    ("tsv", "text/tab-separated-values"),
    ("log", "text/plain"),
    ("rtf", "text/rtf"),
    ("json", "application/json"),
    ("jsonc", "application/json"),
    ("yaml", "application/yaml"),
    ("yml", "application/yaml"),
    ("toml", "application/toml"),
    ("xml", "application/xml"),
    ("ini", "text/plain"),
    ("env", "text/plain"),
    ("cfg", "text/plain"),
    ("conf", "text/plain"),
    ("properties", "text/plain"),
    ("html", "text/html"),
    ("htm", "text/html"),
    ("css", "text/css"),
    ("scss", "text/x-scss"),
    ("sass", "text/x-sass"),
    ("less", "text/x-less"),
    ("js", "text/javascript"),
    ("cjs", "text/javascript"),
    ("mjs", "text/javascript"),
    ("jsx", "text/jsx"),
    ("ts", "text/typescript"),
    ("tsx", "text/tsx"),
    ("py", "text/x-python"),
    ("rb", "text/x-ruby"),
    ("rs", "text/x-rust"),
    ("go", "text/x-go"),
    ("java", "text/x-java"),
    ("kt", "text/x-kotlin"),
    ("swift", "text/x-swift"),
    ("c", "text/x-c"),
    ("h", "text/x-c"),
    ("cpp", "text/x-c++"),
    ("cc", "text/x-c++"),
    ("hpp", "text/x-c++"),
    ("cs", "text/x-csharp"),
    ("php", "text/x-php"),
    ("sh", "text/x-shellscript"),
    ("bash", "text/x-shellscript"),
    ("zsh", "text/x-shellscript"),
    ("ps1", "text/x-powershell"),
    ("sql", "application/sql"),
    ("graphql", "application/graphql"),
    ("gql", "application/graphql"),
    ("vue", "text/plain"),
    ("svelte", "text/plain"),
    ("astro", "text/plain"),
];

fn lookup(table: &[(&str, &'static str)], ext: &str) -> Option<&'static str> {
    table.iter().find(|(e, _)| *e == ext).map(|(_, m)| *m)
}

/// An extension `EXT_MIME` knows (code, config, docs).
pub(super) fn is_known_text_ext(ext: &str) -> bool {
    lookup(EXT_MIME, ext).is_some()
}

/// `guessMimeType`: media types first, then text and code, else `text/plain`.
pub fn guess_mime_type(name: &str) -> &'static str {
    let base = basename(name);
    let ext = match base.rfind('.') {
        Some(dot) if dot > 0 => base[dot + 1..].to_lowercase(),
        _ => String::new(),
    };
    if !ext.is_empty()
        && let Some(mime) = lookup(MEDIA_MIME, &ext)
    {
        return mime;
    }
    lookup(EXT_MIME, &ext).unwrap_or("text/plain")
}
