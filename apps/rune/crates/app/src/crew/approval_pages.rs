//! The first pages of the PDFs that a waiting request would send. They come under the keys of the
//! files, as the pictures in the chats' store do, and are drawn off this thread where there is one.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use model::editor::media::MediaKind;
use rune::{Image, ImageCache};
use ui::viewers::{Content, Effect, Load, Viewers};

use crate::State;
use crate::viewer_host::note;

/// How wide and high a page gets on a card: the frame of a phone.
const ROOM: [f32; 2] = [360.0, 210.0];
/// How many dots a point has on a sharp screen.
const SHARP: f32 = 2.0;

#[derive(Default)]
pub struct Pages {
    /// Those on screen that nobody asked for yet.
    wanted: RefCell<BTreeSet<String>>,
    coming: Viewers,
    /// None for a PDF that can't be read here.
    here: BTreeMap<String, Option<Image>>,
}

impl Pages {
    /// The outer None is a page that is not here yet.
    pub(super) fn get(&self, key: &str) -> Option<Option<Image>> {
        self.here.get(key).cloned()
    }

    pub(super) fn want(&self, key: &str) {
        if !self.here.contains_key(key) && !self.coming.files.contains_key(key) {
            self.wanted.borrow_mut().insert(key.to_owned());
        }
    }

    /// One that could not be read is asked for when it is drawn next.
    pub(super) fn again(&mut self, key: &str) {
        self.here.retain(|of, page| of != key || page.is_some());
    }

    pub(super) fn keep(&mut self, waits: impl Fn(&str) -> bool) {
        self.wanted.get_mut().retain(|key| waits(key));
        self.coming.files.retain(|key, _| waits(key));
        self.here.retain(|key, _| waits(key));
    }

    /// Nobody answers what the old link was asked.
    pub(in crate::crew) fn relink(&mut self) {
        self.coming.files.clear();
        self.here.retain(|_, page| page.is_some());
    }

    /// The page of a scene.
    pub(in crate::crew) fn show(&mut self, key: String, page: Option<Image>) {
        self.here.insert(key, page);
    }

    /// Takes in what was drawn since the last call. True when there is something new to show.
    fn land(&mut self) -> bool {
        self.coming.pump();
        for effect in std::mem::take(&mut self.coming.effects) {
            // The bytes are asked for by `crew_request_pages_tick`.
            if let Effect::Log { level, message } = effect {
                note(level, &message);
            }
        }
        let mut landed: Vec<(String, Option<Image>)> = Vec::new();
        for (key, viewer) in &self.coming.files {
            match (&viewer.load, &self.coming.images) {
                (Load::Loading, _) | (Load::Ready { .. }, None) => {}
                (Load::Ready { content: Content::Pdf(doc), .. }, Some(cache)) => {
                    let (w, h) = doc.sizes[0];
                    let scale = (ROOM[0] / w.max(1.0)).min(ROOM[1] / h.max(1.0));
                    let page = doc.page(cache, 0, scale, SHARP);
                    if let Some(page) = page.filter(|page| page.is_ready() || page.error().is_some()) {
                        let page = Some(page).filter(|page| page.error().is_none());
                        landed.push((key.clone(), page));
                    }
                }
                (Load::Ready { .. } | Load::Unavailable(_), _) => landed.push((key.clone(), None)),
            }
        }
        for (key, _) in &landed {
            self.coming.close(key);
        }
        let has_news = !landed.is_empty();
        self.here.extend(landed);
        has_news
    }
}

impl State {
    /// Asks for the pages that are on screen and takes in those that came. True when one did.
    pub(in crate::crew) fn crew_request_pages_tick(&mut self, now: f64, tx: &mut rune::Tx) -> bool {
        let pages = &mut self.crew_ui.approval.pictures.pages;
        let wanted = std::mem::take(pages.wanted.get_mut());
        if wanted.is_empty() && pages.coming.files.is_empty() {
            return false;
        }
        if pages.coming.images.is_none() {
            pages.coming.waker = self.session.viewers.waker.clone();
            pages.coming.images = pages.coming.waker.clone().map(ImageCache::new);
        }
        // In a browser the pages are drawn a part at a time.
        if let Some(at) = pages.coming.take_turn(now) {
            tx.wake_at(at);
        }
        let landed = pages.land();
        let Some(host) = &mut self.session.host else { return landed };
        for key in wanted {
            pages.coming.open(&key, MediaKind::Pdf);
            host.fetch_bytes(key);
        }
        landed
    }

    /// The bytes of a PDF. True when a card waited for them.
    pub(crate) fn request_page_read(&mut self, key: &str, result: &Result<Vec<u8>, (String, String)>) -> bool {
        let coming = &mut self.crew_ui.approval.pictures.pages.coming;
        let is_asked = coming.is_loading(key);
        if is_asked {
            coming.loaded(key, result.clone());
        }
        is_asked
    }
}
