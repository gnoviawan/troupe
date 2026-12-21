//! The full-window image viewer, laid out as OpenCode's image preview: the picture fitted in the
//! middle over a translucent wash, and one floating pill at the bottom with paging
//! (`‹ 1 / 3 ›`, two or more images), zoom (`− 68% +`, the percentage alone on a phone),
//! Download and Close.
//!
//! The reader zooms from fit to 800% of the picture's pixels with the pill, the keys, a
//! double-click, Ctrl or Cmd + wheel and a pinch, and drags or scrolls a zoomed picture around
//! (`model::image_zoom`). At fit a sideways swipe pages. A press beside the picture closes the
//! viewer, and Escape steps back to fit before it closes.

use std::rc::Rc;

use model::chat_media::{Lightbox, media_file_name};
use rune::{Cursor, Drag, El, Image, Key, KeyEvent, Mods, Phase, SurfaceFit, col, el, row, text};
use theme::Tokens;
use theme::icons as i;

use crate::base::{Button, ButtonSize, ButtonVariant};
use crate::overlay::Close;
use crate::paint::shadows;
use crate::type_::sans;

/// The overlay key the viewer opens under.
pub const LIGHTBOX: &str = "image-lightbox";

/// How far the stage sits from the window's top and bottom (`inset: 44px`), and from its
/// sides (`clamp(8px, 3vw, 36px)`: the phone's 8, the desktop's 36).
const INSET_Y: f32 = 44.0;
/// A phone's pill is 48 points tall with its 44 point buttons, so the stage stops higher.
const PHONE_INSET_BOTTOM: f32 = 64.0;
/// The pill's gap from the window's bottom edge.
const PILL_BOTTOM: f32 = 12.0;
/// How far the arrows move a zoomed picture.
const ARROW_PAN: f32 = 48.0;
/// How far a swipe at fit carries the picture before it pages.
const SWIPE_PAGE: f32 = 60.0;
/// The most a press may travel and still count as a click.
const CLICK_SLOP: f32 = 4.0;
/// The soft edge a zoomed picture fades out over (`mask-image ... 12px`).
const EDGE_FADE: f32 = 12.0;

/// A zoom the app's own shortcuts ask for (`zoomIn`, `zoomOut`, `zoomReset`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZoomKey {
    In,
    Out,
    Fit,
}

/// The app's zoom shortcut a key is bound to, if any.
pub type OnZoomKey<S> = Rc<dyn Fn(&S, &KeyEvent) -> Option<ZoomKey>>;

/// What the viewer's controls do.
pub struct Actions<S> {
    pub close: Rc<dyn Fn(&mut S)>,
    /// The open viewer in the app's state.
    pub lens: fn(&mut S) -> Option<&mut Lightbox>,
    /// The app's zoom shortcut a key is bound to, if any (they zoom the picture while the
    /// viewer is open, not the whole UI).
    pub zoom_key: OnZoomKey<S>,
    /// Saves the image shown.
    pub download: Rc<dyn Fn(&mut S, &mut rune::Tx)>,
}

impl<S> Clone for Actions<S> {
    fn clone(&self) -> Self {
        Actions { close: self.close.clone(), lens: self.lens, zoom_key: self.zoom_key.clone(), download: self.download.clone() }
    }
}

/// The viewer's keys, OpenCode's: the zoom shortcuts (or Cmd/Ctrl and a bare `+`, `-`, `0`)
/// zoom; Escape goes back to fit before it lets the viewer close; the arrows page at fit and
/// move a zoomed picture. True when the key was the viewer's.
pub fn key(viewer: &mut Lightbox, key: &KeyEvent, shortcut: Option<ZoomKey>) -> bool {
    let zoom = &mut viewer.zoom;
    let typed = match &key.key {
        Key::Command(c) => Some(*c),
        Key::Text(t) if !key.mods.ctrl && !key.mods.cmd && !key.mods.alt && !key.mods.logo => {
            let mut chars = t.chars();
            chars.next().filter(|_| chars.next().is_none())
        }
        _ => None,
    };
    let asked = shortcut.or(match typed {
        Some('+' | '=') => Some(ZoomKey::In),
        Some('-' | '_') => Some(ZoomKey::Out),
        Some('0') => Some(ZoomKey::Fit),
        _ => None,
    });
    if let Some(asked) = asked {
        match asked {
            ZoomKey::In => zoom.step(true),
            ZoomKey::Out => zoom.step(false),
            ZoomKey::Fit => zoom.fit(),
        }
        return true;
    }
    if key.mods != Mods::default() {
        return false;
    }
    let zoomed = zoom.is_zoomed();
    match key.key {
        Key::Escape if zoomed => zoom.fit(),
        Key::Left if zoomed => {
            zoom.pan_by(ARROW_PAN, 0.0);
        }
        Key::Right if zoomed => {
            zoom.pan_by(-ARROW_PAN, 0.0);
        }
        Key::Up if zoomed => {
            zoom.pan_by(0.0, ARROW_PAN);
        }
        Key::Down if zoomed => {
            zoom.pan_by(0.0, -ARROW_PAN);
        }
        Key::Left => {
            viewer.step(-1);
        }
        Key::Right => {
            viewer.step(1);
        }
        _ => return false,
    }
    true
}

/// A point in the stage's own layout points, measured from its centre.
fn centred(viewer: &Lightbox, x: f32, y: f32) -> [f32; 2] {
    let [w, h] = viewer.zoom.stage();
    [x - w / 2.0, y - h / 2.0]
}

/// One gesture on the stage: a drag moves a zoomed picture or swipes at fit, a click beside the
/// picture closes, a double-click on it zooms in or back.
fn drag<S>(s: &mut S, d: &mut Drag, tx: &mut rune::Tx, actions: &Actions<S>) {
    let Some(viewer) = (actions.lens)(s) else { return };
    let travel = [d.x - d.start_x, d.y - d.start_y];
    match d.phase {
        Phase::Down => {
            d.set_data_xy(viewer.zoom.pan());
            viewer.grabbing = viewer.zoom.is_zoomed();
        }
        Phase::Move if viewer.zoom.is_zoomed() => {
            let start = d.data_xy();
            viewer.zoom.set_pan([start[0] + travel[0], start[1] + travel[1]]);
        }
        Phase::Move => {
            // A sideways swipe carries the picture with the finger; a press stays a press.
            // A move that turns mostly vertical lets go of the swipe, so the release stays put.
            viewer.swipe = if viewer.images.len() > 1 && travel[0].abs() > travel[1].abs() && travel[0].abs() > CLICK_SLOP { travel[0] } else { 0.0 };
        }
        Phase::Up => {
            viewer.grabbing = false;
            if d.cancelled() {
                viewer.swipe = 0.0;
                viewer.zoom.set_pan(d.data_xy());
                return;
            }
            viewer.swipe = 0.0;
            tx.animated();
            // Where the pointer lifts decides, not the last move: a release back near the start,
            // or mostly vertical, stays on this picture.
            let swiped = !viewer.zoom.is_zoomed() && viewer.images.len() > 1 && travel[0].abs() > travel[1].abs() && travel[0].abs() >= SWIPE_PAGE;
            if swiped {
                viewer.step(if travel[0] < 0.0 { 1 } else { -1 });
                return;
            }
            if travel[0].abs() > CLICK_SLOP || travel[1].abs() > CLICK_SLOP {
                return;
            }
            let at = centred(viewer, d.x, d.y);
            let on_picture = viewer.zoom.contains(at);
            if d.clicks >= 2 && on_picture {
                viewer.zoom.toggle_at(at);
            } else if d.clicks == 1 && !on_picture {
                (actions.close)(s);
            }
        }
    }
}

/// The stage: the picture, fitted, zoomed and moved, over the part of the window the pill
/// leaves. It hears every gesture, so a press reaches it wherever it lands.
fn stage<S: 'static>(viewer: &Lightbox, picture: Option<Image>, alt: &str, phone: bool, actions: &Actions<S>) -> El {
    let zoom = &viewer.zoom;
    let ready = picture.filter(|p| p.is_ready() && p.error().is_none());
    let natural = ready.as_ref().and_then(Image::size).map(|[w, h]| [w.max(1) as f32, h.max(1) as f32]);
    let lens = actions.lens;
    let side = if phone { 8.0 } else { 36.0 };
    let bottom = if phone { PHONE_INSET_BOTTOM } else { INSET_Y };
    let zoomed = zoom.is_zoomed();
    let cursor = match (zoomed, viewer.grabbing) {
        (true, true) => Cursor::Grabbing,
        (true, false) => Cursor::Grab,
        _ => Cursor::Default,
    };
    let (drag_actions, wheel_lens, pinch_lens, tap_lens) = (actions.clone(), lens, lens, lens);
    // A new picture, or one that has just decoded, is a new stage: it measures itself again.
    let mut area = el()
        .key(format!("image-lightbox-stage-{}-{}", viewer.index(), natural.is_some()))
        .pin(Some(side), Some(INSET_Y), Some(side), Some(bottom))
        .cursor(cursor)
        .click_slop(CLICK_SLOP)
        .touch_drags_at_once()
        .on_layout(move |s: &mut S, r: [f32; 4]| {
            if let Some(viewer) = lens(s) {
                viewer.zoom.set_stage(r[2], r[3]);
                if let Some([w, h]) = natural {
                    viewer.zoom.set_natural(w, h);
                }
            }
        })
        .on_drag(move |s: &mut S, d: &mut Drag, tx: &mut rune::Tx| drag(s, d, tx, &drag_actions))
        .on_wheel(move |s: &mut S, e: rune::WheelEvent, tx: &mut rune::Tx| {
            // Ctrl + wheel reaches `on_magnify` as a pinch. Rune leaves Cmd + wheel a wheel, so it
            // zooms here about the pointer (`exp(-deltaY / 100)`, a turn away zooming in). A
            // plain wheel moves a zoomed picture and is the viewer's either way, so the chat
            // under it stays put.
            if e.mods.ctrl {
                return false;
            }
            if let Some(viewer) = wheel_lens(s) {
                if e.mods.cmd {
                    let at = centred(viewer, e.x, e.y);
                    viewer.zoom.zoom_by(at, (e.dy.clamp(-30.0, 30.0) / 100.0).exp());
                } else {
                    viewer.zoom.pan_by(e.dx, e.dy);
                }
            }
            tx.instant();
            true
        })
        .on_magnify(move |s: &mut S, e: rune::MagnifyEvent, tx: &mut rune::Tx| {
            let Some(viewer) = pinch_lens(s) else { return false };
            let at = centred(viewer, e.x, e.y);
            viewer.zoom.zoom_by(at, (1.0 + e.delta).max(0.01));
            tx.instant();
            true
        })
        .on_smart_magnify(move |s: &mut S, x: f32, y: f32, tx: &mut rune::Tx| {
            let Some(viewer) = tap_lens(s) else { return false };
            let at = centred(viewer, x, y);
            viewer.zoom.toggle_at(at);
            tx.animated();
            true
        });
    if zoomed {
        let [w, h] = zoom.stage();
        area = area.clip_soft(0.0).mask_fade_x(EDGE_FADE / w.max(1.0), EDGE_FADE / w.max(1.0)).mask_fade_y(EDGE_FADE / h.max(1.0), EDGE_FADE / h.max(1.0));
    }
    let Some(picture) = ready else { return area };
    let [w, h] = natural.unwrap_or([1.0, 1.0]);
    let mut image = el().key(format!("image-lightbox-image-{}", viewer.index())).role("image").label(alt.to_owned()).radius(6.0).pixels_fit(picture.pixels(), SurfaceFit::Fill);
    image = if zoom.measured() {
        let [fw, fh] = zoom.fitted();
        let [px, py] = zoom.pan();
        image.size(fw, fh).scale(zoom.scale()).offset(px + viewer.swipe, py)
    } else {
        // Before the stage has measured itself: its own size, shrunk to fit.
        image.max_w(w).max_h(h).aspect_fit(w / h)
    };
    area.child(col().absolute(0.0, 0.0).w_full().h_full().items_center().justify_center().child(image))
}

/// One icon button in the pill: ghost, 32 points (44 on a phone).
fn pill_button<S: 'static>(t: &Tokens, key: &str, glyph: &'static rune::Icon, label: String, enabled: bool, phone: bool, f: impl Fn(&mut S, &mut rune::Tx) + 'static) -> El {
    let b = Button::icon_only(glyph, label, ButtonSize::IconSm).variant(ButtonVariant::Ghost).disabled(!enabled).build(t).key(key.to_owned());
    let b = if phone { b.size(44.0, 44.0) } else { b };
    b.on_press(move |s: &mut S, tx: &mut rune::Tx| {
        if enabled {
            f(s, tx);
        }
    })
}

fn divider(t: &Tokens, key: &str) -> El {
    el().key(key.to_owned()).w(1.0).h(16.0).mx(2.0).fill(t.colors.border).a11y_hidden()
}

/// The floating pill: `‹ 1 / 3 ›` (two or more images), `− 68% +`, Download and Close.
fn pill<S: 'static>(t: &'static Tokens, viewer: &Lightbox, phone: bool, shut: &Close, actions: &Actions<S>) -> El {
    let c = &t.colors;
    let lens = actions.lens;
    let zoom = &viewer.zoom;
    let figures = |size: f32| sans(size, 500.0, 16.0).features("'tnum' 1");
    let mut bar = row().key("image-lightbox-controls").role("toolbar").label("Image controls").items_center().gap(2.0).padding(2.0);
    if let (Some(position), Some(counter)) = (viewer.position(), viewer.counter()) {
        bar = bar
            .child(pill_button(t, "image-lightbox-prev", &i::CHEVRON_LEFT, "Previous image".into(), viewer.has_prev(), phone, move |s: &mut S, _tx| {
                if let Some(v) = lens(s) {
                    v.step(-1);
                }
            }))
            .child(text(position).key("image-lightbox-position").font(figures(13.0)).color(c.muted_foreground).px(4.0).label(counter).live_region(rune::LiveRegion::Polite))
            .child(pill_button(t, "image-lightbox-next", &i::CHEVRON_RIGHT, "Next image".into(), viewer.has_next(), phone, move |s: &mut S, _tx| {
                if let Some(v) = lens(s) {
                    v.step(1);
                }
            }))
            .child(divider(t, "image-lightbox-divider-paging"));
    }
    let measured = zoom.measured();
    let level = Button::new(if measured { zoom.label() } else { "—".to_owned() })
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Sm)
        .ink(c.muted_foreground)
        .build(t)
        .key("image-lightbox-fit")
        .label("Zoom to fit")
        .h(if phone { 44.0 } else { 32.0 })
        .min_w(52.0)
        .px(6.0)
        .on_press(move |s: &mut S| {
            if let Some(v) = lens(s) {
                v.zoom.fit();
            }
        });
    let download = actions.download.clone();
    let close = shut.press(pill_button(t, "image-lightbox-close", &i::X, "Close image".into(), true, phone, |_: &mut S, _tx| {}).autofocus());
    let file = media_file_name(viewer.current());
    // A phone zooms with a pinch and a double-tap: its 44 point buttons leave no room for − and
    // + in a 390 point window, so the percentage stays, and a tap on it still fits.
    if phone {
        bar = bar.child(level);
    } else {
        bar = bar
            .child(pill_button(t, "image-lightbox-zoom-out", &i::MINUS, "Zoom out".into(), zoom.can_zoom_out(), phone, move |s: &mut S, _tx| {
                if let Some(v) = lens(s) {
                    v.zoom.step(false);
                }
            }))
            .child(level)
            .child(pill_button(t, "image-lightbox-zoom-in", &i::PLUS, "Zoom in".into(), zoom.can_zoom_in(), phone, move |s: &mut S, _tx| {
                if let Some(v) = lens(s) {
                    v.zoom.step(true);
                }
            }));
    }
    bar = bar
        .child(divider(t, "image-lightbox-divider-actions"))
        .child(pill_button(t, "image-lightbox-download", &i::DOWNLOAD, format!("Download {file}"), true, phone, move |s: &mut S, tx| download(s, tx)))
        .child(close);
    let bar = shadows(bar.radius(8.0).fill(c.popover).border(1.0, c.border), &t.shadows.elevation_md);
    row().pin(Some(0.0), None, Some(0.0), Some(PILL_BOTTOM)).justify_center().child(bar)
}

/// Pushes the viewer for `lightbox` into `layer`. `picture` is the current image's, once the
/// app has it; until then the middle stays empty.
pub fn view<S: 'static>(t: &'static Tokens, lightbox: &Lightbox, picture: Option<Image>, phone: bool, actions: Actions<S>, layer: &mut Vec<El>) {
    let current = lightbox.current();
    let alt = if current.name.is_empty() { "Image".to_owned() } else { current.name.clone() };
    let close = actions.close.clone();
    let shut = Close::new(move |s: &mut S| close(s));
    let (lens, zoom_key) = (actions.lens, actions.zoom_key.clone());
    let body = el()
        .key(format!("{LIGHTBOX}-dialog"))
        .role("dialog")
        .label(alt.clone())
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        // `bg-overlay/80`: the chat stays faintly in view behind the picture.
        .fill(t.colors.overlay.alpha(0.8))
        // The margins around the stage are beside the picture too: a press there closes.
        .on_background_press({
            let close = actions.close.clone();
            move |s: &mut S| close(s)
        })
        // The keys reach the viewer wherever focus is inside it, and before the modal's Escape.
        .key_layer(move |s: &mut S, k: &KeyEvent, _tx: &mut rune::Tx| {
            let shortcut = zoom_key(s, k);
            lens(s).is_some_and(|viewer| key(viewer, k, shortcut))
        })
        .child(stage(lightbox, picture, &alt, phone, &actions))
        .child(pill(t, lightbox, phone, &shut, &actions));
    layer.push(shut.surface(body));
}

#[cfg(test)]
#[path = "lightbox_tests.rs"]
mod tests;
