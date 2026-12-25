//! Pictures for images in the Markdown editor's preview (`editor-file-url.ts`). A local
//! image, a relative one against the open file's folder, is read through the host's file
//! route (`GET /fs/raw`, which also caps an image at 25 MiB) once per path and decoded off
//! the UI thread; a `data:` image decodes in process. A path outside the project, a read the
//! host refuses, and a web address show the broken-image glyph and the alt text
//! (`model::editor::images`).

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

use model::editor::images::{self, Source};
use model::picture_bytes::picture_bytes;
use rune::{Image, ImageCache, Waker};

use crate::State;

pub struct EditorImages {
    cache: ImageCache,
    /// Decoded pictures by path (or `data:` source); None for a refused read.
    seen: RefCell<HashMap<String, Option<Image>>>,
    /// Paths a preview asked for this frame that nobody has read yet.
    wanted: RefCell<BTreeSet<String>>,
    /// Paths whose read is on its way.
    reading: RefCell<BTreeSet<String>>,
    /// Reads on their way whose file changed since they started: their bytes may be the
    /// old ones, so they are dropped and the path is read again.
    stale: RefCell<BTreeSet<String>>,
    /// The active project's folder; local images must sit inside it.
    root: RefCell<Option<String>>,
    /// SVG drawings in flight, newest last. The web decoder drops a request whose
    /// handle died before the task runs, so each open preview keeps its own.
    svg: RefCell<Vec<(String, Image)>>,
}

impl EditorImages {
    /// The SVG buffer as a drawing (`SvgPreview`'s blob image).
    pub fn raster_svg(&self, text: &str) -> Image {
        const KEPT: usize = 8;
        let found = self.svg.borrow().iter().position(|(held, _)| held == text);
        if let Some(i) = found {
            let mut held = self.svg.borrow_mut();
            let image = held[i].1.clone();
            let item = held.remove(i);
            held.push(item);
            return image;
        }
        let (w, h) = ui::editor::svg_points(text);
        let image = self.cache.svg(text.as_bytes(), w.max(h), 2.0);
        let mut held = self.svg.borrow_mut();
        held.push((text.to_owned(), image.clone()));
        if held.len() > KEPT {
            held.remove(0);
        }
        image
    }

    /// How many SVG drawings this store is keeping alive.
    pub(crate) fn svg_held(&self) -> usize {
        self.svg.borrow().len()
    }

    pub fn new(wake: Waker) -> Rc<Self> {
        Rc::new(EditorImages {
            cache: ImageCache::new(wake),
            seen: RefCell::default(),
            wanted: RefCell::default(),
            reading: RefCell::default(),
            stale: RefCell::default(),
            root: RefCell::default(),
            svg: RefCell::default(),
        })
    }

    /// The picture for the image `src` of the Markdown file `file`, if there is one yet.
    pub fn get(&self, file: &str, src: &str) -> Option<Image> {
        let root = self.root.borrow().clone();
        match images::resolve(src, file, root.as_deref()) {
            Source::Data => {
                let key = src.trim();
                if let Some(found) = self.seen.borrow().get(key) {
                    return found.clone();
                }
                let image = crate::chat_images::data_url_bytes(key).map(|bytes| self.cache.load(picture_bytes(&bytes)));
                self.seen.borrow_mut().insert(key.to_owned(), image.clone());
                image
            }
            Source::File(path) => {
                if let Some(found) = self.seen.borrow().get(&path) {
                    return found.clone();
                }
                if !self.reading.borrow().contains(&path) {
                    self.wanted.borrow_mut().insert(path);
                }
                None
            }
            Source::Web | Source::None => None,
        }
    }

    /// Moves the paths asked for into reading and returns them.
    fn take_wanted(&self) -> Vec<String> {
        let wanted = std::mem::take(&mut *self.wanted.borrow_mut());
        let mut reading = self.reading.borrow_mut();
        wanted.into_iter().filter(|p| reading.insert(p.clone())).collect()
    }

    /// The host's answer to a read: true when it was this store's.
    fn loaded(&self, path: &str, bytes: Option<Vec<u8>>) -> bool {
        if !self.reading.borrow_mut().remove(path) {
            return false;
        }
        if self.stale.borrow_mut().remove(path) {
            return true;
        }
        let image = bytes.map(|b| self.cache.load(picture_bytes(&b)));
        self.seen.borrow_mut().insert(path.to_owned(), image);
        true
    }

    /// Drops what was read for `path` (and anything under it, for a folder) and every
    /// refused read, so the preview reads them again: React fetches with `no-store`, so a
    /// picture saved, replaced or created since shows its new bytes.
    pub fn forget(&self, path: &str) {
        // The keys are canonical (`/` separators): an explorer path on Windows uses `\\`.
        let path = model::workspace::canonical_path(path);
        let path = path.trim_end_matches('/');
        let under = |p: &str| p == path || p.strip_prefix(path).is_some_and(|rest| rest.starts_with('/'));
        self.seen.borrow_mut().retain(|key, image| image.is_some() && !under(key));
        let reading = self.reading.borrow();
        self.stale.borrow_mut().extend(reading.iter().filter(|p| under(p)).cloned());
    }

    fn set_root(&self, root: Option<String>) {
        *self.root.borrow_mut() = root;
    }
}

impl State {
    /// Starts the reads the previews asked for since the last poll.
    pub(crate) fn pump_editor_images(&mut self) {
        let Some(store) = self.session.editor_images.clone() else { return };
        store.set_root(self.active_project().and_then(|p| p.path.clone()));
        let wanted = store.take_wanted();
        if wanted.is_empty() {
            return;
        }
        match &mut self.session.host {
            Some(host) => {
                log::info!("[editor] reading {} preview image(s)", wanted.len());
                for path in wanted {
                    host.fetch_bytes(path);
                }
            }
            None => {
                for path in wanted {
                    store.loaded(&path, None);
                }
            }
        }
    }

    /// A file was saved, renamed or deleted: the preview images read it again.
    pub(crate) fn editor_images_forget(&self, path: &str) {
        if let Some(store) = &self.session.editor_images {
            store.forget(path);
        }
    }

    /// Hands a raw read to the preview images; true when it was theirs.
    pub(crate) fn editor_image_read(&mut self, path: &str, result: &Result<Vec<u8>, (String, String)>) -> bool {
        let Some(store) = &self.session.editor_images else { return false };
        if let Err((code, _)) = result
            && store.reading.borrow().contains(path)
        {
            log::warn!("[editor] a preview image read was refused ({code})");
        }
        store.loaded(path, result.as_ref().ok().cloned())
    }
}

#[cfg(test)]
#[path = "editor_images_tests.rs"]
mod tests;
