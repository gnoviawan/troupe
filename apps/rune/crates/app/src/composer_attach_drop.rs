//! Desktop file drops and the web drop hit-test. A large file is read off the UI thread.
//! The web drag uses the zones the last frame recorded.

use std::path::PathBuf;

#[cfg(not(target_arch = "wasm32"))]
use std::sync::Arc;

use ui::composer::attach::{self, Incoming, Plan};

#[cfg(target_arch = "wasm32")]
use super::DropZone;
#[cfg(not(target_arch = "wasm32"))]
use super::DroppedRead;
use super::{BACKGROUND_READ, read_bounded};
use crate::State;
use crate::composer::Host;

impl State {
    /// A desktop drop: files on this machine, by `addFiles`' rule, an image the agent can't
    /// take linked where it lies, but only when the server is on this machine too: a remote
    /// host gets no path (inline bytes, or a refusal, as on the web). A file past
    /// [`BACKGROUND_READ`] is read off the UI thread.
    pub(crate) fn attach_dropped(&mut self, host: &Host, paths: &[PathBuf]) {
        let host = self.live_host(host);
        if self.refused_while_restarting(&host) || self.composer_locked(&host) {
            return;
        }
        let caps = self.attach_caps(&host);
        let epoch = self.host_mount_epoch(&host);
        let (mut staged, mut refusals, mut later) = (Vec::new(), Vec::new(), Vec::new());
        for path in paths {
            let Ok(meta) = std::fs::metadata(path) else {
                refusals.push(attach::READ_FAILED);
                continue;
            };
            if meta.is_dir() {
                refusals.push(attach::UNSUPPORTED);
                continue;
            }
            let shown = self.attaches_by_path(&host).then(|| path.to_string_lossy().into_owned());
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let incoming = Incoming {
                name,
                mime: None,
                size: meta.len() as usize,
                path: shown,
            };
            let plan = attach::plan_file(&incoming, caps);
            // `stage` reads only when the plan needs bytes. A refusal, or a link past the
            // thumbnail cap, does not read the file.
            let read_limit = match &plan {
                Plan::Image { .. } | Plan::TempLink { .. } | Plan::Link { .. }
                    if incoming.size <= attach::MAX_IMAGE_BYTES =>
                {
                    Some(attach::MAX_IMAGE_BYTES)
                }
                Plan::Embed { .. } => Some(attach::MAX_EMBED_BYTES),
                Plan::EmbedBlob { .. } => Some(model::acp::pdf_block::MAX_PDF_BYTES),
                _ => None,
            };
            let defer = cfg!(not(target_arch = "wasm32"))
                && read_limit.is_some_and(|limit| limit > BACKGROUND_READ)
                && incoming.size > BACKGROUND_READ
                && self.waker.is_some();
            if defer && let Some(limit) = read_limit {
                later.push((path.clone(), incoming, limit));
                continue;
            }
            let mut read = || read_limit.and_then(|limit| read_bounded(path, limit));
            match self.stage(caps, &incoming, &mut read) {
                Ok(attachment) => staged.push(attachment),
                Err(why) => refusals.push(why),
            }
        }
        self.push_attachments(&host, staged);
        self.toast_read_failures(&refusals);
        self.toast_refusals(&refusals);
        self.defer_drop_reads(host, epoch, later);
    }

    /// Reads `later` on a background thread. The caller only queues this when a waker is set.
    fn defer_drop_reads(&self, host: Host, epoch: u64, later: Vec<(PathBuf, Incoming, usize)>) {
        if later.is_empty() {
            return;
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (host, epoch, later);
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let Some(wake) = self.waker.clone() else {
                return;
            };
            log::info!(
                "[composer] reading {} dropped file(s) off the UI thread",
                later.len()
            );
            let queue = Arc::clone(&self.session.composer.attach.reads);
            std::thread::spawn(move || {
                let mut ready = Vec::with_capacity(later.len());
                for (path, incoming, limit) in later {
                    let bytes = read_bounded(&path, limit);
                    if bytes.is_none() {
                        log::warn!("[composer] a dropped file could not be read");
                    }
                    ready.push(DroppedRead {
                        host: host.clone(),
                        epoch,
                        incoming,
                        bytes,
                    });
                }
                match queue.lock() {
                    Ok(mut guard) => guard.extend(ready),
                    Err(poisoned) => poisoned.into_inner().extend(ready),
                }
                wake();
            });
        }
    }

    /// The composer accepts a file drop (`canDropPaste`): it is on screen and not locked.
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    pub(crate) fn composer_drop_enabled(&self, host: &Host) -> bool {
        if self.session.host.is_none() {
            return false;
        }
        match host {
            Host::Launcher(id) => self.session.composer.launching.is_none() && self.launcher_ready(id),
            Host::Group(id) => !self.group_box_locked(id),
            Host::Today => !self.routines_locked(),
            Host::Chat(id) => {
                if self.restart_pending(id) {
                    return false;
                }
                self.session.chat.loaded.contains(id) && !self.chat_waits_for_resume(id)
            }
        }
    }

    /// Records the composers drawn last frame so a web file drag can hit-test them.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn publish_composer_drop_zones(&self, cx: &rune::Cx<State>) {
        let shown = self.session.composer.attach.shown.borrow().clone();
        let mut zones = Vec::new();
        for host in shown {
            if !self.composer_drop_enabled(&host) {
                continue;
            }
            let key = format!("{}-tray", host.key());
            if let Some(rect) = cx.layout(&key) {
                zones.push(DropZone {
                    host: host.clone(),
                    epoch: self.host_mount_epoch(&host),
                    rect,
                });
            }
        }
        let size = cx.layout_size("troupe-root").unwrap_or([0.0, 0.0]);
        crate::composer_attach_web::publish_zones(zones, (size[0], size[1]));
        let face = self.face_drops().and_then(|inbox| Some((cx.layout(crate::crew::face_picker::DROP)?, inbox)));
        crate::composer_attach_web::publish_face_zone(face);
    }

    /// A web drag moved onto a composer, or left every composer.
    #[cfg(target_arch = "wasm32")]
    pub(super) fn apply_web_hover(&mut self) -> bool {
        let Some(over) = crate::composer_attach_web::take_hover() else {
            return false;
        };
        let active: Vec<Host> = self
            .session.composer
            .drafts
            .iter()
            .filter(|(_, draft)| draft.drop_active)
            .map(|(host, _)| host.clone())
            .collect();
        let mut changed = false;
        for host in active {
            if over.as_ref() != Some(&host) {
                self.draft_mut(&host).drop_active = false;
                changed = true;
            }
        }
        if let Some(host) = over
            && self.composer_drop_enabled(&host)
            && !self.draft(&host).is_some_and(|draft| draft.drop_active)
        {
            self.draft_mut(&host).drop_active = true;
            changed = true;
        }
        changed
    }

    /// Stages desktop drops whose bytes were read on a background thread.
    pub(super) fn drain_deferred_drops(&mut self) -> bool {
        let ready = match self.session.composer.attach.reads.lock() {
            Ok(mut queue) => std::mem::take(&mut *queue),
            Err(poisoned) => std::mem::take(&mut *poisoned.into_inner()),
        };
        if ready.is_empty() {
            return false;
        }
        for item in ready {
            if item.epoch != self.host_mount_epoch(&item.host) {
                log::info!(
                    "[composer] ignored a late drop read for unmounted {}",
                    item.host.log_key()
                );
                continue;
            }
            let host = self.live_host(&item.host);
            if self.refused_while_restarting(&host) || self.composer_locked(&host) {
                continue;
            }
            let caps = self.attach_caps(&host);
            let mut bytes = item.bytes;
            match self.stage(caps, &item.incoming, &mut || bytes.take()) {
                Ok(attachment) => self.push_attachments(&host, vec![attachment]),
                Err(why) => {
                    self.toast_read_failures(&[why]);
                    self.toast_refusals(&[why]);
                }
            }
        }
        true
    }
}
