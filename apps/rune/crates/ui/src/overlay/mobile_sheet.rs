//! The phone bottom sheet (`components/ui/mobile-sheet.tsx`): a `bg-popover` sheet up to 85 %
//! of the window, a 36 × 5 grab handle that closes it (inside a 68 × 44 press area a finger and
//! the keyboard reach), a 44 px header with Back above the root view, and stacked sub-views. It
//! slides up by its own height on `--ease-drawer` (`OverlayMotion::Sheet`). Each sub-view is one more key on [`Overlays`](super::Overlays)
//! above the sheet's own, so Escape, Back and system back pop one level at a time.
//!
//! Dragging the handle or the header moves the sheet with the finger (a fifth of it upward, past
//! the top) and fades the scrim; letting go past min(64 px, 15 % of the sheet), or with a
//! downward flick, closes it; otherwise it springs back. The sheet's travel lives in the app's
//! state as a [`SheetDrag`].

use rune::{Drag, Edge, El, Phase, Tx, col, icon, row, text};
use theme::Tokens;

use crate::ThinBar as _;
use super::{Close, OverlayMotion, animate, scrim_animated};
use crate::paint::shadows;
use crate::type_::sans;

thread_local! {
    static SAFE_BOTTOM: std::cell::Cell<f32> = const { std::cell::Cell::new(0.0) };
}

/// The window's bottom safe-area inset, set by the app at the top of each build (`cx.safe_area()[2]`)
/// so every sheet clears the home indicator without its caller holding a `Cx`.
pub fn sync_safe_area_bottom(inset: f32) {
    SAFE_BOTTOM.with(|c| c.set(inset.max(0.0)));
}

/// That inset, for what else stands at the window's bottom edge.
#[must_use]
pub fn safe_area_bottom() -> f32 {
    SAFE_BOTTOM.with(std::cell::Cell::get)
}

thread_local! {
    static KEYBOARD: std::cell::Cell<f32> = const { std::cell::Cell::new(0.0) };
}

/// How much of the window's bottom an on-screen keyboard covers, set by the app at the top of each
/// build. A sheet then stands on the keyboard, and gets no taller than the window above it.
pub fn sync_keyboard(inset: f32) {
    KEYBOARD.with(|c| c.set(inset.max(0.0)));
}

/// What a sheet leaves free above itself while it stands on a keyboard.
const ABOVE_KEYBOARD_GAP: f32 = 12.0;

/// Pointer travel before a press becomes a drag, so a tap on Back or the handle stays a tap.
pub const DRAG_SLOP: f32 = 4.0;
/// A release this fast downward closes the sheet by itself (0.11 px/ms).
pub const DISMISS_VELOCITY: f32 = 110.0;
/// A move sample older than this at release is a hold, not a flick.
pub const STALE_VELOCITY: f64 = 0.1;
/// An upward pull past the top follows a fifth of the finger.
pub const RUBBER_BAND: f32 = 0.2;
/// The grab handle's pill and the press area around it.
pub const HANDLE: (f32, f32) = (36.0, 5.0);
pub const HANDLE_HIT: (f32, f32) = (68.0, crate::pointer::TOUCH_TARGET);
/// The rounded band around the pill that draws the handle's pressed wash and focus ring.
pub const HANDLE_WASH: (f32, f32) = (52.0, 20.0);
/// The handle row at the sheet's top, the pill centred in it.
const HANDLE_ROW_H: f32 = 28.0;
/// The body's bottom padding above the home indicator's safe area.
const BODY_PAD_BOTTOM: f32 = 12.0;

/// Where a drag on the sheet is: its offset from home and the finger's last speed.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SheetDrag {
    /// Points below home (negative: pulled up, rubber-banded).
    pub y: f32,
    dragging: bool,
    last_dy: f32,
    last_t: f64,
    /// Downward speed in points per second.
    velocity: f32,
}

/// What a drag step asks the app to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SheetRelease {
    /// Keep tracking (a move), or nothing happened (a tap).
    None,
    /// The sheet springs back home.
    Settle,
    /// The sheet closes.
    Close,
}

impl SheetDrag {
    /// Feeds one phase of the gesture at clock time `now` (seconds); `height` is the sheet's.
    pub fn step(&mut self, phase: Phase, dy: f32, now: f64, height: f32, cancelled: bool) -> SheetRelease {
        match phase {
            Phase::Down => {
                *self = SheetDrag { last_t: now, ..SheetDrag::default() };
                SheetRelease::None
            }
            Phase::Move => {
                if !self.dragging && dy.abs() < DRAG_SLOP {
                    return SheetRelease::None;
                }
                self.dragging = true;
                let dt = (now - self.last_t).max(0.001) as f32;
                self.velocity = (dy - self.last_dy) / dt;
                self.last_dy = dy;
                self.last_t = now;
                self.y = if dy >= 0.0 { dy } else { dy * RUBBER_BAND };
                SheetRelease::None
            }
            Phase::Up => {
                let was = std::mem::take(self);
                if !was.dragging {
                    return SheetRelease::None;
                }
                let velocity = if now - was.last_t > STALE_VELOCITY { 0.0 } else { was.velocity };
                let threshold = 64.0_f32.min(height * 0.15);
                let close = !cancelled && (was.y > threshold || (velocity > DISMISS_VELOCITY && was.y > 0.0));
                if close { SheetRelease::Close } else { SheetRelease::Settle }
            }
        }
    }
}

/// `MobileSheet::new("model", "Model").depth(n).child(rows).open(..).drag(s.drag)
/// .on_drag(..).on_back(..).on_close(..).build(t, (w, h), &mut layer)`. The sheet is keyed
/// `{key}-sheet`. `title` is the top view's.
pub struct MobileSheet {
    key: String,
    title: String,
    depth: usize,
    body: Vec<El>,
    open: bool,
    drag: SheetDrag,
    /// A sheet with a definite height (`h-[calc(90dvh - …)]`), as the Git sheet is; else the
    /// sheet is at most 85 % of the window and as tall as its content.
    fixed_height: Option<f32>,
    /// The body does not scroll: its child fills the sheet's height and scrolls itself.
    fill_body: bool,
    /// The window's bottom safe-area inset (`env(safe-area-inset-bottom)`).
    safe_bottom: f32,
    close: Option<Close>,
    back: Option<Box<dyn Fn(El) -> El>>,
    corner: bool,
    on_drag: Option<Box<dyn FnOnce(El, f32) -> El>>,
}

impl MobileSheet {
    pub fn new(key: impl Into<String>, title: impl Into<String>) -> MobileSheet {
        MobileSheet {
            key: key.into(),
            title: title.into(),
            depth: 0,
            body: Vec::new(),
            open: false,
            drag: SheetDrag::default(),
            fixed_height: None,
            fill_body: false,
            safe_bottom: safe_area_bottom(),
            close: None,
            back: None,
            corner: false,
            on_drag: None,
        }
    }
    /// How many sub-views are pushed above the root (Back shows above 0).
    pub fn depth(mut self, d: usize) -> Self {
        self.depth = d;
        self
    }
    pub fn child(mut self, e: El) -> Self {
        self.body.push(e);
        self
    }
    pub fn open(mut self, o: bool) -> Self {
        self.open = o;
        self
    }
    /// A definite sheet height in points, beyond the default 85 % of the window (React's Git
    /// sheet uses 90dvh so its footer stays on screen).
    pub fn height(mut self, h: f32) -> Self {
        self.fixed_height = Some(h);
        self
    }
    /// The body takes the sheet's remaining height instead of scrolling: its one child owns
    /// the scrolling (the Git panel's file list) and keeps its footer at the sheet's bottom.
    /// Without [`MobileSheet::height`] the sheet is as tall as that child, up to 85 % of the window.
    pub fn fill(mut self) -> Self {
        self.fill_body = true;
        self
    }
    /// The window's bottom safe-area inset (`cx.safe_area()[2]`), overriding the value synced by
    /// [`sync_safe_area_bottom`]: the body's bottom padding is
    /// at least this, so its last row clears the home indicator.
    pub fn safe_area_bottom(mut self, inset: f32) -> Self {
        self.safe_bottom = inset.max(0.0);
        self
    }
    /// The drag in progress, from the app's state.
    pub fn drag(mut self, d: SheetDrag) -> Self {
        self.drag = d;
        self
    }
    /// Escape, the scrim and the handle: pops the top view (or closes the sheet at the root).
    pub fn on_close<S: 'static>(mut self, f: impl Fn(&mut S) + Clone + 'static) -> Self {
        self.close = Some(Close::new(f));
        self
    }
    /// The header's Back button.
    pub fn on_back<S: 'static>(mut self, f: impl Fn(&mut S) + Clone + 'static) -> Self {
        self.back = Some(Box::new(move |e: El| e.on_press(f.clone())));
        self
    }
    /// The app's drag state and what to do on release: `get` reads the [`SheetDrag`] out of the
    /// state, `close` closes the whole sheet.
    pub fn on_drag<S: 'static>(mut self, get: fn(&mut S) -> &mut SheetDrag, close: impl Fn(&mut S) + 'static) -> Self {
        self.on_drag = Some(Box::new(move |e: El, height: f32| {
            e.on_drag(move |s: &mut S, d: &mut Drag, tx: &mut Tx| {
                let now = tx.clock();
                match get(s).step(d.phase, d.dy, now, height, d.cancelled()) {
                    SheetRelease::Close => close(s),
                    SheetRelease::Settle => tx.animated(),
                    SheetRelease::None => {}
                }
            })
        }));
        self
    }

    /// An ✕ at the right of the header, for a sheet whose buttons have no Cancel.
    pub fn close_button(mut self) -> Self {
        self.corner = true;
        self
    }

    /// `window` is the window's size in points: the sheet is at most 85 % of its height.
    pub fn build(self, t: &Tokens, window: (f32, f32), layer: &mut Vec<El>) {
        let (Some(close), true) = (self.close, self.open) else { return };
        let c = &t.colors;
        let keyboard = KEYBOARD.with(std::cell::Cell::get);
        let max_h = self.fixed_height.unwrap_or(window.1 * 0.85);
        let max_h = if keyboard > 0.0 { max_h.min((window.1 - keyboard - ABOVE_KEYBOARD_GAP).max(0.0)) } else { max_h };
        // The pill is 36 × 5, centred in the 28 pt handle row. The button around it is 68 × 44,
        // focusable, from the sheet's top edge down (never over the scrim above it), keeping the
        // row's 28 pt footprint. Its focus ring and pressed wash draw on the 52 × 20 rounded
        // band around the pill, not on the invisible box. Rune paints a press wash only on the
        // element that takes the press, so the band takes presses on itself too. The pill is the
        // sheet's one visible way out: `field-border` keeps 3:1 on `popover` in every theme.
        let pill = crate::paint::shadows(
            row().key("handle-pill").w(HANDLE.0).h(HANDLE.1).radius(crate::paint::PILL).fill(c.field_border).a11y_hidden(),
            &t.shadows.shadow_control,
        );
        let band = row()
            .key("handle-wash")
            .w(HANDLE_WASH.0)
            .h(HANDLE_WASH.1)
            .radius(HANDLE_WASH.1 / 2.0)
            .center()
            .a11y_hidden()
            .focus_ring_for("handle", 2.0, 0.0, c.focus_ring)
            .press(c.foreground.alpha(0.1))
            .child(pill);
        let band = close.press(band).focusable(false);
        let handle = row()
            .key("handle")
            .role("button")
            .label("Close")
            .w(HANDLE_HIT.0)
            .h(HANDLE_HIT.1)
            .mb(HANDLE_ROW_H - HANDLE_HIT.1)
            .pt((HANDLE_ROW_H - HANDLE_WASH.1) / 2.0)
            .justify_center()
            .focusable(true)
            .no_focus_ring()
            .child(band);
        let handle = close.press(handle);
        let mut back = row().key("back-slot").w(44.0).h(44.0);
        if self.depth > 0 {
            let arrow = theme::icons::named("ArrowLeft").expect("bundled icon");
            let mut button = row()
                .key("back")
                .role("button")
                .label("Back")
                .size(44.0, 44.0)
                .radius(crate::paint::PILL)
                .center()
                .focusable(true)
                .focus_ring(2.0, 0.0, c.focus_ring)
                .press(c.foreground.alpha(0.1))
                .child(icon(arrow, 18.0).color(c.foreground).a11y_hidden());
            // A finger leaves no hover behind; only a mouse gets the wash.
            if !crate::pointer::coarse() {
                button = button.hover(c.foreground.alpha(0.06));
            }
            back = match &self.back {
                Some(f) => f(button),
                None => button,
            };
        }
        let corner = if self.corner {
            Some(close.press(super::close_button(t, "Close", 44.0)))
        } else {
            (self.depth > 0).then(|| row().w(44.0).h(44.0))
        };
        let header = col()
            .key("grab")
            .w_full()
            .child(row().key("handle-row").w_full().h(HANDLE_ROW_H).items_start().justify_center().child(handle))
            .child(
                row()
                    .key("header")
                    .w_full()
                    .h(44.0)
                    .px(8.0)
                    .items_center()
                    // A root view has no Back: its title gets the whole width (a pushed view, and
                    // one with an ✕, keep the two 44-point columns that centre the title between
                    // them).
                    .children((self.depth > 0 || self.corner).then_some(back))
                    .child(row().grow(1.0).shrink().justify_center().child(text(self.title.clone()).key("title").font(sans(16.0, 500.0, 24.0)).color(c.foreground).truncate()))
                    .children(corner),
            );
        let header = match self.on_drag {
            Some(f) => f(header, max_h),
            None => header,
        };
        let body = col()
            .key("body")
            .w_full()
            .shrink()
            .min_h(0.0)
            .items_stretch();
        // A filling body is not a scroll viewport: its child (a panel with its own list) takes
        // the sheet's remaining height, so its footer sits at the sheet's bottom.
        let safe_bottom = if keyboard > 0.0 { 0.0 } else { self.safe_bottom };
        let pad_bottom = BODY_PAD_BOTTOM.max(safe_bottom);
        let body = if self.fill_body {
            let body = body.pb(pad_bottom);
            // Growing starts from no height, so without a height of its own a pinned sheet would be
            // as tall as its title alone. That one takes its body's height, up to the most it gets.
            if self.fixed_height.is_some() { body.grow(1.0) } else { body }
        } else {
            body.px(12.0).pt(4.0).pb(pad_bottom).gap(8.0).scroll(rune::ScrollSpec { stick_bottom: false })
        };
        let body = body.children(self.body);
        let body = if self.fill_body { body } else { body.thin_bar(t) };
        let mut sheet = col()
            .key(format!("{}-sheet", self.key))
            .role("dialog")
            .label(self.title)
            // Pinned with no wrapper around it, so it slides out by its own height too.
            .pin(Some(0.0), None, Some(0.0), Some(keyboard))
            .max_h(max_h)
            .corners([14.0, 14.0, 0.0, 0.0])
            .fill(c.popover)
            .border_sides([0.5, 0.0, 0.0, 0.0], c.border)
            .offset(0.0, self.drag.y)
            .child(header)
            .child(body);
        if let Some(h) = self.fixed_height {
            sheet = sheet.h(h.min(max_h));
        }
        // The sheet's lift is the overlay elevation (`elevation-lg`), as every modal surface's.
        let slide = OverlayMotion::Sheet { edge: Edge::Bottom };
        let sheet = close.surface(animate(shadows(sheet, &t.shadows.elevation_lg), slide, t));
        let fade = 1.0 - (self.drag.y / max_h.max(1.0)).clamp(0.0, 1.0);
        layer.push(scrim_animated(t, format!("{}-scrim", self.key), c.overlay.alpha(0.8)).opacity(fade));
        layer.push(sheet);
    }
}

#[cfg(test)]
#[path = "mobile_sheet_tests.rs"]
mod tests;
