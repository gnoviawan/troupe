//! Crew faces (Faces V2): flat animal faces drawn from a [`Face`], acting out a
//! [`FaceState`].
//!
//! A face is a few stacked rasters: the body, the eyes over it, and the shut-eyes frame that a
//! blink shows. Rune's loops move them (bob, glance, nod, hop) and blink them on its own clock,
//! so drawing a face never builds an SVG again. [`Faces`] keeps each raster by face, state,
//! layer and pixel size, and a repeat frame only looks them up.

mod motion;
mod svg;

pub use svg::{Layer, PALETTE, Size, svg};

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::Arc;

use model::crew_face::{Face, FaceState};
use rune::{Color, El, Image, ImageCache, SurfaceFit, el};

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

/// The app's face rasters.
pub struct Faces {
    cache: Option<ImageCache>,
    images: RefCell<HashMap<Key, Image>>,
    built: Cell<usize>,
}

impl Default for Faces {
    fn default() -> Self {
        Faces {
            cache: None,
            images: RefCell::new(HashMap::new()),
            built: Cell::new(0),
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

fn fill() -> El {
    el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
}

impl Faces {
    /// Construct in app setup with the frame waker Rune gives `AppSpec::setup`.
    pub fn new(wake: rune::Waker) -> Self {
        Faces {
            cache: Some(ImageCache::new(wake)),
            ..Faces::default()
        }
    }

    /// How many SVGs this cache has drawn. A repeat frame of the same faces draws none.
    #[must_use]
    pub fn built(&self) -> usize {
        self.built.get()
    }

    /// Whether every face drawn so far has its pixels. A picture of a page waits for this.
    #[must_use]
    pub fn settled(&self) -> bool {
        self.images.borrow().values().all(Image::is_ready)
    }

    fn image(&self, cache: &ImageCache, key: Key, side: f32) -> Image {
        if let Some(image) = self.images.borrow().get(&key) {
            return image.clone();
        }
        self.built.set(self.built.get() + 1);
        let text = svg(key.face, key.state, key.size, key.layer);
        let image = cache.svg(Arc::<[u8]>::from(text.into_bytes()), side, SCALE);
        let mut images = self.images.borrow_mut();
        if images.len() >= CACHE_CAP {
            images.clear();
        }
        images.insert(key, image.clone());
        image
    }

    /// `face` at rest as one picture, for a place that draws pixels and not elements (a mention
    /// chip in running text). None where no raster cache exists.
    #[must_use]
    pub fn portrait(&self, face: Face, side: f32) -> Option<Image> {
        let cache = self.cache.as_ref()?;
        let size = size_for(side, Motion::Still);
        let px = (side * SCALE).round() as u32;
        let key = Key { face, state: FaceState::Idle, size, layer: Layer::Whole, px };
        Some(self.image(cache, key, side))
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
        let size = size_for(side, motion);
        let layer = |layer: Layer| {
            let key = Key {
                face,
                state,
                size,
                layer,
                px: (side * SCALE).round() as u32,
            };
            fill().pixels_fit(self.image(cache, key, side).pixels(), SurfaceFit::Fit)
        };
        let frame = Frame::new(face, size, side);
        let edge = edged.then(|| layer(Layer::Edge((2.0 / frame.unit).round() as u16)).opacity(EDGE));
        if motion == Motion::Asleep {
            return root.children(edge).child(layer(Layer::Shut));
        }
        if motion == Motion::Still || crate::base::shimmer_text::reduced_motion() {
            return root.children(edge).child(layer(Layer::Whole));
        }
        let (ox, oy) = frame.pivot();
        let mut eyes = fill().child(layer(Layer::Eyes));
        if let Some(clip) = motion::gaze(state, size) {
            eyes = eyes.looping(motion::repeating(clip, frame.unit));
        }
        let mut body = fill().origin(ox, oy).children(edge).child(layer(Layer::Body)).child(eyes);
        let open_eyes = match state {
            FaceState::Idle => face.mood < 2,
            FaceState::Working => true,
            FaceState::Done => false,
        };
        if open_eyes {
            body = body.child(layer(Layer::Shut).cycle(motion::blink(face.phase())));
        }
        if let Some(clip) = motion::body(state, size) {
            body = body.looping(motion::repeating(clip, frame.unit));
        }
        let Motion::Preview { taps } = motion else {
            return root.child(body);
        };
        if taps == 0 {
            return root.child(body);
        }
        root.child(
            fill()
                .key(format!("crew-face-hop-{taps}"))
                .origin(ox, oy)
                .looping(motion::once(motion::Clip::Hop, frame.unit))
                .child(body)
                .child(layer(Layer::Loved).looping(motion::loved()))
                .child(
                    layer(Layer::Hearts).looping(motion::play(motion::Clip::Hearts, frame.unit)),
                ),
        )
    }
}
