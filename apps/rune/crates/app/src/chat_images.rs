//! Pictures for chat images (`ChatMedia.tsx`'s `useChatMediaState`), by source key
//! (`model::chat_media::ImageSource`): a `data:` URL decodes in process; a file path is read
//! once through the host's file route (`GET /fs/raw`, which also caps an image at 25 MiB)
//! and decoded off the UI thread; an `https:` address is fetched as a browser loads an
//! `<img>` (on the desktop by the app, on the web by the server so a host without CORS
//! headers still shows). A read
//! the host refuses, a failed fetch or bytes that do not decode show the file card or the
//! broken-image glyph and the alt text.
//!
//! The bytes of reads and fetches stay with their picture so Download saves them as shown.
//!
//! The store keeps what it decoded up to a memory budget (#2468). Past it, the pictures used
//! longest ago go first, never one drawn since the last poll; a picture that goes is read again
//! when it shows again.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;
use std::sync::Arc;

use model::chat_media::ImageSource;
use model::crew_sources::Source;
use model::picture_bytes::picture_bytes;
use rune::{Image, ImageCache, Waker};

/// What the store keeps before it lets the least recently used pictures go: decoded pixels
/// plus read bytes.
pub const BUDGET_BYTES: usize = 256 * 1024 * 1024;

/// What the app reads next for the chat's pictures.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Wanted {
    /// Absolute paths, read through the host.
    pub files: Vec<String>,
    /// `https:` addresses. The desktop fetches them itself. The web client asks the server
    /// (`GET /chat/image`), so a host that sends no CORS headers still shows.
    pub web: Vec<String>,
}

pub struct ChatImages {
    cache: ImageCache,
    /// Pictures by source key; None for a source with no picture (a refused read).
    seen: RefCell<HashMap<String, Option<Image>>>,
    /// The bytes read or fetched for a key, for Download.
    bytes: RefCell<HashMap<String, Arc<[u8]>>>,
    /// Keys asked for this frame that nobody reads yet.
    wanted: RefCell<BTreeSet<String>>,
    /// Keys whose read or fetch is on its way.
    reading: RefCell<BTreeSet<String>>,
    /// A 1×1 picture held so a video or audio image can be replaced by its player.
    /// Kept alive: the web decoder drops a picture nobody holds.
    clip_mark: RefCell<Option<Image>>,
    /// The poll each key was last asked for or loaded in.
    used: RefCell<HashMap<String, u64>>,
    /// The poll count: `take_wanted` runs once per poll.
    tick: Cell<u64>,
    budget: Cell<usize>,
}

impl ChatImages {
    pub fn new(wake: Waker) -> Rc<Self> {
        Rc::new(ChatImages {
            cache: ImageCache::new(wake),
            seen: RefCell::default(),
            bytes: RefCell::default(),
            wanted: RefCell::default(),
            reading: RefCell::default(),
            clip_mark: RefCell::default(),
            used: RefCell::default(),
            tick: Cell::new(0),
            budget: Cell::new(BUDGET_BYTES),
        })
    }

    /// The picture for the source key `src`, decoded once per source; None while a read is on
    /// its way and for a source that has none.
    pub fn get(&self, src: &str) -> Option<Image> {
        self.touch(src);
        if let Some(found) = self.seen.borrow().get(src) {
            return found.clone();
        }
        let image = match ImageSource::from_key(src) {
            Some(ImageSource::Data(url)) => {
                data_url_bytes(&url).map(|bytes| self.cache.load(picture_bytes(&bytes)))
            }
            Some(ImageSource::File(_)) => return self.want(src),
            // On the web the host fetches through `/chat/image`, not the browser's `fetch`:
            // `fetch` needs CORS headers and an `<img>` does not (#2468).
            Some(ImageSource::Web(_)) => return self.want(src),
            None => {
                log::info!("[chat] no picture for an image source the chat cannot read");
                None
            }
        };
        self.seen.borrow_mut().insert(src.to_owned(), image.clone());
        image
    }

    /// The picture for `src` if it is here. One that is not is not asked for.
    pub fn kept(&self, src: &str) -> Option<Image> {
        self.seen.borrow().get(src).cloned().flatten()
    }

    /// A decoded 1×1 picture for a video or audio image, so the reply can draw its player.
    /// None on the web until the picture has decoded; the cache wakes the app for the next frame.
    /// `Image::wait` cannot run on the web.
    pub fn clip_mark(&self) -> Option<Image> {
        const PNG: [u8; 70] = [
            137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1,
            8, 6, 0, 0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 218, 99, 100, 248,
            207, 80, 15, 0, 3, 134, 1, 128, 90, 52, 125, 107, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66,
            96, 130,
        ];
        let mut slot = self.clip_mark.borrow_mut();
        if slot.is_none() {
            *slot = Some(self.cache.load(PNG.to_vec()));
        }
        let image = (*slot).clone()?;
        drop(slot);
        #[cfg(not(target_arch = "wasm32"))]
        if !image.is_ready() {
            image.wait().ok()?;
        }
        image.is_ready().then_some(image)
    }

    fn want(&self, key: &str) -> Option<Image> {
        if !self.reading.borrow().contains(key) {
            self.wanted.borrow_mut().insert(key.to_owned());
        }
        None
    }

    fn touch(&self, key: &str) {
        self.used.borrow_mut().insert(key.to_owned(), self.tick.get());
    }

    /// Sets the memory budget; tests use a small one.
    pub fn set_budget(&self, bytes: usize) {
        self.budget.set(bytes);
    }

    /// What a kept picture costs: its decoded pixels (once decoded) and its read bytes.
    fn cost(&self, key: &str, image: Option<&Image>) -> usize {
        let pixels = image.and_then(Image::size).map_or(0, |[w, h]| w as usize * h as usize * 4);
        pixels + self.bytes.borrow().get(key).map_or(0, |b| b.len())
    }

    /// Lets the least recently used pictures go until the rest fit the budget. A picture asked
    /// for since the last poll stays even over budget: it is on screen.
    fn trim(&self) {
        let now = self.tick.get();
        // Every poll trims: sum in place, and copy the keys out only when over budget.
        let mut total: usize = self.seen.borrow().iter().map(|(key, image)| self.cost(key, image.as_ref())).sum();
        if total <= self.budget.get() {
            return;
        }
        let mut costs: Vec<(u64, String, usize)> = self
            .seen
            .borrow()
            .iter()
            .map(|(key, image)| {
                let used = self.used.borrow().get(key).copied().unwrap_or(0);
                (used, key.clone(), self.cost(key, image.as_ref()))
            })
            .collect();
        costs.sort();
        let mut dropped = 0;
        for (used, key, cost) in costs {
            if total <= self.budget.get() || used >= now {
                break;
            }
            if cost == 0 {
                continue;
            }
            self.seen.borrow_mut().remove(&key);
            self.bytes.borrow_mut().remove(&key);
            self.used.borrow_mut().remove(&key);
            total -= cost;
            dropped += 1;
        }
        if dropped > 0 {
            log::info!("[chat] let {dropped} chat picture(s) go to stay within the image budget");
        }
    }

    /// Moves the keys asked for into reading and returns them by where they come from. Runs
    /// once per poll, so it also keeps the store within its budget.
    pub fn take_wanted(&self) -> Wanted {
        self.trim();
        self.tick.set(self.tick.get() + 1);
        let wanted = std::mem::take(&mut *self.wanted.borrow_mut());
        let mut reading = self.reading.borrow_mut();
        let mut out = Wanted::default();
        for key in wanted.into_iter().filter(|k| reading.insert(k.clone())) {
            match ImageSource::from_key(&key) {
                Some(ImageSource::Web(_)) => out.web.push(key),
                _ => out.files.push(key),
            }
        }
        out
    }

    /// The answer to a read or fetch of `key`: true when it was this store's.
    pub fn loaded(&self, key: &str, bytes: Option<Vec<u8>>) -> bool {
        if !self.reading.borrow_mut().remove(key) {
            return false;
        }
        self.touch(key);
        let image = bytes.map(|b| {
            let shared: Arc<[u8]> = b.into();
            self.bytes
                .borrow_mut()
                .insert(key.to_owned(), shared.clone());
            let picture = picture_bytes(&shared);
            // The usual file is all picture, and then the decoder shares these bytes.
            if picture.len() == shared.len() { self.cache.load(shared) } else { self.cache.load(picture) }
        });
        self.seen.borrow_mut().insert(key.to_owned(), image);
        true
    }

    /// A new link: the files of the crew that could not be read on the old one are asked for again
    /// when they show.
    pub fn ask_refused_again(&self) {
        self.seen.borrow_mut().retain(|key, image| image.is_some() || Source::of_key(key).is_none());
    }

    /// Whether the read of `key` failed. One that is on its way did not.
    pub fn has_failed(&self, key: &str) -> bool {
        matches!(self.seen.borrow().get(key), Some(None))
    }

    /// Somebody wants the picture for `key` that could not be read or decoded: it is asked for
    /// when it is drawn next.
    pub fn ask_again(&self, key: &str) {
        let is_here = |image: &Option<Image>| image.as_ref().is_some_and(|image| image.error().is_none());
        if self.seen.borrow().get(key).is_none_or(is_here) {
            return;
        }
        log::info!("[chat] a picture is asked for again");
        self.seen.borrow_mut().remove(key);
        self.bytes.borrow_mut().remove(key);
    }

    /// Somebody opens the file of `key`, which may have changed since it was read: it is asked for
    /// when it is drawn next.
    pub fn read_anew(&self, key: &str) {
        if !self.is_reading(key) {
            self.seen.borrow_mut().remove(key);
            self.bytes.borrow_mut().remove(key);
        }
    }

    /// Whether a read or fetch of `key` is on its way.
    pub fn is_reading(&self, key: &str) -> bool {
        self.reading.borrow().contains(key)
    }

    /// The bytes of the picture for `key`, as read or decoded from its `data:` URL.
    pub fn bytes_for(&self, key: &str) -> Option<Vec<u8>> {
        if let Some(bytes) = self.bytes.borrow().get(key) {
            return Some(bytes.to_vec());
        }
        match ImageSource::from_key(key) {
            Some(ImageSource::Data(url)) => data_url_bytes(&url),
            _ => None,
        }
    }
}

/// The bytes of a base64 `data:image/*` URL.
pub fn data_url_bytes(src: &str) -> Option<Vec<u8>> {
    let (mime, bytes) = data_payload(src)?;
    mime.starts_with("image/").then_some(bytes)
}

/// The MIME type and bytes of a base64 `data:` URL.
pub(crate) fn data_payload(src: &str) -> Option<(String, Vec<u8>)> {
    let rest = src
        .get(5..)
        .filter(|_| src.len() >= 5 && src[..5].eq_ignore_ascii_case("data:"))?;
    let (meta, payload) = rest.split_once(',')?;
    if !meta.split(';').any(|p| p == "base64") {
        return None;
    }
    let mime = meta.split(';').next().unwrap_or("").to_owned();
    base64(payload).map(|bytes| (mime, bytes))
}

/// `GET /chat/image?url=` for a web picture. The browser fetches this same-origin route,
/// so an image host that sends no CORS headers still shows (#2468).
pub(crate) fn image_proxy_path(url: &str) -> String {
    let mut out = String::from("/chat/image?url=");
    for byte in url.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn base64(text: &str) -> Option<Vec<u8>> {
    let value = |c: u8| match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' | b'-' => Some(62),
        b'/' | b'_' => Some(63),
        _ => None,
    };
    let digits: Vec<u8> = text
        .bytes()
        .filter(|c| !c.is_ascii_whitespace() && *c != b'=')
        .map(value)
        .collect::<Option<_>>()?;
    let mut out = Vec::with_capacity(digits.len() * 3 / 4);
    for chunk in digits.chunks(4) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, &d)| n | u32::from(d) << (18 - 6 * i));
        let bytes = n.to_be_bytes();
        out.extend_from_slice(&bytes[1..chunk.len()]);
    }
    Some(out)
}

#[cfg(test)]
#[path = "chat_images_props_tests.rs"]
mod props_tests;
#[cfg(test)]
#[path = "chat_images_tests.rs"]
mod tests;
