//! The pictures teammates have instead of a character. Each has a mark that names what is in it, so one
//! that was read once is never read again. A place that draws one asks for it here, and the app
//! fetches what was asked for. Until it is here the character stands there.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

use rune::image::{ImageLimits, raster_rgba_contain};
use rune::{Image, ImageCache, Waker};

/// The side of a stored picture, in pixels.
const SIDE: u32 = 256;

enum State {
    /// The app has to fetch it.
    Wanted,
    Asked,
    Here(Picture),
    Failed,
}

struct Picture {
    png: Rc<[u8]>,
    /// Round, with nothing in its corners. None where no raster cache exists.
    image: Option<Image>,
}

struct Mark {
    state: State,
    /// It can be drawn. What is kept across commits around a place that still waits looks here.
    here: Rc<Cell<bool>>,
}

#[derive(Default)]
pub(super) struct Pictures {
    marks: RefCell<BTreeMap<String, Mark>>,
    /// Runs the app's poll, which fetches what was asked for.
    wake: Option<Waker>,
}

/// The stored picture as pixels, cut to a circle.
fn round(png: &[u8]) -> Option<(u32, Vec<u8>)> {
    let (w, h, mut pixels) = raster_rgba_contain(png, SIDE, SIDE, ImageLimits::new()).ok()?;
    if w != h {
        return None;
    }
    let middle = w as f32 / 2.0;
    for (n, pixel) in pixels.chunks_exact_mut(4).enumerate() {
        let (x, y) = (n as u32 % w, n as u32 / w);
        let far = (x as f32 + 0.5 - middle).hypot(y as f32 + 0.5 - middle);
        let share = (middle - far + 0.5).clamp(0.0, 1.0);
        pixel[3] = (f32::from(pixel[3]) * share).round() as u8;
    }
    Some((w, pixels))
}

fn read(cache: Option<&ImageCache>, png: Rc<[u8]>) -> Option<Picture> {
    let (side, pixels) = round(&png)?;
    Some(Picture { png, image: cache.map(|cache| cache.rgba(side, side, pixels)) })
}

impl Pictures {
    pub fn new(wake: Waker) -> Self {
        Self { wake: Some(wake), ..Self::default() }
    }

    /// Takes the pictures that `other` read, drawn with `cache` now.
    pub fn take_over(&mut self, other: Self, cache: Option<&ImageCache>) {
        let here = other.marks.into_inner().into_iter().filter_map(|(mark, kept)| {
            let State::Here(picture) = kept.state else { return None };
            let picture = read(cache, picture.png)?;
            Some((mark, Mark { state: State::Here(picture), here: Rc::default() }))
        });
        self.marks = RefCell::new(here.collect());
    }

    /// The picture `mark` once it can be drawn. One nobody asked for yet is fetched.
    pub fn get(&self, mark: &str) -> Option<Image> {
        let mut marks = self.marks.borrow_mut();
        let kept = marks.entry(mark.to_owned()).or_insert_with(|| {
            // The poll that fetches it ran before the page that draws it.
            if let Some(wake) = &self.wake {
                wake();
            }
            Mark { state: State::Wanted, here: Rc::default() }
        });
        let image = match &kept.state {
            State::Here(picture) => picture.image.clone().filter(Image::is_ready),
            _ => None,
        };
        if image.is_none() {
            crate::markdown::probe::until_here(&kept.here);
        }
        image
    }

    pub fn png(&self, mark: &str) -> Option<Rc<[u8]>> {
        match &self.marks.borrow().get(mark)?.state {
            State::Here(picture) => Some(picture.png.clone()),
            _ => None,
        }
    }

    pub fn has_failed(&self, mark: &str) -> bool {
        self.marks.borrow().get(mark).is_some_and(|kept| matches!(kept.state, State::Failed))
    }

    pub fn take_wanted(&self) -> Vec<String> {
        let mut marks = self.marks.borrow_mut();
        let wanted = marks.iter_mut().filter(|(_, kept)| matches!(kept.state, State::Wanted));
        wanted
            .map(|(mark, kept)| {
                kept.state = State::Asked;
                mark.clone()
            })
            .collect()
    }

    pub fn landed(&self, mark: &str, png: Option<Vec<u8>>, cache: Option<&ImageCache>) {
        let state = png.and_then(|png| read(cache, png.into())).map_or(State::Failed, State::Here);
        let mut marks = self.marks.borrow_mut();
        let here = marks.remove(mark).map(|kept| kept.here).unwrap_or_default();
        marks.insert(mark.to_owned(), Mark { state, here });
    }

    /// Nobody answers what an old link was asked, and another may have what one could not give.
    pub fn ask_again(&self) {
        for kept in self.marks.borrow_mut().values_mut() {
            if matches!(kept.state, State::Asked | State::Failed) {
                kept.state = State::Wanted;
            }
        }
    }

    /// The link is back. What the old one was asked and never answered is on its way again already.
    pub fn ask_failed_again(&self) {
        for kept in self.marks.borrow_mut().values_mut() {
            if matches!(kept.state, State::Failed) {
                kept.state = State::Wanted;
            }
        }
    }

    /// Whether one that a page was built without can be drawn now.
    pub fn arrived(&self) -> bool {
        let mut any = false;
        for kept in self.marks.borrow().values() {
            let ready = matches!(&kept.state, State::Here(picture) if picture.image.as_ref().is_some_and(Image::is_ready));
            any |= ready && !kept.here.replace(true);
        }
        any
    }

    /// Whether the page was built with every picture that is here.
    pub fn settled(&self) -> bool {
        let drawn = |kept: &Mark| kept.here.get() || !matches!(&kept.state, State::Here(picture) if picture.image.is_some());
        self.marks.borrow().values().all(drawn)
    }
}

#[cfg(test)]
#[path = "own_tests.rs"]
mod tests;
