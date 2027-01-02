//! Attachments for a composer that sends to OpenCode 2. The rules are in
//! `ui::composer::attach_opencode`.

use std::borrow::Cow;
use std::path::Path;

use model::acp::pdf_block::MAX_PDF_BYTES;
use ui::composer::Attachment;
use ui::composer::attach::{self, Caps, Incoming, Plan};
use ui::composer::attach_opencode::{self as rules, MAX_MESSAGE_BYTES};

use super::{read_bounded, write_temp};
use crate::State;
use crate::composer::Host;

impl State {
    /// Stages a picked image or PDF by OpenCode's rules. False leaves it to the shared rule.
    pub(super) fn pick_for_opencode(&mut self, caps: Caps, path: &Path, name: &str, staged: &mut Vec<Attachment>) -> bool {
        let shown = path.to_string_lossy().into_owned();
        if !caps.opencode || !rules::reads_picked(&shown) {
            return false;
        }
        let size = std::fs::metadata(path).ok().filter(|m| m.is_file()).map(|m| m.len() as usize);
        let result = size.ok_or(attach::READ_FAILED).and_then(|size| {
            let file = Incoming { name: name.to_owned(), mime: None, size, path: Some(shown) };
            let limit = match attach::plan_file(&file, caps) {
                Plan::EmbedBlob { .. } => MAX_PDF_BYTES,
                Plan::Embed { .. } => attach::MAX_EMBED_BYTES,
                _ => attach::MAX_IMAGE_BYTES,
            };
            self.stage(caps, &file, &mut || read_bounded(path, limit))
        });
        match result {
            Ok(a) => staged.push(a),
            Err(why) => {
                log::info!("[acp-opencode] picked file refused: {why}");
                self.toast_error(why, "");
            }
        }
        true
    }

    pub(super) fn stage_opencode_pdf(&mut self, name: String, mime_type: String, bytes: Option<Vec<u8>>) -> Result<Attachment, &'static str> {
        let bytes = bytes.ok_or(attach::READ_FAILED)?;
        rules::check_pdf(&bytes).inspect_err(|why| log::info!("[acp-opencode] PDF refused ({} bytes): {why}", bytes.len()))?;
        log::info!("[acp-opencode] staging a PDF of {} bytes", bytes.len());
        Ok(Attachment::FileBlob { id: self.attachment_id(), name, mime_type, base64: ui::composer::base64(&bytes) })
    }

    /// Keeps one message's inline bytes under the cap. Where the agent reads this machine's
    /// files, an image or PDF over it goes as a file link; elsewhere it is refused.
    pub(super) fn within_opencode_cap(&mut self, host: &Host, staged: Vec<Attachment>) -> Vec<Attachment> {
        let mut held = self.draft(host).map_or(0, |d| rules::total_bytes(&d.attachments));
        let local = self.host_is_local();
        let (mut kept, mut refused) = (Vec::with_capacity(staged.len()), 0);
        for a in staged {
            let size = rules::inline_bytes(&a);
            if size == 0 || held + size <= MAX_MESSAGE_BYTES {
                held += size;
                kept.push(a);
                continue;
            }
            match local.then(|| as_link(&a)).flatten() {
                Some(link) => {
                    log::info!("[acp-opencode] an attachment over the message cap goes as a file link");
                    kept.push(link);
                }
                None => refused += 1,
            }
        }
        if refused > 0 {
            log::info!("[acp-opencode] {refused} attachment(s) refused: over the cap of one message");
            self.toast_error(rules::TOO_MUCH, "");
        }
        kept
    }

    pub(super) fn opencode_attachments<'a>(&self, host: &Host, attachments: &'a [Attachment]) -> Result<Cow<'a, [Attachment]>, &'static str> {
        let sent = rules::for_send(attachments);
        if let Err(why) = &sent {
            log::warn!("[acp-opencode] send from {} stopped: {why}", host.log_key());
        }
        sent
    }
}

fn as_link(a: &Attachment) -> Option<Attachment> {
    let (Attachment::Image { id, name, mime_type, base64 } | Attachment::FileBlob { id, name, mime_type, base64 }) = a else {
        return None;
    };
    let path = write_temp(&ui::composer::base64_decode(base64)?, &attach::safe_temp_name(name))?;
    let preview_url = matches!(a, Attachment::Image { .. }).then(String::new);
    Some(Attachment::FileRef { id: id.clone(), name: name.clone(), mime_type: mime_type.clone(), path, preview_url, app_owned_temp: true })
}
