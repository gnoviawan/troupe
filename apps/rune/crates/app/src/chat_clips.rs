//! Inline video and audio for the chat (`ChatVideo`, `ChatAudio`). A local video waits for
//! Play, then the host reads it. An `https:` video on the web is the browser's own player; on
//! the desktop the app fetches it. Audio is inline bytes and draws nothing until those bytes
//! are a player. A refusal uses React's "couldn't be read" words.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::mpsc::{self, Receiver, Sender};

use model::chat_media::{play_failure, ChatClip, ClipKind, ClipSource};
use rune::{el, Waker};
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
    #[cfg(target_arch = "wasm32")]
    Page(ui::chat::page::Page),
}

pub struct ChatClips {
    slots: std::cell::RefCell<BTreeMap<String, Slot>>,
    wake: Waker,
    tx: Sender<Done>,
    rx: std::cell::RefCell<Receiver<Done>>,
    files: std::cell::RefCell<BTreeSet<String>>,
    web: std::cell::RefCell<BTreeSet<String>>,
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
        }
    }

    /// The control for `clip` this frame. The first draw registers it.
    pub fn face(&self, clip: &ChatClip) -> ClipFace {
        let key = clip.source.key().to_owned();
        let mut slots = self.slots.borrow_mut();
        let slot = slots
            .entry(key.clone())
            .or_insert_with(|| Slot::new(clip.clone()));
        slot.seen = true;
        if slot.clip.name.is_empty() && !clip.name.is_empty() {
            slot.clip.name = clip.name.clone();
        }
        #[cfg(target_arch = "wasm32")]
        if matches!(slot.phase, Phase::Stage) && matches!(slot.clip.source, ClipSource::Web(_)) {
            match ui::chat::page::Page::open(slot.clip.source.key(), &slot.clip.name) {
                Ok(page) => slot.phase = Phase::Page(page),
                Err(error) => {
                    log::warn!("[chat] the browser video player did not open: {error}");
                    slot.phase = Phase::Failed(play_failure(&slot.clip.name, "READ_ERROR"));
                }
            }
        }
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
            #[cfg(target_arch = "wasm32")]
            Phase::Page(page) => {
                let rect = rune::memo::layout_with(&key, |rect| rect);
                page.place(rect);
                ClipFace::Stage
            }
        }
    }

    /// Play, pause, or ask for the bytes.
    pub fn play(&self, key: &str) {
        let mut slots = self.slots.borrow_mut();
        let Some(slot) = slots.get_mut(key) else {
            return;
        };
        match &slot.phase {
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
            }
            Phase::Video(player) => player.toggle(),
            Phase::Audio(player) => player.toggle(),
            Phase::Loading | Phase::Failed(_) => {}
            #[cfg(target_arch = "wasm32")]
            Phase::Page(_) => {}
        }
    }

    /// Hides browser players that left the screen, takes finished opens, and lists the reads
    /// to start. Call once a frame before the view.
    pub fn pump(&self) -> (Vec<String>, Vec<String>) {
        self.finish_opens();
        {
            let mut slots = self.slots.borrow_mut();
            for slot in slots.values_mut() {
                if !slot.seen {
                    #[cfg(target_arch = "wasm32")]
                    if let Phase::Page(page) = &slot.phase {
                        page.place(None);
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
            let result = open_wasm(&key, kind, &mime, bytes);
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
fn report_open_failure(tx: &Sender<Done>, wake: &Waker, key: String, error: &dyn std::fmt::Display) {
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
        ClipKind::Audio => ui::chat::audio::Player::open(mime, &bytes).map(Opened::Audio),
    }
}

#[cfg(target_arch = "wasm32")]
fn open_wasm(key: &str, kind: ClipKind, mime: &str, bytes: Vec<u8>) -> Result<Opened, String> {
    let named = format!("{key}.{}", suffix(mime));
    match kind {
        ClipKind::Video => ui::viewers::video::Player::open(&named, bytes, None).map(Opened::Video),
        ClipKind::Audio => ui::chat::audio::Player::open(mime, &bytes).map(Opened::Audio),
    }
}

#[cfg(test)]
#[path = "chat_clips_tests.rs"]
mod tests;
