//! A PDF a prompt carries as an embedded `resource` blob, which Claude Agent ACP reads
//! (`src/blob-resources.ts`).

use serde_json::Value;

pub const PDF_MIME: &str = "application/pdf";

/// The most PDF bytes one prompt carries. `/ws` takes 16 MiB a frame, and a resend or a
/// handoff sends the blocks twice (`content` and `displayContent`): 5 MiB is 6.7 MiB of
/// base64, 13.3 MiB twice.
pub const MAX_PDF_BYTES: usize = 5 * 1024 * 1024;

/// The base64 of a PDF resource block.
pub fn pdf_blob(block: &Value) -> Option<&str> {
    if block.get("type")?.as_str()? != "resource" {
        return None;
    }
    let resource = block.get("resource")?;
    if resource.get("mimeType")?.as_str()? != PDF_MIME || resource.get("text").is_some() {
        return None;
    }
    resource.get("blob")?.as_str()
}

/// A block of a user's prompt as the transcript keeps it. A PDF within the cap stays whole, as
/// it does in the sender's own bubble and in history: the bubble draws its file card and Retry
/// sends it again. Every other block takes the live clamp.
pub(crate) fn prompt_block(block: Value) -> Value {
    if pdf_blob(&block).is_some_and(|blob| blob.len() <= MAX_PDF_BYTES.div_ceil(3) * 4) {
        return block;
    }
    super::clamp::content_block(block)
}
