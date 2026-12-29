//! The small pictures of the rows: a picture from the chats' store, and the first page of a PDF. Only
//! a row near the window asks for one. In a browser and on a phone both are drawn between two
//! frames, so there one comes at a time and only once nothing new came near for a moment.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};

use model::crew_made as made;
use model::editor::media::MediaKind;
use rune::{Image, ImageCache};
use troupe_protocol::ws::{CrewMadeFile, CrewMadeKind as Kind};
use ui::viewers::{Content, Effect, Load, Viewers};

use crate::State;

/// The side of the picture in a row, and how many dots a point has on a sharp screen.
const SIDE: f32 = 48.0;
const SHARP: f32 = 2.0;
/// How long nothing new came near before a picture is made where that takes time from a frame.
const STILL: f64 = 0.3;
/// How many are on their way at once in the app.
const AT_ONCE: usize = 3;
/// How many first pages are kept. One is as large as an icon of the desktop.
const KEPT: usize = 200;

#[derive(Default)]
pub(crate) struct MadePictures {
    /// The rows near the window that have no picture yet, by the key of their file, and whether it is
    /// a PDF.
    wanted: RefCell<BTreeMap<String, bool>>,
    /// A row came near since the last look, or is drawn on a phone.
    fresh: Cell<bool>,
    phone: Cell<bool>,
    still: f64,
    /// The pictures the chats' store reads for a row.
    reading: BTreeSet<String>,
    /// PDFs on their way to a first page.
    pdfs: Viewers,
    /// The first pages. None for a PDF that has none to show.
    pages: BTreeMap<String, Option<Image>>,
}

impl MadePictures {
    /// Nobody answers what the old link was asked, so it is asked for again.
    pub fn relink(&mut self) {
        self.reading.clear();
        self.pdfs.files.clear();
        self.pages.retain(|_, page| page.is_some());
    }

    /// The bytes of a PDF. True when they were asked for here.
    pub fn read(&mut self, key: &str, result: &Result<Vec<u8>, (String, String)>) -> bool {
        let asked = self.pdfs.is_loading(key);
        if asked {
            self.pdfs.loaded(key, result.clone());
        }
        asked
    }

    /// Keeps the first page of each PDF that is open, and lets go of the PDF. Whether there is one more
    /// to show, and when to come again where pages take turns.
    fn land(&mut self, now: f64) -> (bool, Option<f64>) {
        let next = self.pdfs.take_turn(now);
        self.pdfs.pump();
        for effect in std::mem::take(&mut self.pdfs.effects) {
            if let Effect::Log { message, .. } = effect {
                log::info!("[crew.made] {message}");
            }
        }
        let mut done = Vec::new();
        for (key, viewer) in &self.pdfs.files {
            match &viewer.load {
                Load::Ready { content: Content::Pdf(doc), .. } => {
                    let Some(cache) = &self.pdfs.images else { continue };
                    let (w, h) = doc.sizes[0];
                    if let Some(page) = doc.page(cache, 0, SIDE / w.min(h).max(1.0), SHARP).filter(|page| page.is_ready() || page.error().is_some()) {
                        done.push((key.clone(), Some(page)));
                    }
                }
                Load::Loading => {}
                _ => done.push((key.clone(), None)),
            }
        }
        let landed = !done.is_empty();
        if self.pages.len() + done.len() > KEPT {
            self.pages.clear();
        }
        for (key, page) in done {
            self.pdfs.close(&key);
            self.pages.insert(key, page);
        }
        (landed, next)
    }
}

impl State {
    /// Whether a picture is drawn between two frames here.
    pub(super) fn made_light(&self, phone: bool) -> bool {
        self.crew_ui.made.pictures.phone.set(phone);
        phone || cfg!(target_arch = "wasm32")
    }

    /// The picture of a file, once it is here. A row that is `near` the window asks for it.
    pub(super) fn made_picture(&self, file: &CrewMadeFile, item: Option<u32>, near: impl Fn() -> bool) -> Option<Image> {
        let (key, pictures, is_pdf) = (made::source(file, item).key(), &self.crew_ui.made.pictures, file.kind == Kind::Pdf);
        let store = self.session.chat.images.as_ref();
        let known = if is_pdf {
            pictures.pages.get(&key).cloned()
        } else {
            store.and_then(|store| store.kept(&key).map(Some).or_else(|| store.has_failed(&key).then_some(None)))
        };
        if let Some(known) = known {
            // One that is on screen stays when the store lets others go.
            if let Some(store) = store.filter(|_| !is_pdf && known.is_some()) {
                store.get(&key);
            }
            return known;
        }
        let mut wanted = pictures.wanted.borrow_mut();
        if !near() {
            wanted.remove(&key);
        } else if !pictures.reading.contains(&key) && !pictures.pdfs.files.contains_key(&key) && wanted.insert(key, is_pdf).is_none() {
            pictures.fresh.set(true);
        }
        None
    }

    /// Asks for the next pictures. Whether one more is here, and when to come again.
    pub(super) fn made_pictures_tick(&mut self, now: f64) -> (bool, Option<f64>) {
        let Some(store) = self.session.chat.images.clone() else { return (false, None) };
        let pictures = &mut self.crew_ui.made.pictures;
        if pictures.pdfs.images.is_none()
            && let Some(waker) = self.session.viewers.waker.clone()
        {
            pictures.pdfs.images = Some(ImageCache::new(waker.clone()));
            pictures.pdfs.waker = Some(waker);
        }
        let (landed, turn) = pictures.land(now);
        pictures.reading.retain(|key| store.is_reading(key) || !store.has_failed(key) && store.kept(key).is_none());
        let light = cfg!(target_arch = "wasm32") || pictures.phone.get();
        if pictures.fresh.replace(false) && light {
            pictures.still = now + STILL;
        }
        let wanted = pictures.wanted.get_mut();
        if wanted.is_empty() {
            return (landed, turn);
        }
        if now < pictures.still {
            return (landed, Some(turn.map_or(pictures.still, |turn| turn.min(pictures.still))));
        }
        let busy = pictures.reading.len() + pictures.pdfs.files.len();
        let most = if light { 1 } else { AT_ONCE };
        let next: Vec<String> = wanted.keys().take(most.saturating_sub(busy)).cloned().collect();
        let mut asked = false;
        for key in next {
            let is_pdf = wanted.remove(&key).unwrap_or_default();
            if !is_pdf {
                store.get(&key);
                pictures.reading.insert(key);
                asked = true;
            } else if let Some(host) = self.session.host.as_mut().filter(|_| pictures.pdfs.images.is_some()) {
                pictures.pdfs.open(&key, MediaKind::Pdf);
                host.fetch_bytes(key);
            }
        }
        // The chats' store sends for what it was asked in the next look.
        (landed, if asked { Some(now) } else { turn })
    }

    /// The first page of a PDF that is here, for a scene.
    pub(in crate::crew) fn show_made_page(&mut self, id: &str, page: Image) {
        let Some(key) = self.crew_ui.made.list.get(id).map(|file| made::source(file, None).key()) else { return };
        self.crew_ui.made.pictures.pages.insert(key, Some(page));
    }
}
