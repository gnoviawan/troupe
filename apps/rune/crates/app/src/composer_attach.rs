//! The composer's attachments (`useComposerAttachments`): the Attach row and the phone's
//! Camera, Photos and Files tiles open the system file picker on the desktop and a file input
//! on the web; files dropped on a composer and pasted images attach too. The rules live in
//! `ui::composer::attach`; this module reads the bytes, writes the desktop's temp files, keeps
//! the chips' pictures and draws the phone's image viewer.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

#[cfg(not(target_arch = "wasm32"))]
use rune::FileDialogOptions;
use rune::{El, Tx};
use theme::Tokens;
use ui::composer::Attachment;
use ui::composer::attach::{self, Caps, Incoming, PathPlan, Plan};
use ui::composer::attachments::{row_key, tile_key};
use ui::composer::view::AttachAct;
use ui::composer::viewer::{VIEWER, ViewerItem};

use crate::State;
use crate::composer::Host;

/// A file read by bytes: a paste or the web's file input. `bytes` stays empty for a file too
/// large for any inline use, which the rules then refuse by its size.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReadFile {
    pub name: String,
    pub mime: Option<String>,
    pub size: usize,
    pub bytes: Vec<u8>,
}

/// `handlePaste`: a paste that carries files attaches them, and the text beside those files
/// does not also type into the field.
pub(crate) fn paste_swallows_text(file_count: usize) -> bool {
    file_count > 0
}

/// A desktop drop whose bytes were read off the UI thread. `bytes` is `None` when the read failed.
struct DroppedRead {
    host: Host,
    epoch: u64,
    incoming: Incoming,
    bytes: Option<Vec<u8>>,
}

/// One composer that can take a file drop on the web, in window points.
#[derive(Clone, Debug)]
pub(crate) struct DropZone {
    pub host: Host,
    pub epoch: u64,
    pub rect: [f32; 4],
}

/// The topmost zone under `(x, y)`. Later zones are drawn above earlier ones.
pub(crate) fn zone_at(zones: &[DropZone], x: f32, y: f32) -> Option<&DropZone> {
    zones.iter().rev().find(|zone| {
        let [left, top, w, h] = zone.rect;
        x >= left && x < left + w && y >= top && y < top + h
    })
}

/// A dropped file larger than this is read on a background thread. Smaller files stay on the
/// drop callback so the chip appears in the same frame.
const BACKGROUND_READ: usize = 256 * 1024;

/// Files the web's file input or a drop on the page read, for the next poll.
#[derive(Clone, Debug, Default)]
pub struct Arrival {
    /// The composer that asked; a page drop names none and goes to the last one used.
    pub host: Option<Host>,
    /// Mount epoch captured when the read started, invalidated if `host` unmounts meanwhile.
    pub epoch: u64,
    pub files: Vec<ReadFile>,
    /// Files the browser could not read.
    pub failed: usize,
    /// A picture for a teammate's face is being read. What comes of it has the same `epoch`.
    pub reading: bool,
    /// A picker answered (files, or a cancel) for a press that asked for the prompt back, as
    /// React's add menu does when it closes.
    pub refocus: bool,
}

/// Which picker a press asks for (`BrowserPickOptions`): the phone's Camera and Photos take
/// images only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickKind {
    Files,
    Photos,
    Camera,
    /// One picture, of a kind Troupe opens by itself: a phone turns its own into one of these, and its
    /// sheet has the camera too. The system's own picker needs no kind.
    #[cfg(target_arch = "wasm32")]
    Picture,
}

/// The attachments' shared state on `ComposerUi`.
#[derive(Default)]
pub struct AttachUi {
    /// The last attachment id minted (`att-<n>`).
    pub seq: u64,
    /// Each staged picture, decoded once, by attachment id.
    pub thumbs: BTreeMap<String, rune::Image>,
    /// The composer the phone's viewer shows an attachment of, and which.
    pub viewer: Option<(Host, usize)>,
    /// The composer last focused, typed in, pasted into or picked for: a page drop on the web
    /// lands here while it is on screen.
    pub last_host: Option<Host>,
    /// The composer whose field has focus now: a paste of files on the web lands only here.
    pub focused: Option<Host>,
    /// Shared mirror of `(focused, mount_epoch)` read synchronously at `paste` event time before async reads.
    pub paste_target: Rc<RefCell<Option<(Host, u64)>>>,
    /// Monotonic mount epoch per composer host, incremented when a chat panel unmounts so pending async reads drop.
    pub mount_epochs: BTreeMap<Host, u64>,
    /// The composers the last frame drew, in drawing order: a page drop only lands in one.
    pub shown: RefCell<Vec<Host>>,
    /// The temp files each chat's sent prompts link (`registerSessionTempFiles`): the agent
    /// reads them during the turn, so they are deleted when the session closes.
    pub session_temps: BTreeMap<String, BTreeSet<String>>,
    pub inbox: Rc<RefCell<Vec<Arrival>>>,
    /// A picker answered: the prompt takes focus on the next poll (`refocus_field`).
    pub pick_refocus: Option<Host>,
    /// The box that just got something: the next poll brings it into view, for a phone's row that
    /// scrolls.
    pub added: Option<Host>,
    /// Desktop drops read off the UI thread land here. The next poll stages them.
    reads: Arc<Mutex<Vec<DroppedRead>>>,
}

/// Captures the composer and its mount epoch when a web `paste` event fires, before async file reads run.
#[cfg_attr(not(any(test, target_arch = "wasm32")), allow(dead_code))]
pub fn capture_paste_host(target: &Rc<RefCell<Option<(Host, u64)>>>) -> Option<(Host, u64)> {
    target.borrow().clone()
}

#[cfg(not(target_arch = "wasm32"))]
const TEMP_PREFIX: &str = "faizui-";

impl State {
    /// What the composer's agent takes. The launcher's agent starts on Send, so its images and
    /// embeds are checked then; the desktop writes temp files its local server's agent reads,
    /// but only while the server is on this machine (`host_is_local`). Against a remote host
    /// it stages as the web does: inline bytes, no path or temp file the server cannot read.
    pub(crate) fn attach_caps(&self, host: &Host) -> Caps {
        Caps {
            image: self.image_capable(host).unwrap_or(true),
            embed: self.embed_capable(host).unwrap_or(true),
            temp_files: self.attaches_by_path(host),
            claude: self.attaches_for_claude(host),
            opencode: self.opencode_host(host),
        }
    }

    /// A chat's agent reads a file where it lies, while the server is on this machine. A group
    /// keeps what is sent to it, so it is given the bytes.
    pub(crate) fn attaches_by_path(&self, host: &Host) -> bool {
        self.host_is_local() && !matches!(host, Host::Group(_))
    }

    fn attachment_id(&mut self) -> String {
        self.session.composer.attach.seq += 1;
        format!("att-{}", self.session.composer.attach.seq)
    }

    /// `Some` when `bytes` became the chip's picture. The string is empty: the UI draws the
    /// decoded thumb, not a `data:` URL.
    fn thumb_mark(&mut self, id: &str, bytes: &[u8]) -> Option<String> {
        if bytes.is_empty() || bytes.len() > attach::MAX_IMAGE_BYTES {
            return None;
        }
        self.keep_thumb(id, bytes);
        Some(String::new())
    }

    /// Decodes a staged picture for its chip and the viewer.
    fn keep_thumb(&mut self, id: &str, bytes: &[u8]) {
        if bytes.is_empty() || bytes.len() > attach::MAX_IMAGE_BYTES {
            return;
        }
        if let Some(cache) = &self.session.viewers.images {
            let image = cache.load(model::picture_bytes::picture_bytes(bytes));
            self.session.composer.attach.thumbs.insert(id.to_owned(), image);
        }
    }

    /// The chips' pictures for a draft, in order.
    pub(crate) fn attachment_thumbs(&self, attachments: &[Attachment]) -> Vec<Option<rune::Image>> {
        attachments.iter().map(|a| self.session.composer.attach.thumbs.get(a.id()).cloned()).collect()
    }

    fn push_attachments(&mut self, host: &Host, staged: Vec<Attachment>) {
        let staged = if !staged.is_empty() && self.opencode_host(host) { self.within_opencode_cap(host, staged) } else { self.within_pdf_cap(host, staged) };
        if staged.is_empty() {
            return;
        }
        let staged = match host {
            Host::Group(id) => self.group_files_that_fit(id, staged),
            _ => staged,
        };
        log::info!("[composer] staged {} attachment(s) in {}", staged.len(), host.log_key());
        self.session.composer.attach.last_host = Some(host.clone());
        if !staged.is_empty() {
            self.session.composer.attach.added = Some(host.clone());
        }
        self.draft_mut(host).attachments.extend(staged);
    }

    fn toast_refusals(&mut self, refusals: &[&'static str]) {
        let local = self.host_is_local();
        for title in attach::refusal_toasts(refusals) {
            // A remote host cannot link by path, so its refusal drops that advice.
            let title = if title == attach::NO_EMBED && !local { attach::NO_EMBED_REMOTE } else { title };
            self.toast_error(title, "");
        }
    }

    /// One file by `addFiles`' rule; `read` gives its bytes when the rule needs them.
    fn stage(&mut self, caps: Caps, file: &Incoming, read: &mut dyn FnMut() -> Option<Vec<u8>>) -> Result<Attachment, &'static str> {
        let name = if file.name.is_empty() { "file".to_owned() } else { file.name.clone() };
        match attach::plan_file(file, caps) {
            Plan::Refuse(why) => Err(why),
            Plan::Image { mime } => {
                let bytes = read().ok_or(attach::READ_FAILED)?;
                // The file may have grown since its size was read.
                if bytes.len() > attach::MAX_IMAGE_BYTES {
                    return Err(attach::TOO_LARGE);
                }
                let id = self.attachment_id();
                self.keep_thumb(&id, &bytes);
                let name = if file.name.is_empty() { "image".to_owned() } else { file.name.clone() };
                Ok(Attachment::Image { id, name, mime_type: mime, base64: ui::composer::base64(&bytes) })
            }
            Plan::Link { mime, path } => {
                let id = self.attachment_id();
                // The chip draws the decoded thumb. A second base64 `data:` URL of the same bytes is never shown.
                let pictured = !(caps.opencode && !attach::is_image_mime(&mime));
                let preview_url = (pictured && file.size <= attach::MAX_IMAGE_BYTES).then(read).flatten().and_then(|bytes| self.thumb_mark(&id, &bytes));
                Ok(Attachment::FileRef { id, name, mime_type: mime, path, preview_url, app_owned_temp: false })
            }
            Plan::TempLink { mime } => {
                let bytes = read().ok_or(attach::READ_FAILED)?;
                let path = write_temp(&bytes, &attach::safe_temp_name(&file.name)).ok_or(attach::READ_FAILED)?;
                let id = self.attachment_id();
                let preview_url = self.thumb_mark(&id, &bytes);
                Ok(Attachment::FileRef { id, name, mime_type: mime, path, preview_url, app_owned_temp: true })
            }
            Plan::EmbedBlob { mime } if caps.opencode => self.stage_opencode_pdf(name, mime, read()),
            Plan::EmbedBlob { mime } => self.stage_blob(name, mime, read()),
            Plan::Embed { mime } => {
                let bytes = read().ok_or(attach::READ_FAILED)?;
                if bytes.len() > attach::MAX_EMBED_BYTES {
                    return Err(attach::TOO_LARGE);
                }
                let id = self.attachment_id();
                Ok(Attachment::FileEmbed { id, name, mime_type: mime, text: String::from_utf8_lossy(&bytes).into_owned(), size: file.size })
            }
        }
    }

    /// A file read or pick that lands while its empty chat starts again elsewhere: the send it
    /// would join already went, so say so rather than drop it unseen. A group says so too when its
    /// computer takes no files.
    fn refused_while_restarting(&mut self, host: &Host) -> bool {
        if let Host::Group(id) = host {
            return self.group_refuses_files(id);
        }
        let Host::Chat(session) = host else { return false };
        if !self.restart_pending(session) {
            return false;
        }
        log::info!("[composer] a file arrived while its chat starts again; refused");
        self.toasts.push(self.now, ui::overlay::ToastKind::Info, crate::launch::STILL_STARTING, Some("Add the file again once it opens."));
        true
    }

    /// The composer a late file read or pick for `host` belongs in: an empty chat that started
    /// again elsewhere hands its composer to its replacement.
    fn live_host(&self, host: &Host) -> Host {
        let mut host = host.clone();
        while let Host::Chat(session) = &host
            && let Some(next) = self.session.composer.replaced.get(session)
        {
            host = Host::Chat(next.clone());
        }
        host
    }

    /// `handlePaste`'s clipboard image: inline when the agent takes images (10 MB at most),
    /// else a temp file linked by path on the desktop; the web refuses it.
    pub(crate) fn attach_pasted(&mut self, host: &Host, bytes: &[u8]) {
        let host = &self.live_host(host);
        if self.refused_while_restarting(host) {
            return;
        }
        if self.composer_locked(host) {
            return;
        }
        let caps = self.attach_caps(host);
        if caps.image && bytes.len() > attach::MAX_IMAGE_BYTES {
            log::warn!("[composer] pasted image refused: {} bytes", bytes.len());
            self.toast_error(attach::IMAGE_TOO_LARGE, "");
            return;
        }
        let file = Incoming { name: "pasted-image.png".into(), mime: Some("image/png".into()), size: bytes.len(), path: None };
        let mut once = Some(bytes.to_vec());
        match self.stage(caps, &file, &mut || once.take()) {
            Ok(a) => self.push_attachments(host, vec![a]),
            Err(why) if why == attach::READ_FAILED => self.toast_error(attach::PASTE_FAILED, ""),
            Err(why) => self.toast_error(why, ""),
        }
    }

    /// `addFiles`: files read by bytes (the web's input and drops, pastes).
    pub(crate) fn attach_files(&mut self, host: &Host, files: Vec<ReadFile>) {
        let host = &self.live_host(host);
        if self.refused_while_restarting(host) {
            return;
        }
        if self.composer_locked(host) || files.is_empty() {
            return;
        }
        let caps = self.attach_caps(host);
        let (mut staged, mut refusals) = (Vec::new(), Vec::new());
        for file in files {
            let incoming = Incoming { name: file.name.clone(), mime: file.mime.clone(), size: file.size, path: None };
            let mut bytes = Some(file.bytes);
            match self.stage(caps, &incoming, &mut || bytes.take()) {
                Ok(a) => staged.push(a),
                Err(why) => refusals.push(why),
            }
        }
        self.push_attachments(host, staged);
        self.toast_read_failures(&refusals);
        self.toast_refusals(&refusals);
    }

    /// A read or temp write that failed, once per batch (the refusal toasts skip it).
    fn toast_read_failures(&mut self, refusals: &[&'static str]) {
        if refusals.contains(&attach::READ_FAILED) {
            self.toast_error(attach::READ_FAILED, "");
        }
    }

    /// `pickFiles` on the desktop: picked paths link by path; an image is read inline when the
    /// agent takes images, else linked with a thumbnail. A remote host cannot read this
    /// machine's paths, so its picks are read as bytes and staged like a drop.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub(crate) fn attach_paths(&mut self, host: &Host, paths: &[PathBuf]) {
        if !self.attaches_by_path(host) {
            log::info!("[composer] attach: the picked files go as bytes");
            self.attach_dropped(host, paths);
            return;
        }
        let host = &self.live_host(host);
        if self.refused_while_restarting(host) {
            return;
        }
        if self.composer_locked(host) {
            return;
        }
        let caps = self.attach_caps(host);
        let (mut staged, mut unsupported, mut fell) = (Vec::new(), 0, 0);
        for path in paths {
            let shown = path.to_string_lossy().into_owned();
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| shown.clone());
            let link = |s: &mut State, mime: String, preview_url: Option<String>| {
                let id = s.attachment_id();
                (id.clone(), Attachment::FileRef { id, name: name.clone(), mime_type: mime, path: shown.clone(), preview_url, app_owned_temp: false })
            };
            if self.pick_for_claude(caps, path, &name, &mut staged) || self.pick_for_opencode(caps, path, &name, &mut staged) {
                continue;
            }
            match claude::plan_path(&shown, caps) {
                PathPlan::Unsupported => unsupported += 1,
                PathPlan::Inline { mime } => match read_bounded(path, attach::MAX_IMAGE_BYTES) {
                    Some(bytes) => {
                        let id = self.attachment_id();
                        self.keep_thumb(&id, &bytes);
                        staged.push(Attachment::Image { id, name: name.clone(), mime_type: mime, base64: ui::composer::base64(&bytes) });
                    }
                    None => {
                        fell += 1;
                        staged.push(link(self, mime, None).1);
                    }
                },
                PathPlan::Link { mime, thumb } => {
                    let bytes = thumb.then(|| read_bounded(path, attach::MAX_IMAGE_BYTES)).flatten();
                    let preview = bytes.as_ref().map(|b| format!("data:{mime};base64,{}", ui::composer::base64(b)));
                    let (id, a) = link(self, mime, preview);
                    if let Some(bytes) = bytes {
                        self.keep_thumb(&id, &bytes);
                    }
                    staged.push(a);
                }
            }
        }
        self.push_attachments(host, staged);
        if fell > 0 {
            self.toast_error(attach::LINKED_INSTEAD, "");
        }
        if unsupported > 0 {
            self.toast_error(if caps.claude || caps.opencode { ui::composer::attach_claude::UNSUPPORTED } else { attach::UNSUPPORTED }, "");
        }
    }

    /// The Attach row and the phone's tiles: the system picker on the desktop, a file input on
    /// the web. `refocus` hands the prompt back to the field when the picker closes, as React's
    /// add menu does on close (the phone sheet keeps focus on its `+` instead).
    pub(crate) fn composer_pick_files(&mut self, host: &Host, kind: PickKind, tx: &mut Tx, refocus: bool) {
        if self.composer_locked(host) || self.session.host.is_none() {
            return;
        }
        self.session.composer.attach.last_host = Some(host.clone());
        log::info!("[composer] attach: opening the file picker ({kind:?})");
        // The menu has closed: give the prompt back. On the desktop the native dialog takes
        // focus meanwhile, so the answer below asks again once it has closed.
        if refocus {
            self.refocus_field(host, tx);
        }
        #[cfg(target_arch = "wasm32")]
        {
            let Some(wake) = self.waker.clone() else { return };
            let answer = self.pick_answer(host, refocus);
            let ok = crate::composer_attach_web::pick(answer, kind, self.session.composer.attach.inbox.clone(), wake);
            if !ok {
                self.toast_error(attach::PICKER_FAILED, "");
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let mut options = FileDialogOptions { title: "Attach files".into(), ..Default::default() };
            if kind != PickKind::Files {
                options = options.filter("Images", &["png", "jpg", "jpeg", "gif", "webp", "bmp", "avif", "svg"]);
            }
            let host = host.clone();
            tx.open_file(options, move |s: &mut State, answer, tx| s.picker_answered(&host, answer, refocus, tx));
        }
    }

    /// The desktop picker's answer. A chat that closed while the native dialog was up has no
    /// composer any more: follow a chat that started again in its place (`live_host`) and drop
    /// the answer when that composer is no longer mounted, so a late pick never recreates an
    /// empty draft entry or focuses a chat that is gone. A composer that is still mounted (a
    /// parked project's chat, or the phone sheet's Files tile at an untouched composer, which
    /// has no draft yet) takes the pick.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub(crate) fn picker_answered(&mut self, host: &Host, answer: rune::FileDialogResult, refocus: bool, tx: &mut Tx) {
        let host = &self.live_host(host);
        if !self.composer_mounted(host) {
            log::info!("[composer] attach: the picker answered for a composer that closed; dropped");
            return;
        }
        match answer {
            Ok(Some(path)) => self.attach_paths(host, &[path]),
            Ok(None) => log::info!("[composer] attach: picker cancelled"),
            Err(e) => {
                log::warn!("[composer] attach: the file picker failed: {e}");
                self.toast_error(attach::PICKER_FAILED, "");
            }
        }
        // The picker owned focus while it was up: put it back in the prompt.
        if refocus {
            self.refocus_field(host, tx);
        }
    }

    /// Whether `host`'s composer is still mounted: a chat tab open anywhere (the tree on screen,
    /// a parked project's tree or the thread window), or a composer drawn in the last frame.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    fn composer_mounted(&self, host: &Host) -> bool {
        match host {
            Host::Chat(session) => self.chats_open_anywhere().contains(session) || self.composer_shown(host),
            Host::Launcher(_) | Host::Group(_) | Host::Today => self.composer_shown(host),
        }
    }

    /// Whether `host`'s composer was drawn in the last frame.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    fn composer_shown(&self, host: &Host) -> bool {
        self.session.composer.attach.shown.borrow().iter().any(|shown| shown == host)
    }

    /// What a web picker opened for `host` answers with: the files it read fill it, and a
    /// cancel delivers it empty. Either hands the prompt focus back only when the press asked
    /// (`refocus`); the phone sheet's tiles keep focus on `+`, so no keyboard pops up.
    #[cfg_attr(not(any(test, target_arch = "wasm32")), allow(dead_code))]
    pub(crate) fn pick_answer(&self, host: &Host, refocus: bool) -> Arrival {
        Arrival { host: Some(host.clone()), epoch: self.host_mount_epoch(host), refocus, ..Arrival::default() }
    }

    pub(crate) fn host_mount_epoch(&self, host: &Host) -> u64 {
        self.session.composer.attach.mount_epochs.get(host).copied().unwrap_or(0)
    }

    /// Invalidates any in-flight async file reads targeting `host` when its chat panel unmounts,
    /// while leaving mounted background chats untouched.
    pub(crate) fn invalidate_pending_attach_reads(&mut self, host: &Host) {
        let next = self.host_mount_epoch(host) + 1;
        self.session.composer.attach.mount_epochs.insert(host.clone(), next);
        if self.session.composer.attach.focused.as_ref() == Some(host) {
            self.set_focused_composer(None);
        }
    }

    /// Files the web's input or a page drop read since the last poll.
    pub(crate) fn drain_attachments(&mut self) -> bool {
        #[cfg(target_arch = "wasm32")]
        let hover = self.apply_web_hover();
        #[cfg(not(target_arch = "wasm32"))]
        let hover = false;
        let deferred = self.drain_deferred_drops();
        #[allow(unused_mut)]
        let mut arrivals = std::mem::take(&mut *self.session.composer.attach.inbox.borrow_mut());
        #[cfg(target_arch = "wasm32")]
        arrivals.extend(crate::composer_attach_web::take_drops());
        #[cfg(target_arch = "wasm32")]
        {
            let pasted = crate::composer_attach_web::take_pastes();
            arrivals.extend(self.pasted_arrivals(pasted));
        }
        let any = !arrivals.is_empty();
        for arrival in arrivals {
            if let Some(target) = &arrival.host
                && arrival.epoch != self.host_mount_epoch(target)
            {
                log::info!(
                    "[composer] ignored late attachment read for unmounted {}",
                    target.log_key()
                );
                continue;
            }
            let Some(host) = arrival.host.or_else(|| self.drop_host()) else {
                log::info!("[composer] a dropped file found no composer");
                self.toast_error(attach::NO_COMPOSER, "");
                continue;
            };
            if arrival.failed > 0 {
                log::warn!("[composer] {} file(s) could not be read", arrival.failed);
                self.toast_error(attach::READ_FAILED, "");
            }
            if arrival.refocus {
                // A web picker answered on another turn: the prompt takes focus on the next
                // poll, once the browser has closed the picker.
                self.session.composer.attach.pick_refocus = Some(host.clone());
            }
            self.attach_files(&host, arrival.files);
        }
        hover || deferred || any
    }

    /// A web picker answered: the composer whose prompt takes focus back.
    pub(crate) fn take_pick_refocus(&mut self) -> Option<Host> {
        self.session.composer.attach.pick_refocus.take()
    }

    /// The row of tiles that just got one, and the tile at its end.
    pub(crate) fn take_added_tile(&mut self) -> Option<(String, String)> {
        let host = self.session.composer.attach.added.take()?;
        let last = self.draft(&host)?.attachments.len().checked_sub(1)?;
        let key = host.key();
        Some((row_key(&key), tile_key(&key, last)))
    }

    /// Files pasted on the web go to the composer whose field had focus when the paste fired
    /// (`arrival.host`, captured before async `File.array_buffer()` reads); a paste into any
    /// other field attaches nothing, and a target that unmounted before the read settled is ignored.
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    pub(crate) fn pasted_arrivals(&mut self, pasted: Vec<Arrival>) -> Vec<Arrival> {
        let mut out = Vec::new();
        for mut arrival in pasted {
            let resolved = match arrival.host.take() {
                Some(host) => Some((host, arrival.epoch)),
                None => self
                    .session.composer
                    .attach
                    .focused
                    .clone()
                    .map(|host| {
                        let epoch = self.host_mount_epoch(&host);
                        (host, epoch)
                    }),
            };
            match resolved {
                Some((host, epoch)) if epoch == self.host_mount_epoch(&host) => {
                    log::info!(
                        "[composer] pasted {} file(s) into {}",
                        arrival.files.len(),
                        host.log_key()
                    );
                    arrival.host = Some(host);
                    arrival.epoch = epoch;
                    out.push(arrival);
                }
                Some((host, _)) => log::info!(
                    "[composer] ignored pasted files for unmounted {}",
                    host.log_key()
                ),
                None => log::info!("[composer] pasted files outside a composer; ignored"),
            }
        }
        out
    }

    /// Where a drop on the web page lands, among the composers on screen: the one last used,
    /// else the active chat's, else the launcher's, else the first drawn. None when no
    /// composer is drawn: a hidden chat's draft never takes a drop.
    fn drop_host(&self) -> Option<Host> {
        let shown = self.session.composer.attach.shown.borrow();
        if let Some(host) = &self.session.composer.attach.last_host
            && shown.contains(host)
        {
            return Some(host.clone());
        }
        if let Some(active) = crate::view::active_chat_session(self).map(Host::Chat)
            && shown.contains(&active)
        {
            return Some(active);
        }
        shown.iter().find(|h| matches!(h, Host::Launcher(_))).or_else(|| shown.first()).cloned()
    }

    pub(crate) fn set_focused_composer(&mut self, hit: Option<Host>) {
        let stamped = hit.as_ref().map(|h| (h.clone(), self.host_mount_epoch(h)));
        self.session.composer.attach.focused = hit.clone();
        *self.session.composer.attach.paste_target.borrow_mut() = stamped.clone();
        #[cfg(target_arch = "wasm32")]
        crate::composer_attach_web::set_focused(stamped);
        if let Some(host) = hit {
            self.session.composer.attach.last_host = Some(host);
        }
    }

    /// The composer whose field has focus becomes the one last used (`tx.focused()`).
    pub(crate) fn note_composer_focus(&mut self, focused: Option<&str>) {
        let hit = focused.and_then(|focused| self.session.composer.attach.shown.borrow().iter().find(|h| focused == self.composer_field(h)).cloned());
        self.set_focused_composer(hit);
    }

    /// A frame's bookkeeping: a locked composer shows no drop target, and the viewer closes
    /// once its attachment is gone.
    pub(crate) fn attach_tick(&mut self) {
        let locked: Vec<Host> =
            self.session.composer.drafts.iter().filter(|(h, d)| d.drop_active && self.composer_locked(h)).map(|(h, _)| h.clone()).collect();
        for host in locked {
            self.draft_mut(&host).drop_active = false;
        }
        if let Some((host, n)) = self.session.composer.attach.viewer.clone()
            && !self.draft(&host).and_then(|d| d.attachments.get(n)).is_some_and(Attachment::has_preview)
        {
            log::info!("[composer] the viewed attachment is gone; the viewer closes");
            self.close_viewer();
        }
    }

    /// `registerSessionTempFiles`: the app's temp files a prompt sent to `session` links.
    pub(crate) fn register_sent_temps(&mut self, session: &str, sent: &[Attachment]) {
        let paths: Vec<String> = sent.iter().filter_map(Attachment::owned_temp).map(str::to_owned).collect();
        if paths.is_empty() {
            return;
        }
        self.session.composer.attach.session_temps.entry(session.to_owned()).or_default().extend(paths);
    }

    /// What [`Self::register_sent_temps`] noted for a prompt that came back: its files are the
    /// draft's again.
    pub(crate) fn unregister_sent_temps(&mut self, session: &str, sent: &[Attachment]) {
        if let Some(paths) = self.session.composer.attach.session_temps.get_mut(session) {
            paths.retain(|path| !sent.iter().filter_map(Attachment::owned_temp).any(|own| own == path));
        }
    }

    /// `deleteSessionTempFiles`: the session closed, so the files its prompts linked go. One a
    /// waiting prompt links (`queued`) stays, for the next close that finds nothing waiting, and
    /// so does one of a message on its way to another agent, unless the chat was deleted.
    pub(crate) fn delete_session_temps(&mut self, session: &str, deleted: bool, queued: &[String]) {
        if deleted {
            // What its composer still holds goes with the chat.
            let host = Host::Chat(session.to_owned());
            self.invalidate_pending_attach_reads(&host);
            self.cleanup_draft_attachments(&host);
            self.session.composer.saved.by_host.remove(&host);
            self.session.composer.drafts.remove(&host);
        }
        let on_its_way: Vec<String> = match self.session.composer.switch_sends.get(session) {
            Some((_, sent)) if !deleted => {
                sent.iter().filter_map(Attachment::owned_temp).map(str::to_owned).collect()
            }
            _ => Vec::new(),
        };
        let temps = &mut self.session.composer.attach.session_temps;
        let Some(paths) = temps.remove(session) else { return };
        let (kept, paths): (BTreeSet<String>, BTreeSet<String>) =
            paths.into_iter().partition(|path| queued.contains(&ui::composer::file_url(path)) || on_its_way.contains(path));
        if !kept.is_empty() {
            temps.insert(session.to_owned(), kept);
        }
        log::info!("[composer] deleting {} sent temp file(s) of a closed session", paths.len());
        for path in &paths {
            delete_temp(path);
        }
    }

    /// `moveSessionTempFiles`: a chat's tab moved to another session, which keeps reading them.
    pub(crate) fn move_session_temps(&mut self, from: &str, to: &str) {
        if from == to {
            return;
        }
        if let Some(paths) = self.session.composer.attach.session_temps.remove(from) {
            self.session.composer.attach.session_temps.entry(to.to_owned()).or_default().extend(paths);
        }
    }

    /// The launcher's agent turned out to take no images: on the desktop, its inline images
    /// become temp files linked by path, as `addFiles` stages them for such an agent. Ok(false)
    /// where this client writes no temp files; Err when a write failed (the draft is kept).
    pub(crate) fn link_launcher_images(&mut self, host: &Host) -> Result<bool, ()> {
        if !self.attach_caps(host).temp_files {
            return Ok(false);
        }
        let Some(draft) = self.draft(host) else { return Ok(false) };
        let mut linked = Vec::with_capacity(draft.attachments.len());
        let mut written = Vec::new();
        for a in &draft.attachments {
            let Attachment::Image { id, name, mime_type, base64 } = a else {
                linked.push(a.clone());
                continue;
            };
            let path = ui::composer::base64_decode(base64).and_then(|bytes| write_temp(&bytes, &attach::safe_temp_name(name)));
            let Some(path) = path else {
                written.iter().for_each(|p: &String| delete_temp(p));
                return Err(());
            };
            written.push(path.clone());
            let preview_url = Some(format!("data:{mime_type};base64,{base64}"));
            linked.push(Attachment::FileRef { id: id.clone(), name: name.clone(), mime_type: mime_type.clone(), path, preview_url, app_owned_temp: true });
        }
        if written.is_empty() {
            return Ok(false);
        }
        log::info!("[composer] linked {} launcher image(s) by path for an agent without images", written.len());
        self.draft_mut(host).attachments = linked;
        Ok(true)
    }

    /// Attachments that went out return to a draft, with their pictures.
    pub(crate) fn restage(&mut self, host: &Host, attachments: Vec<Attachment>) {
        self.keep_thumbs(&attachments);
        self.push_attachments(host, attachments);
    }

    /// The pictures of these files, decoded again.
    pub(crate) fn keep_thumbs(&mut self, attachments: &[Attachment]) {
        for attachment in attachments {
            if let Attachment::Image { id, base64, .. } = attachment
                && let Some(bytes) = ui::composer::base64_decode(base64)
            {
                self.keep_thumb(id, &bytes);
            }
        }
    }

    /// Drops the pictures of attachments no draft holds any more.
    pub(crate) fn prune_thumbs(&mut self) {
        let attach = &mut self.session.composer.attach;
        if attach.thumbs.is_empty() {
            return;
        }
        let drafts = &self.session.composer.drafts;
        attach.thumbs.retain(|id, _| drafts.values().any(|d| d.attachments.iter().any(|a| a.id() == id)));
    }

    /// A press on a chip or a drag over a composer.
    pub(crate) fn composer_attachment(&mut self, host: &Host, act: AttachAct) {
        match act {
            AttachAct::Remove(n) => self.remove_attachment(host, n),
            AttachAct::Hover(n, on) => {
                let draft = self.draft_mut(host);
                if on {
                    draft.attachment_hover = Some(n);
                } else if draft.attachment_hover == Some(n) {
                    draft.attachment_hover = None;
                }
            }
            AttachAct::View(n) => {
                if self.draft(host).and_then(|d| d.attachments.get(n)).is_some_and(Attachment::has_preview) {
                    self.session.composer.attach.viewer = Some((host.clone(), n));
                    self.overlays.open(VIEWER);
                }
            }
            AttachAct::Drop(paths) => {
                self.draft_mut(host).drop_active = false;
                self.attach_dropped(host, &paths);
            }
            AttachAct::DropHover(over) => {
                let over = over && !self.composer_locked(host);
                self.draft_mut(host).drop_active = over;
            }
        }
    }

    /// Removes a staged attachment, deleting the temp file the app wrote for it.
    pub(crate) fn remove_attachment(&mut self, host: &Host, n: usize) {
        if self.composer_locked(host) || self.group_file_goes_out(host, n) {
            return;
        }
        let draft = self.draft_mut(host);
        if n >= draft.attachments.len() {
            return;
        }
        let removed = draft.attachments.remove(n);
        draft.attachment_hover = None;
        if let Some(path) = removed.owned_temp() {
            delete_temp(path);
        }
        self.session.composer.attach.thumbs.remove(removed.id());
        if let Host::Group(id) = host {
            self.group_draft_changed(id);
        }
    }

    /// Cleans up app-owned temp files and cached thumbnails for every attachment on `host`
    /// before discarding the draft on seeded chat unmount.
    pub(crate) fn cleanup_draft_attachments(&mut self, host: &Host) {
        let Some(draft) = self.session.composer.drafts.get_mut(host) else {
            return;
        };
        let removed: Vec<_> = draft.attachments.drain(..).collect();
        draft.attachment_hover = None;
        for attachment in removed {
            if let Some(path) = attachment.owned_temp() {
                delete_temp(path);
            }
            self.session.composer.attach.thumbs.remove(attachment.id());
        }
    }

    pub(crate) fn close_viewer(&mut self) {
        self.session.composer.attach.viewer = None;
        self.close(VIEWER);
    }
}

/// `writeBytesToTempFile`: `faizui-<n>-<name>` in the system temp folder.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn write_temp(bytes: &[u8], safe: &str) -> Option<String> {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let path = std::env::temp_dir().join(format!("{TEMP_PREFIX}{stamp:x}-{}-{n:x}-{safe}", std::process::id()));
    // Owner-only, and never an existing file or link at the path: the temp folder is shared.
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let written = options.open(&path).and_then(|mut f| std::io::Write::write_all(&mut f, bytes));
    match written {
        Ok(()) => Some(path.to_string_lossy().into_owned()),
        Err(e) => {
            let _ = std::fs::remove_file(&path);
            log::warn!("[composer] could not write an attachment's temp file: {e}");
            None
        }
    }
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn write_temp(_: &[u8], _: &str) -> Option<String> {
    None
}

/// A file's bytes when it holds at most `limit` of them; reads no more than `limit + 1`.
fn read_bounded(path: &std::path::Path, limit: usize) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path).ok()?.take(limit as u64 + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() <= limit).then_some(bytes)
}

/// `deleteTempFile`: only files this app wrote in the temp folder.
fn delete_temp(path: &str) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let path = std::path::Path::new(path);
        let ours = path.parent() == Some(std::env::temp_dir().as_path())
            && path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(TEMP_PREFIX));
        if ours && let Err(e) = std::fs::remove_file(path) {
            log::warn!("[composer] could not delete an attachment's temp file: {e}");
        }
    }
    #[cfg(target_arch = "wasm32")]
    let _ = path;
}

/// The phone's image viewer, when it is open.
pub fn layer(s: &State, t: &'static Tokens, window: (f32, f32), layer: &mut Vec<El>) {
    if !s.overlays.is_open(VIEWER) {
        return;
    }
    let Some((host, n)) = s.session.composer.attach.viewer.clone() else { return };
    let Some(draft) = s.draft(&host) else { return };
    let Some(a) = draft.attachments.get(n) else { return };
    let item = ViewerItem {
        name: attach::aria_label(a.name()),
        image: s.session.composer.attach.thumbs.get(a.id()).cloned(),
        size: match a {
            Attachment::Image { base64, .. } => Some(attach::base64_bytes(base64)),
            _ => None,
        },
        position: n + 1,
        count: draft.attachments.len(),
    };
    let locked = s.composer_locked(&host) || s.group_file_goes_out(&host, n);
    ui::composer::viewer::viewer(
        t,
        &item,
        window,
        |s: &mut State| s.close_viewer(),
        move |s: &mut State| {
            log::info!("[composer] staged attachment removed from the image preview");
            s.remove_attachment(&host, n);
            s.close_viewer();
        },
        locked,
        layer,
    );
}

/// The key `dataTransferFiles` tells a transfer's files apart by: name, size, type and
/// modification time, as JS writes them.
#[cfg(any(target_arch = "wasm32", test))]
pub(crate) fn transfer_file_key(name: &str, size: f64, mime: &str, last_modified: f64) -> String {
    format!("{name}:{size}:{mime}:{last_modified}")
}

/// The index of the first file of each key, in order: a file seen twice attaches once.
#[cfg(any(target_arch = "wasm32", test))]
pub(crate) fn first_of_each(keys: &[String]) -> Vec<usize> {
    let mut seen = std::collections::HashSet::new();
    keys.iter().enumerate().filter(|(_, key)| seen.insert(key.as_str())).map(|(n, _)| n).collect()
}

#[cfg(test)]
#[path = "composer_attach_tests.rs"]
mod tests;

#[path = "composer_attach_drop.rs"]
mod drop_io;

#[path = "composer_attach_claude.rs"]
mod claude;

#[cfg(test)]
#[path = "composer_attach_claude_tests.rs"]
mod claude_tests;

#[path = "composer_attach_opencode.rs"]
mod opencode;

#[cfg(test)]
#[path = "composer_attach_opencode_tests.rs"]
mod opencode_tests;
