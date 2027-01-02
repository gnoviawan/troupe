//! The attachment rules for OpenCode 2. It passes PNG, JPEG, GIF and WebP images to the model
//! and silently leaves out other image types. It reads a PDF sent as a `resource` blob or as a
//! file link, and refuses a prompt with an empty image or a file over 20 MiB.

use std::borrow::Cow;

use model::acp::pdf_block::{MAX_PDF_BYTES, PDF_MIME};
use serde_json::Value;

use super::attach::{Caps, Incoming, MAX_EMBED_BYTES, MAX_IMAGE_BYTES, NO_EMBED, Plan, base64_bytes, is_image_mime};
use super::attach_claude::{self, NOT_PDF, PDF_TOO_LARGE, base, guessed, inline_type, svg_plan, type_of};
use super::send::{Attachment, basename};

pub const IMAGE_TYPE: &str = "OpenCode can't read this image type. Use PNG, JPEG, GIF or WebP.";
pub const EMPTY_IMAGE: &str = "This image is empty";
pub const STAGED_IMAGE_TYPE: &str = "OpenCode can't read an attached image. Remove it or use PNG, JPEG, GIF or WebP.";
pub const STAGED_EMPTY_IMAGE: &str = "An attached image is empty. Remove it to send.";
pub const TOO_MUCH: &str = "Attachments too large together (max 5 MB per message)";

pub(super) const REFUSALS: [&str; 2] = [IMAGE_TYPE, EMPTY_IMAGE];

/// The most inline bytes one message carries. `/ws` takes 16 MiB a frame and a resend carries
/// the blocks twice, as for [`MAX_PDF_BYTES`].
pub const MAX_MESSAGE_BYTES: usize = MAX_PDF_BYTES;
/// The largest file OpenCode reads from a link.
pub const MAX_LINK_BYTES: usize = 20 * 1024 * 1024;

const SVG: &str = "image/svg+xml";

/// OpenCode's own rule for `file`, or None where the shared rule holds.
pub(super) fn plan(file: &Incoming, caps: Caps) -> Option<Plan> {
    let mime = type_of(&file.name, file.mime.as_deref());
    let link = |mime: &str| file.path.clone().map(|path| Plan::Link { mime: mime.to_owned(), path });
    if mime == PDF_MIME {
        if caps.embed && file.size <= MAX_PDF_BYTES {
            return Some(Plan::EmbedBlob { mime });
        }
        return Some(match link(PDF_MIME) {
            Some(link) if file.size <= MAX_LINK_BYTES => link,
            _ if !caps.embed => Plan::Refuse(NO_EMBED),
            _ => Plan::Refuse(PDF_TOO_LARGE),
        });
    }
    if mime == SVG {
        return Some(svg_plan(file.size, file.path.as_deref(), caps));
    }
    if !is_image_mime(&mime) {
        return None;
    }
    let Some(known) = inline_type(&mime) else { return Some(Plan::Refuse(IMAGE_TYPE)) };
    if file.size == 0 {
        return Some(Plan::Refuse(EMPTY_IMAGE));
    }
    if file.size > MAX_MESSAGE_BYTES && file.size <= MAX_LINK_BYTES {
        if let Some(link) = link(known) {
            return Some(link);
        }
        if caps.temp_files && file.size <= MAX_IMAGE_BYTES {
            return Some(Plan::TempLink { mime: known.to_owned() });
        }
    }
    None
}

/// Whether a picked path goes by [`super::attach::plan_file`].
pub fn reads_picked(path: &str) -> bool {
    let mime = guessed(basename(path));
    mime == PDF_MIME || is_image_mime(mime)
}

/// Whether `bytes` start as a PDF does. OpenCode finds a PDF by its first bytes.
pub fn check_pdf(bytes: &[u8]) -> Result<(), &'static str> {
    attach_claude::check_pdf(bytes, 0)?;
    if bytes.starts_with(b"%PDF-") { Ok(()) } else { Err(NOT_PDF) }
}

/// The bytes `a` puts in the message itself.
pub fn inline_bytes(a: &Attachment) -> usize {
    match a {
        Attachment::Image { base64, .. } | Attachment::FileBlob { base64, .. } => base64_bytes(base64),
        Attachment::FileEmbed { text, .. } => text.len(),
        Attachment::FileRef { .. } => 0,
    }
}

pub fn total_bytes(attachments: &[Attachment]) -> usize {
    attachments.iter().map(inline_bytes).sum()
}

/// `attachments` as a send to OpenCode carries them. They may have been staged for another agent.
pub fn for_send(attachments: &[Attachment]) -> Result<Cow<'_, [Attachment]>, &'static str> {
    if total_bytes(attachments) > MAX_MESSAGE_BYTES {
        return Err(TOO_MUCH);
    }
    let stale = |a: &Attachment| match a {
        Attachment::Image { mime_type, base64, .. } => base64.is_empty() || inline_type(mime_type) != Some(mime_type.as_str()),
        Attachment::FileRef { mime_type, .. } => is_image_mime(mime_type) && base(mime_type) != SVG && inline_type(mime_type).is_none(),
        _ => false,
    };
    if !attachments.iter().any(stale) {
        return Ok(Cow::Borrowed(attachments));
    }
    attachments
        .iter()
        .map(|a| match a {
            Attachment::Image { base64, .. } if base64.is_empty() => Err(STAGED_EMPTY_IMAGE),
            Attachment::Image { id, name, mime_type, base64 } if stale(a) => {
                if let Some(known) = inline_type(mime_type) {
                    return Ok(Attachment::Image { id: id.clone(), name: name.clone(), mime_type: known.to_owned(), base64: base64.clone() });
                }
                if base(mime_type) != SVG {
                    return Err(STAGED_IMAGE_TYPE);
                }
                let bytes = super::uri::base64_decode(base64).filter(|b| b.len() <= MAX_EMBED_BYTES).ok_or(STAGED_IMAGE_TYPE)?;
                Ok(Attachment::FileEmbed { id: id.clone(), name: name.clone(), mime_type: SVG.to_owned(), text: String::from_utf8_lossy(&bytes).into_owned(), size: bytes.len() })
            }
            other if stale(other) => Err(STAGED_IMAGE_TYPE),
            other => Ok(other.clone()),
        })
        .collect::<Result<Vec<_>, _>>()
        .map(Cow::Owned)
}

/// Why a launch must not send `send` to the agent that answered with `capabilities`.
pub fn launch_refusal(send: &super::Send, config_id: &str, config: Option<&Value>, capabilities: Option<&Value>) -> Option<&'static str> {
    if capabilities.and_then(model::acp::opencode::capability).is_some() {
        return None;
    }
    attach_claude::launch_refusal(send, config_id, config)
}

#[cfg(test)]
#[path = "attach_opencode_tests.rs"]
mod tests;
