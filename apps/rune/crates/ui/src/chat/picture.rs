//! The place of a picture in a talk: a square among others, or a larger one when it is all there
//! is. The place is there before the picture is, as high as a photo needs, so nothing under it moves
//! when one comes. A picture on its way, one that is here and one that cannot be read each look
//! different, and a press on the last asks for it again.

use std::rc::Rc;

use model::chat_media::ChatImage;
use rune::{El, col, el, icon, text};
use theme::Tokens;
use theme::icons as i;

use super::attachments::OnImageOpen;
use super::playable::Clips;
use crate::composer::attach::humanize_name;
use crate::markdown::{Hooks, Images};
use crate::paint::hairline;
use crate::pointer;
use crate::type_::{TEXT_TOUCH_MEDIUM, TEXT_XS, TEXT_XS_MEDIUM, sans};

/// The side of a picture's or a file's square among others.
pub const TILE: f32 = 96.0;
/// The height of a picture that stands alone.
const HEIGHT: f32 = 168.0;
/// The widest it gets.
const WIDEST: f32 = 300.0;
/// Its width before its shape is known, that of a photo.
const COMING: f32 = 224.0;
/// A picture this many times as long as it is wide shows where it begins, as a page does. Its
/// middle would say nothing.
const LONG: f32 = 2.0;
/// One that is shorter than this both ways is lost on the page, so it stands in a square.
const TINY: f32 = 48.0;
/// The ground of a place, over whatever the talk stands on: a fill of its own would be lost on one
/// of the same colour.
const GROUND: f32 = 0.06;
const CORNER: f32 = 8.0;

/// In the place of a picture whose read failed.
pub const NOT_READ: &str = "This picture can't be read right now";
const TRY_AGAIN: &str = "Try again";

/// What becomes of a picture that could not be read.
pub struct Again<S> {
    /// Whether the read of this source failed.
    pub failed: Rc<dyn Fn(&str) -> bool>,
    /// Read it again.
    pub ask: Rc<dyn Fn(&mut S, &str)>,
}

impl<S> Clone for Again<S> {
    fn clone(&self) -> Self {
        Self { failed: self.failed.clone(), ask: self.ask.clone() }
    }
}

/// Where the pictures and clips of a message come from, and what a press on one does.
pub struct Pictures<'a, S> {
    pub images: Option<&'a Images>,
    pub open: Option<&'a OnImageOpen<S>>,
    pub again: Option<&'a Again<S>>,
    pub clips: Option<&'a Clips<S>>,
    pub phone: bool,
}

// By hand: a derive would ask `S: Copy`, but only references are copied.
impl<S> Clone for Pictures<'_, S> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<S> Copy for Pictures<'_, S> {}

impl<'a, S> Pictures<'a, S> {
    /// Those of a chat.
    pub fn of(hooks: &'a Hooks<S>, phone: bool) -> Self {
        let media = hooks.chat_media.as_ref();
        Self {
            images: Some(&hooks.images),
            open: media.map(|media| &media.open),
            again: media.and_then(|media| media.again.as_ref()),
            clips: media.and_then(|media| media.clips.as_ref()),
            phone,
        }
    }
}

/// The width and height of the place for a picture of `size`, or for one that is not here yet. A
/// small one that is alone keeps its own size: with a ground around it, it would look like a frame
/// that is too large, and what it leaves empty would be a hole in the talk.
pub fn place(size: Option<[u32; 2]>, alone: bool) -> [f32; 2] {
    if !alone {
        return [TILE, TILE];
    }
    let Some([w, h]) = size.map(points) else { return [COMING, HEIGHT] };
    if w < TINY && h < TINY {
        return [TILE, TILE];
    }
    let widest = (w * HEIGHT / h).min(w).clamp(TILE, WIDEST);
    let scale = (widest / w).max(HEIGHT / h).min(1.0);
    [(w * scale).clamp(TINY, widest).round(), (h * scale).clamp(TINY, HEIGHT).round()]
}

fn points(size: [u32; 2]) -> [f32; 2] {
    size.map(|side| side.max(1) as f32)
}

/// Where a picture of `size` is drawn in its place: from the top left, then its width and height.
/// It covers the place and is cut where it is longer, but it is never blown up, so a small one
/// stands in the middle.
fn drawn(size: [u32; 2], place: [f32; 2]) -> [f32; 4] {
    let [w, h] = points(size);
    let scale = (place[0] / w).max(place[1] / h).min(1.0);
    let at = |side: f32, room: f32, is_long: bool| {
        let over = side * scale - room;
        if over > 0.0 && is_long { 0.0 } else { (-over / 2.0).round() }
    };
    [at(w, place[0], w > LONG * h), at(h, place[1], h > LONG * w), w * scale, h * scale]
}

/// A place with nothing in it yet.
pub(super) fn frame(t: &Tokens, key: &str, [w, h]: [f32; 2]) -> El {
    el().key(key.to_owned())
        .size(w, h)
        .max_w_full()
        .radius(CORNER)
        .clip_rounded(CORNER)
        .fill(t.colors.foreground.alpha(GROUND))
}

/// A place with a glyph in the middle, and the words `under` it.
pub(super) fn marked(t: &Tokens, key: &str, place: [f32; 2], glyph: &'static rune::Icon, name: String, under: Option<&str>) -> El {
    let glyph = icon(glyph, 16.0).color(t.colors.muted_foreground).a11y_hidden();
    let words = |words: &str| {
        text(words.to_owned()).font(TEXT_XS).color(t.colors.muted_foreground).single_line().truncate().max_w(place[0] - 16.0).a11y_hidden()
    };
    let face = match under {
        Some(under) => col().gap(8.0).items_center().child(glyph).child(words(under)),
        None => glyph,
    };
    frame(t, key, place)
        .center()
        .help(name.clone())
        .label(name)
        .child(face)
        .child(hairline(t, CORNER))
}

/// The picture `at` of `set`, a button that opens the viewer on the set there. `alone` is for one
/// that is all its message has.
pub fn picture<S: 'static>(t: &Tokens, key: &str, set: &Rc<[ChatImage]>, at: usize, from: Pictures<'_, S>, alone: bool) -> El {
    let image = &set[at];
    let name = humanize_name(&image.name);
    let source = image.source.key();
    let picture = from.images.and_then(|images| images(source));
    let Some((shown, size)) = picture.as_ref().filter(|p| p.is_ready() && p.error().is_none()).and_then(|p| Some((p, p.size()?))) else {
        let failed = picture.as_ref().is_some_and(|p| p.error().is_some()) || from.again.is_some_and(|again| (again.failed)(source));
        if failed {
            return not_read(t, key, &name, source, from, alone);
        }
        return marked(t, key, place(None, alone), &i::IMAGE_ICON, name, None);
    };
    let place = place(Some(size), alone);
    let [x, y, w, h] = drawn(size, place);
    let tile = frame(t, key, place)
        .help(name.clone())
        .cursor(rune::Cursor::ZoomIn)
        .child(el().key(format!("{key}-picture")).pin(Some(x), Some(y), None, None).size(w, h).pixels(shown.pixels()))
        .child(hairline(t, CORNER));
    let Some(open) = from.open else { return tile.role("image").label(name) };
    // One shared set per message; the viewer gets its own copy only when it opens.
    let (open, set) = (open.clone(), set.clone());
    tile.role("button").label(format!("Open image: {name}")).on_press(move |s: &mut S| open(s, set.to_vec(), at))
}

/// The place of a picture that did not come. It says so in words: a phone has nothing to hover.
fn not_read<S: 'static>(t: &Tokens, key: &str, name: &str, source: &str, from: Pictures<'_, S>, alone: bool) -> El {
    let c = &t.colors;
    let phone = from.phone || pointer::coarse();
    let (small, medium) = if phone { (sans(15.0, 400.0, 20.0), TEXT_TOUCH_MEDIUM) } else { (TEXT_XS, TEXT_XS_MEDIUM) };
    // A phone's words would fill the square, so there it only says what a press does.
    let short = !alone && phone && from.again.is_some();
    let glyph = (alone || !phone || short).then(|| icon(&i::REFRESH_CW, 14.0).color(c.muted_foreground).a11y_hidden());
    let again = ((alone || short) && from.again.is_some()).then(|| text(TRY_AGAIN).font(medium).color(c.foreground).single_line());
    let words = (!short).then(|| text(NOT_READ).font(small).color(c.muted_foreground).align(rune::Align::Center).wrap());
    let inside = col().w_full().px(if alone { 16.0 } else { 4.0 }).gap(4.0).items_center().children(glyph).children(words).children(again);
    let place = frame(t, key, place(None, alone)).center().help(name.to_owned()).child(inside).child(hairline(t, CORNER));
    let label = format!("{name}. {NOT_READ}");
    let Some(again) = from.again else { return place.role("image").label(label) };
    let (ask, source) = (again.ask.clone(), source.to_owned());
    place.role("button").label(format!("{label}. {TRY_AGAIN}")).hover(c.foreground.alpha(0.1)).on_press(move |s: &mut S| ask(s, &source))
}

#[cfg(test)]
#[path = "picture_tests.rs"]
mod tests;
