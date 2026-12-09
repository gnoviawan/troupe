//! Inline video and audio for the chat (`ChatVideo`, `ChatAudio`). A local video waits for
//! Play, then the host reads it. An `https:` video on the web is the browser's own player; on
//! the desktop the app fetches it. Audio is inline bytes and draws nothing until those bytes
//! are a player. A refusal uses React's "couldn't be read" words.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::mpsc::{self, Receiver, Sender};

use model::chat_media::{ChatClip, ClipKind, ClipSource, play_failure};
use rune::{Waker, el};
use ui::chat::playable::ClipFace;

use crate::chat_images::data_payload;

enum Opened {
    Video(ui::viewers::video::Player),
    Audio(ui::chat::audio::Player),
}

struct Done {
    key: String,
    result: Result<Opened, String>,
}

struct Slot {
    clip: ChatClip,
    phase: Phase,
    seen: bool,
    /// Play was asked, so a local video starts when its picture is ready.
    autoplay: bool,
    /// The read or the player open has been started.
    started: bool,
}

enum Phase {
    Prompt,
    Stage,
    Loading,
    Failed(String),
    Video(ui::viewers::video::Player),
    Audio(ui::chat::audio::Player),
}

/// One browser player. The bytes stay on the source slot. This is one message's element.
struct PagePlayer {
    seen: bool,
    /// This message left the screen, so its player was paused. Another message's player stays.
    parked: bool,
    #[cfg(target_arch = "wasm32")]
    page: Option<ui::chat::page::Page>,
    #[cfg(target_arch = "wasm32")]
    error: Option<String>,
}

pub struct ChatClips {
    slots: std::cell::RefCell<BTreeMap<String, Slot>>,
    wake: Waker,
    tx: Sender<Done>,
    rx: std::cell::RefCell<Receiver<Done>>,
    files: std::cell::RefCell<BTreeSet<String>>,
    web: std::cell::RefCell<BTreeSet<String>>,
    /// A dialog is open. The browser video is a page element, so hide it until the dialog closes.
    covered: std::cell::Cell<bool>,
    /// Audio was playing on the last tick, so the frame it stops still redraws the Play label.
    audio_was_playing: std::cell::Cell<bool>,
    /// Browser players, keyed by message id plus URL.
    pages: std::cell::RefCell<BTreeMap<String, PagePlayer>>,
}

impl Default for ChatClips {
    fn default() -> Self {
        Self::new(std::sync::Arc::new(|| {}))
    }
}

impl ChatClips {
    pub fn new(wake: Waker) -> Self {
        let (tx, rx) = mpsc::channel();
        ChatClips {
            slots: std::cell::RefCell::default(),
            wake,
            tx,
            rx: std::cell::RefCell::new(rx),
            files: std::cell::RefCell::default(),
            web: std::cell::RefCell::default(),
            covered: std::cell::Cell::new(false),
            audio_was_playing: std::cell::Cell::new(false),
            pages: std::cell::RefCell::default(),
        }
    }

    /// Hide the browser video while a dialog covers the chat.
    pub fn set_covered(&self, covered: bool) {
        self.covered.set(covered);
    }

    /// True while inline audio is playing, and on the tick it stops, so the clock and the
    /// Play label stay current. The web player also wakes the app on its own timer.
    pub fn playback_tick(&self) -> bool {
        let playing = self
            .slots
            .borrow()
            .values()
            .any(|slot| matches!(&slot.phase, Phase::Audio(player) if player.playing()));
        let was = self.audio_was_playing.get();
        self.audio_was_playing.set(playing);
        playing || was
    }

    /// The control for `clip` this frame. `message_id` keeps one https video's player per
    /// message. The first draw registers the shared read.
    pub fn face(&self, clip: &ChatClip, message_id: &str) -> ClipFace {
        let key = clip.source.key().to_owned();
        let web_page = clip.kind == ClipKind::Video && matches!(clip.source, ClipSource::Web(_));
        let from_slot = {
            let mut slots = self.slots.borrow_mut();
            let slot = slots
                .entry(key.clone())
                .or_insert_with(|| Slot::new(clip.clone()));
            slot.seen = true;
            if slot.clip.name.is_empty() && !clip.name.is_empty() {
                slot.clip.name = clip.name.clone();
            }
            slot_face(slot)
        };
        if web_page {
            let page_face = self.face_page(message_id, clip);
            // The desktop fetches one copy of the bytes. The web gives each message its own element.
            #[cfg(target_arch = "wasm32")]
            return page_face;
            #[cfg(not(target_arch = "wasm32"))]
            let _ = page_face;
        }
        from_slot
    }

    fn face_page(&self, message_id: &str, clip: &ChatClip) -> ClipFace {
        let id = ui::chat::playable::page_key(message_id, clip.source.key());
        let mut pages = self.pages.borrow_mut();
        let player = pages
            .entry(id.clone())
            .or_insert_with(|| PagePlayer::open(clip));
        player.seen = true;
        player.parked = false;
        #[cfg(target_arch = "wasm32")]
        if let Some(error) = player.error.clone() {
            return ClipFace::Failed(error);
        }
        player.place(self.covered.get(), &id);
        ClipFace::Stage
    }

    /// Play, pause, or ask for the bytes.
    pub fn play(&self, key: &str) {
        let mut slots = self.slots.borrow_mut();
        let Some(slot) = slots.get_mut(key) else {
            return;
        };
        let audio_error = match &slot.phase {
            // The browser element has its own controls. Starting a read here would drop the player.
            Phase::Stage
                if cfg!(target_arch = "wasm32")
                    && slot.clip.kind == ClipKind::Video
                    && matches!(slot.clip.source, ClipSource::Web(_)) =>
            {
                None
            }
            Phase::Prompt | Phase::Stage => {
                log::info!(
                    "[chat] inline {} requested",
                    if slot.clip.kind == ClipKind::Video {
                        "video"
                    } else {
                        "audio"
                    }
                );
                slot.autoplay = true;
                slot.phase = Phase::Loading;
                slot.started = false;
                None
            }
            Phase::Video(player) => {
                player.toggle();
                None
            }
            Phase::Audio(player) => player.toggle().err(),
            Phase::Loading | Phase::Failed(_) => None,
        };
        if let Some(error) = audio_error {
            fail_audio(slot, &error);
        }
    }

    /// Hides browser players that left the screen, takes finished opens, and lists the reads
    /// to start. Call once a frame before the view.
    pub fn pump(&self) -> (Vec<String>, Vec<String>) {
        self.finish_opens();
        {
            let mut pages = self.pages.borrow_mut();
            for player in pages.values_mut() {
                if !player.seen {
                    player.park();
                }
                player.seen = false;
            }
        }
        {
            let mut slots = self.slots.borrow_mut();
            for slot in slots.values_mut() {
                if !slot.seen {
                    // The controls left the screen. Pause, and keep the bytes for the next visit.
                    match &slot.phase {
                        Phase::Video(player) if player.playing() => player.toggle(),
                        Phase::Audio(player) if player.playing() => {
                            let _ = player.toggle();
                        }
                        _ => {}
                    }
                }
                slot.seen = false;
                if slot.started || !matches!(slot.phase, Phase::Loading) {
                    continue;
                }
                slot.started = true;
                let key = slot.clip.source.key().to_owned();
                match &slot.clip.source {
                    ClipSource::File(_) => {
                        self.files.borrow_mut().insert(key);
                    }
                    ClipSource::Web(_) => {
                        self.web.borrow_mut().insert(key);
                    }
                    ClipSource::Data(url) => {
                        let name = slot.clip.name.clone();
                        let kind = slot.clip.kind;
                        match data_payload(url) {
                            Some((mime, bytes)) => self.begin(key, kind, mime, bytes),
                            None => slot.phase = Phase::Failed(play_failure(&name, "READ_ERROR")),
                        }
                    }
                }
            }
        }
        (
            std::mem::take(&mut *self.files.borrow_mut())
                .into_iter()
                .collect(),
            std::mem::take(&mut *self.web.borrow_mut())
                .into_iter()
                .collect(),
        )
    }

    /// The answer to a file or web read. True when this store asked for `key`.
    pub fn deliver(&self, key: &str, result: &Result<Vec<u8>, (String, String)>) -> bool {
        let mut slots = self.slots.borrow_mut();
        let Some(slot) = slots.get_mut(key) else {
            return false;
        };
        if !matches!(slot.phase, Phase::Loading)
            || !matches!(slot.clip.source, ClipSource::Web(_) | ClipSource::File(_))
        {
            return false;
        }
        match result {
            Ok(bytes) => {
                let mime = model::editor::media::mime_for_path(key)
                    .unwrap_or("video/mp4")
                    .to_owned();
                let kind = slot.clip.kind;
                self.begin(key.to_owned(), kind, mime, bytes.clone());
                true
            }
            Err((code, _)) => {
                log::warn!("[chat] an inline clip read was refused ({code})");
                slot.phase = Phase::Failed(play_failure(&slot.clip.name, code));
                true
            }
        }
    }

    fn finish_opens(&self) {
        while let Ok(done) = self.rx.borrow_mut().try_recv() {
            let mut slots = self.slots.borrow_mut();
            let Some(slot) = slots.get_mut(&done.key) else {
                continue;
            };
            slot.phase = match done.result {
                Ok(Opened::Video(player)) => {
                    if slot.autoplay {
                        player.toggle();
                    }
                    Phase::Video(player)
                }
                Ok(Opened::Audio(player)) => Phase::Audio(player),
                Err(error) => {
                    log::warn!("[chat] an inline clip did not open: {error}");
                    Phase::Failed(play_failure(&slot.clip.name, "READ_ERROR"))
                }
            };
        }
    }

    fn begin(&self, key: String, kind: ClipKind, mime: String, bytes: Vec<u8>) {
        let (tx, wake) = (self.tx.clone(), self.wake.clone());
        #[cfg(not(target_arch = "wasm32"))]
        {
            let report = tx.clone();
            let ping = wake.clone();
            let id = key.clone();
            let spawned = std::thread::Builder::new()
                .name("troupe-clip".into())
                .spawn(move || {
                    let result = open_native(&key, kind, &mime, bytes, wake.clone());
                    let _ = tx.send(Done { key, result });
                    wake();
                });
            if let Err(error) = spawned {
                report_open_failure(&report, &ping, id, &error);
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            let result = open_wasm(&key, kind, &mime, bytes, wake.clone());
            let _ = tx.send(Done { key, result });
            wake();
        }
    }
}

impl Slot {
    fn new(clip: ChatClip) -> Self {
        let phase = match (&clip.kind, &clip.source) {
            (ClipKind::Video, ClipSource::File(_)) => Phase::Prompt,
            (ClipKind::Video, ClipSource::Web(_)) => Phase::Stage,
            (ClipKind::Audio | ClipKind::Video, ClipSource::Data(_)) => Phase::Loading,
            (ClipKind::Audio, _) => Phase::Failed(play_failure(&clip.name, "READ_ERROR")),
        };
        Slot {
            clip,
            phase,
            seen: false,
            autoplay: false,
            started: false,
        }
    }
}

/// The open thread did not start. Tell the slot, or it stays on "Loading video".
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
fn report_open_failure(
    tx: &Sender<Done>,
    wake: &Waker,
    key: String,
    error: &dyn std::fmt::Display,
) {
    log::warn!("[chat] an inline clip could not start: {error}");
    let _ = tx.send(Done {
        key,
        result: Err(error.to_string()),
    });
    wake();
}

fn suffix(mime: &str) -> &'static str {
    if mime.contains("webm") {
        "webm"
    } else if mime.contains("ogg") {
        "ogv"
    } else if mime.contains("quicktime") {
        "mov"
    } else if mime.contains("wav") {
        "wav"
    } else if mime.starts_with("audio/") {
        "mp3"
    } else {
        "mp4"
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn open_native(
    key: &str,
    kind: ClipKind,
    mime: &str,
    bytes: Vec<u8>,
    wake: Waker,
) -> Result<Opened, String> {
    let named = format!("{key}.{}", suffix(mime));
    match kind {
        ClipKind::Video => {
            ui::viewers::video::Player::open(&named, bytes, Some(wake)).map(Opened::Video)
        }
        ClipKind::Audio => ui::chat::audio::Player::open(mime, &bytes, wake).map(Opened::Audio),
    }
}

#[cfg(target_arch = "wasm32")]
fn open_wasm(
    key: &str,
    kind: ClipKind,
    mime: &str,
    bytes: Vec<u8>,
    wake: Waker,
) -> Result<Opened, String> {
    let named = format!("{key}.{}", suffix(mime));
    match kind {
        ClipKind::Video => ui::viewers::video::Player::open(&named, bytes, None).map(Opened::Video),
        ClipKind::Audio => ui::chat::audio::Player::open(mime, &bytes, wake).map(Opened::Audio),
    }
}

fn slot_face(slot: &Slot) -> ClipFace {
    match &slot.phase {
        Phase::Prompt => ClipFace::Prompt,
        Phase::Loading => {
            if slot.clip.kind == ClipKind::Audio {
                ClipFace::Quiet
            } else {
                ClipFace::Loading
            }
        }
        Phase::Stage => ClipFace::Stage,
        Phase::Failed(reason) => ClipFace::Failed(reason.clone()),
        Phase::Video(player) => {
            let picture = player.show(el().w_full());
            ClipFace::Video {
                picture,
                playing: player.playing(),
            }
        }
        Phase::Audio(player) => ClipFace::Audio {
            playing: player.playing(),
            at: player.current(),
            end: player.duration(),
        },
    }
}

impl PagePlayer {
    fn open(clip: &ChatClip) -> Self {
        #[cfg(target_arch = "wasm32")]
        {
            match ui::chat::page::Page::open(clip.source.key(), &clip.name) {
                Ok(page) => Self {
                    seen: false,
                    parked: false,
                    page: Some(page),
                    error: None,
                },
                Err(error) => {
                    log::warn!("[chat] the browser video player did not open: {error}");
                    Self {
                        seen: false,
                        parked: false,
                        page: None,
                        error: Some(play_failure(&clip.name, "READ_ERROR")),
                    }
                }
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = clip;
            Self { seen: false, parked: false }
        }
    }

    fn place(&self, covered: bool, key: &str) {
        #[cfg(target_arch = "wasm32")]
        if let Some(page) = &self.page {
            if covered {
                page.pause();
                page.place(None);
            } else {
                // `layout_with` ignores scroll. The player is `position: fixed`.
                let rect = rune::memo::window_layout_with(key, |rect| rect);
                page.place(rect);
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (self, covered, key);
    }

    fn park(&mut self) {
        self.parked = true;
        #[cfg(target_arch = "wasm32")]
        if let Some(page) = &self.page {
            page.pause();
            page.place(None);
        }
    }
}

/// The desktop player did not start. The slot shows the same words as a refused read.
fn fail_audio(slot: &mut Slot, error: &str) {
    log::warn!("[chat] audio playback could not start: {error}");
    slot.phase = Phase::Failed(play_failure(&slot.clip.name, "READ_ERROR"));
}

#[cfg(test)]
#[path = "chat_clips_tests.rs"]
mod tests;
