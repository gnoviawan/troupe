//! The full-window image viewer (`ImageGalleryLightbox`): Close at the top left, Download at
//! the top right, the image fitted in the middle, Previous and Next on its sides and an
//! "n of m" counter under it when the set has more than one image. Escape and a press beside
//! the image close it; ArrowLeft and ArrowRight page through the set.

use std::rc::Rc;

use model::chat_media::{Lightbox, media_file_name};
use rune::{El, Image, Key, SurfaceFit, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use crate::overlay::Close;
use crate::type_::sans;

/// The overlay key the viewer opens under.
pub const LIGHTBOX: &str = "image-lightbox";

/// From this width Previous and Next show (`NAV_BUTTON_CLASS`'s `hidden sm:flex`).
const NAV_MIN_WIDTH: f32 = 640.0;

/// How far a mostly horizontal drag travels before it pages, in points.
const SWIPE_DISTANCE: f32 = 48.0;

/// The page a finished drag turns to: -1, +1, or 0 for a short, mostly vertical or
/// cancelled drag. A swipe left shows the next image, as React's scroll-snap track does.
fn swipe_step(d: &rune::Drag) -> isize {
    if d.phase != rune::Phase::Up || d.cancelled() || d.dx.abs() < SWIPE_DISTANCE || d.dx.abs() <= d.dy.abs() {
        return 0;
    }
    if d.dx < 0.0 { 1 } else { -1 }
}

/// `e` paging on a horizontal swipe; a drag past the click slop is not a press, so a swipe
/// that starts beside the image does not close the viewer.
fn swipeable<S: 'static>(e: El, step: &Rc<dyn Fn(&mut S, isize)>) -> El {
    let step = step.clone();
    e.on_drag(move |s: &mut S, d: &mut rune::Drag, _tx: &mut rune::Tx| {
        let delta = swipe_step(d);
        if delta != 0 {
            log::info!("[chat] image viewer swiped");
            step(s, delta);
        }
    })
}

/// What the viewer's controls do.
pub struct Actions<S> {
    pub close: Rc<dyn Fn(&mut S)>,
    /// Pages by -1 or +1.
    pub step: Rc<dyn Fn(&mut S, isize)>,
    /// Saves the image shown.
    pub download: Rc<dyn Fn(&mut S, &mut rune::Tx)>,
}

impl<S> Clone for Actions<S> {
    fn clone(&self) -> Self {
        Actions { close: self.close.clone(), step: self.step.clone(), download: self.download.clone() }
    }
}

/// A round 44 point control in the viewer's light ink (`TOOLBAR_BUTTON_CLASS`).
fn round(t: &Tokens, key: &str, glyph: &'static rune::Icon, label: String) -> El {
    let ink = t.colors.primary_foreground;
    el().key(key.to_owned())
        .role("button")
        .label(label)
        .size(44.0, 44.0)
        .radius(22.0)
        .center()
        .hover(ink.alpha(0.1))
        .cursor(rune::Cursor::Pointer)
        .focusable(true)
        // `focus-visible:ring-2 ring-primary-foreground/40`.
        .focus_ring(2.0, 0.0, ink.alpha(0.4))
        .child(icon(glyph, 20.0).color(ink.alpha(0.9)).a11y_hidden())
}

/// Previous or Next on the image's side (`NAV_BUTTON_CLASS`): a tinted round button,
/// invisible and inert at the end of the set.
fn nav<S: 'static>(t: &Tokens, next: bool, enabled: bool, actions: &Actions<S>) -> El {
    let (key, glyph, label) = if next { ("image-lightbox-next", &i::CHEVRON_RIGHT, "Next image") } else { ("image-lightbox-prev", &i::CHEVRON_LEFT, "Previous image") };
    let ink = t.colors.primary_foreground;
    // At the end of the set React's button is `opacity-0 pointer-events-none`: nothing to
    // see, press, focus or announce, so nothing is drawn there.
    let button = if enabled {
        let step = actions.step.clone();
        round(t, key, glyph, label.to_owned()).fill(ink.alpha(0.1)).hover(ink.alpha(0.2)).backdrop_blur(8.0).on_press(move |s: &mut S| step(s, if next { 1 } else { -1 }))
    } else {
        el().size(44.0, 44.0).a11y_hidden()
    };
    let side = if next { (None, Some(16.0)) } else { (Some(16.0), None) };
    col().pin(side.0, Some(0.0), side.1, Some(0.0)).justify_center().child(button)
}

/// Pushes the viewer for `lightbox` into `layer`. `picture` is the current image's, once the
/// app has it; until then the middle stays empty.
pub fn view<S: 'static>(t: &'static Tokens, lightbox: &Lightbox, picture: Option<Image>, actions: Actions<S>, layer: &mut Vec<El>) {
    let c = &t.colors;
    let ink = c.primary_foreground;
    let current = lightbox.current();
    let alt = if current.name.is_empty() { "Image".to_owned() } else { current.name.clone() };
    let close = actions.close.clone();
    let shut = Close::new(move |s: &mut S| close(s));
    let download = actions.download.clone();
    let top = row()
        .w_full()
        .px(8.0)
        .pt(8.0)
        .justify_between()
        .items_center()
        .child(shut.press(round(t, "image-lightbox-close", &i::X, "Close image".to_owned())))
        .child(round(t, "image-lightbox-download", &i::DOWNLOAD, format!("Download {}", media_file_name(current))).on_press_tx(move |s: &mut S, tx: &mut rune::Tx| download(s, tx)));
    let backdrop_close = actions.close.clone();
    // A press on the slide beside the image closes the viewer, as React's slide `onClick` does.
    let mut slide = swipeable(el().key("image-lightbox-slide").absolute(0.0, 0.0).w_full().h_full().on_press(move |s: &mut S| backdrop_close(s)).a11y_hidden(), &actions.step);
    slide = slide.role("presentation");
    let mut middle = el().key("image-lightbox-stage").w_full().grow(1.0).min_h(0.0).child(slide);
    if let Some(picture) = picture.filter(|p| p.is_ready() && p.error().is_none()) {
        let [w, h] = picture.size().unwrap_or([1, 1]);
        // `max-h-full max-w-full object-contain`: its own size, shrunk to fit the stage.
        let image = el()
            .key(format!("image-lightbox-image-{}", lightbox.index()))
            .role("image")
            .label(alt.clone())
            .max_w(w as f32)
            .max_h(h as f32)
            // The fitted rectangle itself, so a press in the bands beside it reaches the slide.
            .aspect_fit(w.max(1) as f32 / h.max(1) as f32)
            .pixels_fit(picture.pixels(), SurfaceFit::Fill)
            .on_press(|_: &mut S| {});
        let image = swipeable(image, &actions.step);
        middle = middle.child(col().absolute(0.0, 0.0).w_full().h_full().px(16.0).items_center().justify_center().child(image.role("image")));
    }
    // Below 640 points the phone pages by swipe alone; the width is the dialog's last layout,
    // hidden until it has one (React's mobile-first `hidden sm:flex`).
    let wide = rune::memo::layout_with(&format!("{LIGHTBOX}-dialog"), |r| r[2] >= NAV_MIN_WIDTH).unwrap_or(false);
    if lightbox.images.len() > 1 && wide {
        middle = middle.child(nav(t, false, lightbox.has_prev(), &actions)).child(nav(t, true, lightbox.has_next(), &actions));
    }
    let counter = lightbox.counter().unwrap_or_default();
    let foot = row()
        .w_full()
        .h(64.0)
        .justify_center()
        .items_center()
        .child(text(counter).font(sans(14.0, 400.0, 20.0)).color(ink.alpha(0.9)).live_region(rune::LiveRegion::Polite));
    let step = actions.step.clone();
    let body = col()
        .key(format!("{LIGHTBOX}-dialog"))
        .role("dialog")
        .label(alt)
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(c.overlay)
        .on_key(move |s: &mut S, key: &rune::KeyEvent, _tx: &mut rune::Tx| match key.key {
            _ if key.mods != rune::Mods::default() => false,
            Key::Right => {
                step(s, 1);
                true
            }
            Key::Left => {
                step(s, -1);
                true
            }
            _ => false,
        })
        .child(top)
        .child(middle)
        .child(foot);
    layer.push(shut.surface(body));
}

#[cfg(test)]
#[path = "lightbox_tests.rs"]
mod tests;
