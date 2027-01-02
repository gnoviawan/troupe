//! Crew faces (Faces V2): flat animal faces drawn from a [`Face`], acting out a
//! [`FaceState`].
//!
//! A face is a few stacked rasters: the body, the eyes over it, and the shut-eyes frame that a
//! blink shows. Rune's loops move them (bob, glance, nod, hop) and blink them on its own clock,
//! so drawing a face never builds an SVG again. [`Faces`] keeps each raster by face, state,
//! layer and pixel size, and a repeat frame only looks them up.
//!
//! The rasters of one face are ready one by one, off the UI thread, and the library shows each as
//! soon as it is. So [`Faces`] puts a face on the page only when all its rasters are ready. Until
//! then the last whole drawing of the same face stands there, or nothing, and [`Faces::arrived`]
//! tells the app's poll when the page can be built again with the whole one.
//!
//! A teammate can have a picture instead ([`Faces::picture`]).

mod motion;
mod own;
mod svg;

pub use svg::{Layer, PALETTE, Size, svg};

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use model::crew_face::{Face, FaceState};
use rune::{Color, El, Image, ImageCache, SurfaceFit, Transition, el};

#[cfg(test)]
#[path = "tests.rs"]
mod tests;

/// Rasterize at 2×; Rune's mips keep smaller or lower-scale draws crisp.
const SCALE: f32 = 2.0;
/// Rasters kept before the table starts over. A crew view draws a few layers per member.
const CACHE_CAP: usize = 512;

/// How strong the line around a face on a white page is: black at this share is the grey of the
/// light theme's `border`.
const EDGE: f32 = 0.15;

/// How much a face moves where it is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    /// Drawn once and never moves: lists of many faces, and pickers.
    Still,
    /// The shut-eyes frame, which never moves: a member who is paused.
    Asleep,
    /// Acts out its state. Faces of 32 pt or less only blink at rest.
    Ambient,
    /// The large hire preview. Each tap counted in `taps` plays the loved reaction once.
    Preview { taps: u32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Key {
    face: Face,
    state: FaceState,
    size: Size,
    layer: Layer,
    px: u32,
}

/// One drawing of a face: everything its rasters are chosen by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Look {
    face: Face,
    state: FaceState,
    size: Size,
    px: u32,
    /// `Whole` or `Shut` for one that never moves, `Body` for one that acts, `Loved` for the
    /// reaction to a tap.
    base: Layer,
    edged: bool,
}

impl Look {
    /// Every raster that has to be there before this drawing is shown.
    fn layers(self) -> Vec<Layer> {
        let mut layers = vec![self.base];
        match self.base {
            Layer::Body => {
                layers.push(Layer::Eyes);
                if self.blinks() {
                    layers.push(Layer::Shut);
                }
            }
            Layer::Loved => layers.push(Layer::Hearts),
            _ => {}
        }
        layers.extend(self.edge());
        layers
    }

    fn blinks(self) -> bool {
        match self.state {
            FaceState::Idle => self.face.mood < 2,
            FaceState::Working => true,
            FaceState::Done => false,
        }
    }

    /// The line around the head: 1 pt outside it at the size the face was rasterized for.
    fn edge(self) -> Option<Layer> {
        let unit = Frame::new(self.face, self.size, self.px as f32 / SCALE).unit;
        self.edged.then(|| Layer::Edge((2.0 / unit).round() as u16))
    }

    fn key(self, layer: Layer) -> Key {
        Key { face: self.face, state: self.state, size: self.size, layer, px: self.px }
    }
}

/// The rasters of one [`Look`].
type Parts = Vec<(Layer, Image)>;

fn is_whole(parts: &[(Layer, Image)]) -> bool {
    parts.iter().all(|(_, image)| image.is_ready())
}

/// The app's face rasters.
pub struct Faces {
    cache: Option<ImageCache>,
    images: RefCell<HashMap<Key, Image>>,
    /// Asked for while a raster was missing: the page shows something else, or nothing, there.
    waiting: RefCell<HashMap<Look, Parts>>,
    /// What was drawn whole, the latest last.
    drawn: RefCell<HashMap<Face, Vec<Look>>>,
    built: Cell<usize>,
    own: own::Pictures,
}

impl Default for Faces {
    fn default() -> Self {
        Faces {
            cache: None,
            images: RefCell::new(HashMap::new()),
            waiting: RefCell::new(HashMap::new()),
            drawn: RefCell::new(HashMap::new()),
            built: Cell::new(0),
            own: own::Pictures::default(),
        }
    }
}

/// The face's fur colour, for its swatch and for the tile drawn where no raster cache exists.
#[must_use]
pub fn fur(face: Face) -> Color {
    let hex = PALETTE[usize::from(face.tone) % PALETTE.len()][0];
    Color::srgb(u32::from_str_radix(&hex[1..], 16).unwrap_or(0))
}

/// The face's size class when drawn `side` points square.
#[must_use]
pub fn size_for(side: f32, motion: Motion) -> Size {
    match motion {
        Motion::Preview { .. } => Size::Preview,
        _ if side <= 32.0 => Size::Mini,
        _ => Size::Normal,
    }
}

/// Where the face's frame sits in a `side`-point square: points per SVG unit, and the offset
/// of the SVG origin.
struct Frame {
    unit: f32,
    view: [f32; 4],
    pad: [f32; 2],
    side: f32,
}

impl Frame {
    fn new(face: Face, size: Size, side: f32) -> Frame {
        let view = size.view_box(face.gear);
        let unit = side / view[2].max(view[3]);
        Frame {
            unit,
            view,
            pad: [(side - view[2] * unit) / 2.0, (side - view[3] * unit) / 2.0],
            side,
        }
    }

    /// The design's `transform-origin: 120px 148px`, as a fraction of the square.
    fn pivot(&self) -> (f32, f32) {
        let at = |pad: f32, origin: f32, v: f32| (pad + (v - origin) * self.unit) / self.side;
        (
            at(self.pad[0], self.view[0], 120.0),
            at(self.pad[1], self.view[1], 148.0),
        )
    }
}

/// A part of a face. It is there, or gone, in one frame: by default the library fades what comes
/// and what goes, and between two drawings the page would shine through both.
fn fill() -> El {
    el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).transition(Transition::none())
}

impl Faces {
    /// Construct in app setup with the frame waker Rune gives `AppSpec::setup`.
    pub fn new(wake: rune::Waker) -> Self {
        Faces {
            own: own::Pictures::new(wake.clone()),
            cache: Some(ImageCache::new(wake)),
            ..Faces::default()
        }
    }

    /// The same with the pictures `other` has read.
    #[must_use]
    pub fn with_pictures_of(mut self, other: Faces) -> Self {
        self.own.take_over(other.own, self.cache.as_ref());
        self
    }

    /// How many SVGs this cache has drawn. A repeat frame of the same faces draws none.
    #[must_use]
    pub fn built(&self) -> usize {
        self.built.get()
    }

    /// Whether a face the page was built without is whole now: the page has to be built again. The
    /// app's poll asks, which the library runs when a raster is ready.
    #[must_use]
    pub fn arrived(&self) -> bool {
        let mut waiting = self.waiting.borrow_mut();
        let before = waiting.len();
        waiting.retain(|_, parts| !is_whole(parts));
        self.own.arrived() | (waiting.len() != before)
    }

    /// Whether no face waits any more. A picture of a page waits for this. Not the same as "all
    /// rasters are ready": one that got ready after the page was built is not in its picture, so
    /// this stays false until [`Self::arrived`] has the page built again.
    #[must_use]
    pub fn settled(&self) -> bool {
        self.waiting.borrow().is_empty() && self.own.settled()
    }

    /// The picture that `mark` names, round, for a place that draws pixels and not elements. None until
    /// it is here, and the character belongs there then.
    #[must_use]
    pub fn picture_pixels(&self, mark: &str) -> Option<Image> {
        self.own.get(mark)
    }

    /// The picture that `mark` names in a `side`-point square, where its character would stand. None
    /// until it is here. `edged` is for one that stands on a white page ([`Self::view_edged`]).
    #[must_use]
    pub fn picture(&self, mark: &str, side: f32, edged: bool) -> Option<El> {
        let image = self.own.get(mark)?;
        let edge = edged.then(|| fill().radius(side / 2.0).border(1.0, Color::BLACK.alpha(EDGE)));
        let drawn = fill().pixels_fit(image.pixels(), SurfaceFit::Fit);
        Some(el().size(side, side).shrink().a11y_hidden().child(drawn).children(edge))
    }

    /// The marks that were drawn and have to be fetched, each once.
    #[must_use]
    pub fn wanted_pictures(&self) -> Vec<String> {
        self.own.take_wanted()
    }

    /// What came back for `mark`: the stored PNG, or None when it could not be had.
    pub fn picture_landed(&self, mark: &str, png: Option<Vec<u8>>) {
        self.own.landed(mark, png, self.cache.as_ref());
    }

    /// Whether `mark` could not be had.
    #[must_use]
    pub fn picture_failed(&self, mark: &str) -> bool {
        self.own.has_failed(mark)
    }

    /// The stored PNG of `mark`, once it is here.
    #[must_use]
    pub fn picture_bytes(&self, mark: &str) -> Option<Rc<[u8]>> {
        self.own.png(mark)
    }

    /// There is a new link: what is not here is asked for again.
    pub fn ask_for_pictures_again(&self) {
        self.own.ask_again();
    }

    /// The link is back: the computer may have by now what it could not give.
    pub fn ask_for_lost_pictures_again(&self) {
        self.own.ask_failed_again();
    }

    fn image(&self, cache: &ImageCache, key: Key) -> Image {
        if let Some(image) = self.images.borrow().get(&key) {
            return image.clone();
        }
        self.built.set(self.built.get() + 1);
        let text = svg(key.face, key.state, key.size, key.layer);
        let image = cache.svg(Arc::<[u8]>::from(text.into_bytes()), key.px as f32 / SCALE, SCALE);
        let mut images = self.images.borrow_mut();
        if images.len() >= CACHE_CAP {
            images.clear();
            self.drawn.borrow_mut().clear();
        }
        images.insert(key, image.clone());
        image
    }

    /// Asks for the rasters of `look`. Until all are ready it waits, and what is kept across
    /// commits around it is built again then.
    fn ask(&self, cache: &ImageCache, look: Look) -> (Parts, bool) {
        let parts: Parts = look.layers().into_iter().map(|layer| (layer, self.image(cache, look.key(layer)))).collect();
        let whole = is_whole(&parts);
        if !whole {
            crate::markdown::probe::until_ready(parts.iter().map(|(_, image)| image.clone()).collect());
            self.waiting.borrow_mut().insert(look, parts.clone());
        }
        (parts, whole)
    }

    fn note_drawn(&self, look: Look) {
        let mut drawn = self.drawn.borrow_mut();
        let looks = drawn.entry(look.face).or_default();
        if looks.last() != Some(&look) {
            looks.retain(|seen| *seen != look);
            looks.push(look);
        }
    }

    /// What stands where `look` is not whole yet: the last whole drawing of the same face, first
    /// one of the same size and kind.
    fn stand_in(&self, look: Look) -> Option<(Look, Parts)> {
        let images = self.images.borrow();
        let kept = |old: Look| -> Option<Parts> {
            let ready = |layer| images.get(&old.key(layer)).filter(|image| image.is_ready());
            old.layers().into_iter().map(|layer| Some((layer, ready(layer)?.clone()))).collect()
        };
        let drawn = self.drawn.borrow();
        let looks = drawn.get(&look.face)?.iter().enumerate();
        looks
            .filter_map(|(at, old)| Some(((old.px == look.px, old.base == look.base, at), *old, kept(*old)?)))
            .max_by_key(|(rank, ..)| *rank)
            .map(|(_, old, parts)| (old, parts))
    }

    /// `face` at rest as one picture, for a place that draws pixels and not elements (a mention
    /// chip in running text). None where no raster cache exists.
    #[must_use]
    pub fn portrait(&self, face: Face, side: f32) -> Option<Image> {
        let cache = self.cache.as_ref()?;
        let size = size_for(side, Motion::Still);
        let px = (side * SCALE).round() as u32;
        let look = Look { face, state: FaceState::Idle, size, px, base: Layer::Whole, edged: false };
        self.ask(cache, look).0.pop().map(|(_, image)| image)
    }

    /// `face` acting out `state` in a `side`-point square. Decorative: the caller names it.
    pub fn view(&self, face: Face, state: FaceState, side: f32, motion: Motion) -> El {
        self.draw(face, state, side, motion, false)
    }

    /// [`Self::view`] with a line of 1 pt around the head, for a face that stands on a white page:
    /// its light parts, a chin or a whole pale face, have no edge there.
    pub fn view_edged(&self, face: Face, state: FaceState, side: f32, motion: Motion) -> El {
        self.draw(face, state, side, motion, true)
    }

    fn draw(&self, face: Face, state: FaceState, side: f32, motion: Motion, edged: bool) -> El {
        let root = el().size(side, side).shrink().a11y_hidden();
        let Some(cache) = self.cache.as_ref() else {
            return root.radius(side / 2.0).fill(fur(face));
        };
        let base = match motion {
            Motion::Asleep => Layer::Shut,
            Motion::Still => Layer::Whole,
            _ if crate::base::shimmer_text::reduced_motion() => Layer::Whole,
            _ => Layer::Body,
        };
        let px = (side * SCALE).round() as u32;
        let asked = Look { face, state, size: size_for(side, motion), px, base, edged };
        // Asked for before the first tap, so that the tap finds it there.
        let reaction = match motion {
            Motion::Preview { taps } if base == Layer::Body => {
                Some((taps, self.ask(cache, Look { base: Layer::Loved, edged: false, ..asked })))
            }
            _ => None,
        };
        let (parts, whole) = self.ask(cache, asked);
        let (look, parts) = if whole {
            self.note_drawn(asked);
            (asked, parts)
        } else {
            let Some(old) = self.stand_in(asked) else { return root };
            old
        };
        let layer = |layer: Layer| picture(&parts, layer);
        let edge = look.edge().map(|edge| layer(edge).opacity(EDGE));
        if look.base != Layer::Body {
            return root.children(edge).child(layer(look.base));
        }
        let frame = Frame::new(face, look.size, side);
        let (ox, oy) = frame.pivot();
        let mut eyes = fill().child(layer(Layer::Eyes));
        if let Some(clip) = motion::gaze(look.state, look.size) {
            eyes = eyes.looping(motion::repeating(clip, frame.unit));
        }
        let mut body = fill().origin(ox, oy).children(edge).child(layer(Layer::Body)).child(eyes);
        if look.blinks() {
            body = body.child(layer(Layer::Shut).cycle(motion::blink(face.phase())));
        }
        if let Some(clip) = motion::body(look.state, look.size) {
            body = body.looping(motion::repeating(clip, frame.unit));
        }
        let Some((taps @ 1.., (reaction, true))) = reaction else {
            return root.child(body);
        };
        root.child(
            fill()
                .key(format!("crew-face-hop-{taps}"))
                .origin(ox, oy)
                .looping(motion::once(motion::Clip::Hop, frame.unit))
                .child(body)
                .child(picture(&reaction, Layer::Loved).looping(motion::loved()))
                .child(
                    picture(&reaction, Layer::Hearts).looping(motion::play(motion::Clip::Hearts, frame.unit)),
                ),
        )
    }
}

fn picture(parts: &[(Layer, Image)], layer: Layer) -> El {
    let image = parts.iter().find(|(part, _)| *part == layer).map(|(_, image)| image);
    image.map_or_else(fill, |image| fill().pixels_fit(image.pixels(), SurfaceFit::Fit))
}
