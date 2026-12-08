//! Pictures for chat images (`ChatMedia.tsx`'s `useChatMediaState`), by source key
//! (`model::chat_media::ImageSource`): a `data:` URL decodes in process; a file path is read
//! once through the host's file route (`GET /fs/raw`, which also caps an image at 25 MiB)
//! and decoded off the UI thread; an `https:` address is fetched as a browser loads an
//! `<img>` (on web by the browser itself, on desktop by the app with no credentials). A read
//! the host refuses, a failed fetch or bytes that do not decode show the file card or the
//! broken-image glyph and the alt text.
//!
//! The bytes of reads and fetches stay with their picture so Download saves them as shown.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;
use std::sync::Arc;

use model::chat_media::ImageSource;
use rune::{Image, ImageCache, Waker};

/// What the app reads next for the chat's pictures.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Wanted {
    /// Absolute paths, read through the host.
    pub files: Vec<String>,
    /// `https:` addresses the app fetches itself (desktop only; the browser fetches its own).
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
    /// The most the kept pictures may cost, in bytes.
    budget: usize,
    /// The frame each kept key was last drawn (or loaded) in, for least-recently-drawn trims.
    used: RefCell<HashMap<String, u64>>,
    /// The frame `trim` ends next.
    frame: Cell<u64>,
    /// Whether a picture was drawn since the last `trim`: a poll with no view in between
    /// ends no frame, so what is on screen never reads as stale.
    drawn: Cell<bool>,
}

/// How much the chat keeps of pictures it is not drawing: encoded bytes plus decoded RGBA.
pub const IMAGE_CACHE_BUDGET: usize = 192 * 1024 * 1024;

impl ChatImages {
    pub fn new(wake: Waker) -> Rc<Self> {
        Self::with_budget(wake, IMAGE_CACHE_BUDGET)
    }

    /// A store that keeps pictures costing up to `budget` bytes.
    pub fn with_budget(wake: Waker, budget: usize) -> Rc<Self> {
        Rc::new(ChatImages {
            cache: ImageCache::new(wake),
            seen: RefCell::default(),
            bytes: RefCell::default(),
            wanted: RefCell::default(),
            reading: RefCell::default(),
            budget,
            used: RefCell::default(),
            frame: Cell::new(0),
            drawn: Cell::new(false),
        })
    }

    fn touch(&self, key: &str) {
        let frame = self.frame.get();
        self.drawn.set(true);
        let mut used = self.used.borrow_mut();
        match used.get_mut(key) {
            Some(at) => *at = frame,
            None => {
                used.insert(key.to_owned(), frame);
            }
        }
    }

    /// What `key`'s picture costs: its kept bytes (or its `data:` key) and its decoded RGBA.
    fn cost(&self, key: &str) -> usize {
        let encoded = self.bytes.borrow().get(key).map_or(key.len(), |b| b.len());
        let decoded = self.seen.borrow().get(key).and_then(|i| i.as_ref().and_then(Image::size)).map_or(0, |[w, h]| w as usize * h as usize * 4);
        encoded + decoded
    }

    /// Ends a frame: drops the least recently drawn pictures while the kept ones cost more
    /// than the budget. A picture drawn this frame stays; a dropped one is read again when
    /// it is next drawn (#2468).
    pub fn trim(&self) {
        if !self.drawn.replace(false) {
            return;
        }
        let frame = self.frame.get();
        self.frame.set(frame + 1);
        let mut total: usize = self.seen.borrow().keys().map(|k| self.cost(k)).sum();
        if total <= self.budget {
            return;
        }
        let seen = self.seen.borrow();
        let mut stale: Vec<(u64, String)> = self.used.borrow().iter().filter(|(k, at)| **at < frame && seen.contains_key(*k)).map(|(k, at)| (*at, k.clone())).collect();
        drop(seen);
        stale.sort();
        let mut dropped = 0usize;
        for (_, key) in stale {
            if total <= self.budget {
                break;
            }
            total = total.saturating_sub(self.cost(&key));
            self.seen.borrow_mut().remove(&key);
            self.bytes.borrow_mut().remove(&key);
            self.used.borrow_mut().remove(&key);
            dropped += 1;
        }
        if dropped > 0 {
            log::info!("[chat] dropped {dropped} cached chat image(s) over the cache budget");
        }
    }

    /// The picture for the source key `src`, decoded once per source; None while a read is on
    /// its way and for a source that has none.
    pub fn get(&self, src: &str) -> Option<Image> {
        self.touch(src);
        if let Some(found) = self.seen.borrow().get(src) {
            return found.clone();
        }
        let image = match ImageSource::from_key(src) {
            Some(ImageSource::Data(url)) => data_url_bytes(&url).map(|bytes| self.cache.load(bytes)),
            Some(ImageSource::File(_)) => return self.want(src),
            #[cfg(target_arch = "wasm32")]
            Some(ImageSource::Web(url)) => Some(self.cache.url(&url, 1024.0, 1.0)),
            #[cfg(not(target_arch = "wasm32"))]
            Some(ImageSource::Web(_)) => return self.want(src),
            None => {
                log::info!("[chat] no picture for an image source the chat cannot read");
                None
            }
        };
        self.seen.borrow_mut().insert(src.to_owned(), image.clone());
        image
    }

    fn want(&self, key: &str) -> Option<Image> {
        if !self.reading.borrow().contains(key) {
            self.wanted.borrow_mut().insert(key.to_owned());
        }
        None
    }

    /// Moves the keys asked for into reading and returns them by where they come from.
    pub fn take_wanted(&self) -> Wanted {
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
        let image = bytes.map(|b| {
            let shared: Arc<[u8]> = b.into();
            self.bytes.borrow_mut().insert(key.to_owned(), shared.clone());
            self.cache.load(shared)
        });
        self.seen.borrow_mut().insert(key.to_owned(), image);
        self.touch(key);
        true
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
    let rest = src.strip_prefix("data:image/")?;
    let (meta, payload) = rest.split_once(',')?;
    if !meta.split(';').any(|p| p == "base64") {
        return None;
    }
    base64(payload)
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
    let digits: Vec<u8> = text.bytes().filter(|c| !c.is_ascii_whitespace() && *c != b'=').map(value).collect::<Option<_>>()?;
    let mut out = Vec::with_capacity(digits.len() * 3 / 4);
    for chunk in digits.chunks(4) {
        let n = chunk.iter().enumerate().fold(0u32, |n, (i, &d)| n | u32::from(d) << (18 - 6 * i));
        let bytes = n.to_be_bytes();
        out.extend_from_slice(&bytes[1..chunk.len()]);
    }
    Some(out)
}

#[cfg(test)]
#[path = "chat_images_tests.rs"]
mod tests;
