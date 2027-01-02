//! Attachments for a composer that sends to Claude Agent ACP. The rules are in
//! `ui::composer::attach_claude`; this finds the agent and stages what only Claude takes.

use std::borrow::Cow;
use std::path::Path;

use model::acp::pdf_block::MAX_PDF_BYTES;
use serde_json::Value;
use ui::composer::Attachment;
use ui::composer::attach::{self, Caps, Incoming, PathPlan};
use ui::composer::attach_claude;

use super::read_bounded;
use crate::State;
use crate::composer::Host;

/// What `pickFiles` makes of a picked path.
pub(super) fn plan_path(path: &str, caps: Caps) -> PathPlan {
    let plan = attach::plan_path(path, caps.image);
    match attach_claude::picked_type(path).filter(|_| caps.claude && plan == PathPlan::Unsupported) {
        Some(mime) if caps.image => PathPlan::Inline { mime: mime.to_owned() },
        Some(mime) => PathPlan::Link { mime: mime.to_owned(), thumb: true },
        None => plan,
    }
}

impl State {
    pub(crate) fn config_is_claude(&self, id: &str) -> bool {
        if attach_claude::is_claude(id, None) {
            return true;
        }
        if let Some(config) = self.session.composer.agents.iter().find(|a| a.id == id) {
            return attach_claude::is_claude(id, Some(&config.raw));
        }
        self.session
            .chat
            .acp
            .agent_configs
            .iter()
            .find(|c| c.get("id").and_then(Value::as_str) == Some(id))
            .is_some_and(|c| attach_claude::is_claude(id, Some(&Value::Object(c.clone()))))
    }

    /// The config of the agent `host` sends to: an armed switch's target, a chat's own, or the
    /// launcher's pick.
    fn attach_config(&self, host: &Host) -> Option<String> {
        match host {
            Host::Chat(id) => self.armed_config(id).or_else(|| self.chat_config_id(id)),
            Host::Launcher(_) => self.shown_agent(host).map(|a| a.id.clone()),
            // Who reads the files is not known while they wait.
            Host::Group(_) | Host::Today => None,
        }
    }

    pub(super) fn attaches_for_claude(&self, host: &Host) -> bool {
        self.attach_config(host).is_some_and(|id| self.config_is_claude(&id))
    }

    pub(super) fn stage_blob(&mut self, name: String, mime_type: String, bytes: Option<Vec<u8>>) -> Result<Attachment, &'static str> {
        let bytes = bytes.ok_or(attach::READ_FAILED)?;
        attach_claude::check_pdf(&bytes, 0).inspect_err(|why| log::info!("[composer] PDF refused ({} bytes): {why}", bytes.len()))?;
        log::info!("[composer] staging a PDF of {} bytes for Claude", bytes.len());
        Ok(Attachment::FileBlob { id: self.attachment_id(), name, mime_type, base64: ui::composer::base64(&bytes) })
    }

    /// `staged` without the PDFs that would take the draft past one message's cap.
    pub(super) fn within_pdf_cap(&mut self, host: &Host, staged: Vec<Attachment>) -> Vec<Attachment> {
        if attach_claude::pdf_bytes(&staged) == 0 {
            return staged;
        }
        let mut held = self.draft(host).map_or(0, |d| attach_claude::pdf_bytes(&d.attachments));
        let before = staged.len();
        let kept: Vec<Attachment> = staged
            .into_iter()
            .filter(|a| {
                let size = attach_claude::pdf_bytes(std::slice::from_ref(a));
                let fits = size == 0 || held + size <= MAX_PDF_BYTES;
                if fits {
                    held += size;
                }
                fits
            })
            .collect();
        if kept.len() < before {
            log::info!("[composer] {} PDF(s) refused: over the cap of one message", before - kept.len());
            self.toast_error(attach_claude::PDF_TOO_LARGE, "");
        }
        kept
    }

    /// Stages a picked path Claude has its own rule for. False leaves it to the shared rule.
    pub(super) fn pick_for_claude(&mut self, caps: Caps, path: &Path, name: &str, staged: &mut Vec<Attachment>) -> bool {
        let shown = path.to_string_lossy().into_owned();
        if !caps.claude || !attach_claude::reads_picked(&shown) {
            return false;
        }
        let size = std::fs::metadata(path).ok().filter(|m| m.is_file()).map(|m| m.len() as usize);
        let result = size.ok_or(attach::READ_FAILED).and_then(|size| {
            let file = Incoming { name: name.to_owned(), mime: None, size, path: Some(shown) };
            let limit = match attach::plan_file(&file, caps) {
                attach::Plan::EmbedBlob { .. } => MAX_PDF_BYTES,
                _ => attach::MAX_EMBED_BYTES,
            };
            self.stage(caps, &file, &mut || read_bounded(path, limit))
        });
        match result {
            Ok(a) => staged.push(a),
            Err(why) => {
                log::info!("[composer] picked file refused for Claude: {why}");
                self.toast_error(why, "");
            }
        }
        true
    }

    /// The draft's attachments as `host`'s agent takes them.
    pub(crate) fn attachments_for_send<'a>(&self, host: &Host, attachments: &'a [Attachment]) -> Result<Cow<'a, [Attachment]>, &'static str> {
        if attachments.is_empty() {
            return Ok(Cow::Borrowed(attachments));
        }
        if self.opencode_host(host) {
            return self.opencode_attachments(host, attachments);
        }
        // An agent this client can't name gets the attachments as they were staged.
        let Some(config) = self.attach_config(host) else { return Ok(Cow::Borrowed(attachments)) };
        let sent = attach_claude::for_send(attachments, self.config_is_claude(&config));
        match &sent {
            Err(why) => log::warn!("[composer] send from {} stopped: {why}", host.log_key()),
            Ok(Cow::Owned(_)) => log::info!("[composer] adapted staged images for Claude"),
            Ok(Cow::Borrowed(_)) => {}
        }
        sent
    }
}
