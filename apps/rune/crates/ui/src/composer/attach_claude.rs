//! The attachment rules for Claude Agent ACP. It passes an `image` block's type straight to the
//! Messages API, which reads four image types only (`src/prompt-to-claude.ts`), and it reads a
//! PDF sent as a `resource` blob (`src/blob-resources.ts`).

use std::borrow::Cow;

use model::acp::pdf_block::{MAX_PDF_BYTES, PDF_MIME};
use serde_json::Value;

use super::attach::{Caps, Incoming, MAX_EMBED_BYTES, NO_EMBED, Plan, TOO_LARGE, base64_bytes, file_extension, is_image_mime};
use super::send::{Attachment, basename, guess_mime_type};

pub const IMAGE_TYPE: &str = "Claude can't read this image type. Use PNG, JPEG, GIF or WebP.";
pub const PDF_TOO_LARGE: &str = "PDF too large (max 5 MB per message)";
pub const NOT_PDF: &str = "This file is not a valid PDF";
pub const UNSUPPORTED: &str = "Unsupported file type (text, image or PDF only)";
pub const PDF_ONLY_CLAUDE: &str = "Only Claude reads attached PDFs. Remove the PDF or switch to Claude.";
pub const STAGED_IMAGE_TYPE: &str = "Claude can't read an attached image. Remove it or use PNG, JPEG, GIF or WebP.";

/// The refusals of these rules, in the order their toasts show.
pub(super) const REFUSALS: [&str; 4] = [PDF_TOO_LARGE, IMAGE_TYPE, NOT_PDF, UNSUPPORTED];

const SVG: &str = "image/svg+xml";

/// Image extensions the shared table does not know.
const OTHER_IMAGES: [(&str, &str); 8] = [
    ("heic", "image/heic"),
    ("heif", "image/heif"),
    ("tif", "image/tiff"),
    ("tiff", "image/tiff"),
    ("jxl", "image/jxl"),
    ("psd", "image/vnd.adobe.photoshop"),
    ("jfif", "image/jpeg"),
    ("apng", "image/png"),
];

/// Whether a stored agent config runs Claude Agent ACP, as the host's `is_claude_agent_acp`
/// tells: the managed config, or a command or argument that names the package.
pub fn is_claude(config_id: &str, config: Option<&Value>) -> bool {
    let names = |v: &Value| v.as_str().is_some_and(|s| s.contains("claude-agent-acp"));
    config_id == model::settings::account_chip::CLAUDE_CONFIG_ID
        || config.is_some_and(|c| c.get("command").is_some_and(names) || c.get("args").and_then(Value::as_array).is_some_and(|args| args.iter().any(names)))
}

pub(super) fn base(mime: &str) -> String {
    mime.split(';').next().unwrap_or("").trim().to_ascii_lowercase()
}

/// The type Claude takes `mime` inline as.
pub(super) fn inline_type(mime: &str) -> Option<&'static str> {
    match base(mime).as_str() {
        "image/png" | "image/apng" | "image/x-png" => Some("image/png"),
        "image/jpeg" | "image/jpg" | "image/pjpeg" => Some("image/jpeg"),
        "image/gif" => Some("image/gif"),
        "image/webp" => Some("image/webp"),
        _ => None,
    }
}

pub(super) fn guessed(name: &str) -> &'static str {
    let ext = file_extension(name);
    OTHER_IMAGES.iter().find(|(e, _)| *e == ext).map_or_else(|| guess_mime_type(name), |(_, m)| m)
}

/// The file's type: the one given, unless it says nothing.
pub(super) fn type_of(name: &str, mime: Option<&str>) -> String {
    match mime.map(base).filter(|m| !m.is_empty() && m != "application/octet-stream") {
        Some(m) if m == "application/x-pdf" => PDF_MIME.to_owned(),
        Some(m) => m,
        None => guessed(name).to_owned(),
    }
}

pub(super) fn svg_plan(size: usize, path: Option<&str>, caps: Caps) -> Plan {
    let mime = SVG.to_owned();
    let refusal = if !caps.embed {
        NO_EMBED
    } else if size > MAX_EMBED_BYTES {
        TOO_LARGE
    } else {
        return Plan::Embed { mime };
    };
    // Claude can still read the file where it lies.
    match path {
        Some(path) => Plan::Link { mime, path: path.to_owned() },
        None => Plan::Refuse(refusal),
    }
}

/// Claude's own rule for `file`, or None where the shared rule holds.
pub(super) fn plan(file: &Incoming, caps: Caps) -> Option<Plan> {
    let mime = type_of(&file.name, file.mime.as_deref());
    if mime == PDF_MIME {
        return Some(if !caps.embed {
            Plan::Refuse(NO_EMBED)
        } else if file.size > MAX_PDF_BYTES {
            Plan::Refuse(PDF_TOO_LARGE)
        } else {
            Plan::EmbedBlob { mime }
        });
    }
    if mime == SVG {
        return Some(svg_plan(file.size, file.path.as_deref(), caps));
    }
    (is_image_mime(&mime) && inline_type(&mime).is_none()).then_some(Plan::Refuse(IMAGE_TYPE))
}

/// `file` with the type Claude expects, for the shared rule.
pub(super) fn normalized(file: &Incoming) -> Cow<'_, Incoming> {
    let mime = type_of(&file.name, file.mime.as_deref());
    match inline_type(&mime) {
        Some(known) if file.mime.as_deref() != Some(known) => Cow::Owned(Incoming { mime: Some(known.to_owned()), ..file.clone() }),
        _ => Cow::Borrowed(file),
    }
}

/// Whether a picked path goes by [`super::attach::plan_file`] for Claude: a PDF, an SVG, or an
/// image it can't take.
pub fn reads_picked(path: &str) -> bool {
    let mime = guessed(basename(path));
    mime == PDF_MIME || (is_image_mime(mime) && inline_type(mime).is_none())
}

/// The type a picked image is inlined as.
pub fn picked_type(path: &str) -> Option<&'static str> {
    inline_type(guessed(basename(path)))
}

/// The bytes the web reads of a PDF. It reads before it knows the agent.
pub(super) fn pdf_read_limit(name: &str, mime: Option<&str>) -> Option<usize> {
    (type_of(name, mime) == PDF_MIME).then_some(MAX_PDF_BYTES)
}

/// The PDF bytes `attachments` hold.
pub fn pdf_bytes(attachments: &[Attachment]) -> usize {
    attachments.iter().map(|a| if let Attachment::FileBlob { base64, .. } = a { base64_bytes(base64) } else { 0 }).sum()
}

/// Whether `bytes` can join `held` PDF bytes in one message. Readers look for the header in
/// the first 1024 bytes.
pub fn check_pdf(bytes: &[u8], held: usize) -> Result<(), &'static str> {
    if bytes.len().saturating_add(held) > MAX_PDF_BYTES {
        return Err(PDF_TOO_LARGE);
    }
    if !bytes[..bytes.len().min(1024)].windows(5).any(|w| w == b"%PDF-") {
        return Err(NOT_PDF);
    }
    Ok(())
}

/// `attachments` as a send to this agent carries them. The agent may have changed since they
/// were staged: an SVG staged inline goes to Claude as text, and what the agent can't read
/// stops the send.
pub fn for_send(attachments: &[Attachment], claude: bool) -> Result<Cow<'_, [Attachment]>, &'static str> {
    if !claude {
        return if attachments.iter().any(|a| matches!(a, Attachment::FileBlob { .. })) { Err(PDF_ONLY_CLAUDE) } else { Ok(Cow::Borrowed(attachments)) };
    }
    let stale = |a: &Attachment| matches!(a, Attachment::Image { mime_type, .. } if inline_type(mime_type) != Some(mime_type.as_str()));
    if !attachments.iter().any(stale) {
        return Ok(Cow::Borrowed(attachments));
    }
    attachments
        .iter()
        .map(|a| match a {
            Attachment::Image { id, name, mime_type, base64 } if stale(a) => {
                if let Some(known) = inline_type(mime_type) {
                    return Ok(Attachment::Image { id: id.clone(), name: name.clone(), mime_type: known.to_owned(), base64: base64.clone() });
                }
                if base(mime_type) != SVG {
                    return Err(STAGED_IMAGE_TYPE);
                }
                let bytes = super::uri::base64_decode(base64).ok_or(STAGED_IMAGE_TYPE)?;
                if bytes.len() > MAX_EMBED_BYTES {
                    return Err(STAGED_IMAGE_TYPE);
                }
                Ok(Attachment::FileEmbed { id: id.clone(), name: name.clone(), mime_type: SVG.to_owned(), text: String::from_utf8_lossy(&bytes).into_owned(), size: bytes.len() })
            }
            other => Ok(other.clone()),
        })
        .collect::<Result<Vec<_>, _>>()
        .map(Cow::Owned)
}

/// Why a launch must not send `send` to the agent of `config_id`: a launch on another computer
/// can land on an agent other than the one its PDF was staged for.
pub fn launch_refusal(send: &super::Send, config_id: &str, config: Option<&Value>) -> Option<&'static str> {
    let super::Send::Blocks { wire, .. } = send else { return None };
    (wire.iter().any(|b| model::acp::pdf_block::pdf_blob(b).is_some()) && !is_claude(config_id, config)).then_some(PDF_ONLY_CLAUDE)
}
