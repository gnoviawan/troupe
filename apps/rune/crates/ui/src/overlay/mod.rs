//! The overlay layer: Dialog, AlertDialog, ConfirmDialog, Sheet, Popover, HoverCard, Tooltip,
//! DropdownMenu, ContextMenu, Select, the Command palette and the Toast stack, drawn as the web
//! client draws `components/ui/` (metrics from `apps/rune/tools/dump-overlays.ts`).
//!
//! An overlay renders in two parts. Its trigger stays where the view puts it, and its surface
//! goes into a `layer` the view mounts above everything with [`root`]. A surface is anchored to
//! its trigger's key (it flips to the other side and stays 8 points inside the window when it
//! doesn't fit), or centred (dialogs), or pinned to an edge (sheets, toasts).
//!
//! Who does what:
//! - Rune's modal stack (`El::modal`) traps focus in the top surface, makes the rest inert,
//!   hands Escape and presses outside to the top surface only, and returns focus to where it
//!   was when the surface opened.
//! - [`corner`] hangs a surface at the window's corner and exempts it from the modal stack, so
//!   it takes presses above the top modal. Tab stays in the modal.
//! - [`Overlays`] is the app's back stack of open keys. A surface's close handler closes its
//!   own key, so Escape closes one surface at a time, top first.
//! - [`history`] maps that stack to the browser's history in the web build.
//!
//! ```ignore
//! let mut layer = Vec::new();
//! let trigger = Button::new("Rename").build(t).key("rename-trigger").on_press(|s: &mut S| s.overlays.open("rename"));
//! Dialog::new("rename", "Rename session").open(s.overlays.is_open("rename"))
//!     .on_close(|s: &mut S| { s.overlays.close("rename"); })
//!     .build(t, &mut layer);
//! ui::overlay::root(page.child(trigger), layer)
//! ```

pub mod command;
pub mod datetime;
pub mod dialog;
pub mod floating;
pub mod history;
pub mod menu;
pub mod mobile_sheet;
pub mod modal;
pub mod select;
pub mod sheet;
pub mod stack;
pub mod text_menu;
pub mod toast;

#[cfg(test)]
mod menu_tests;
#[cfg(test)]
mod shell_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
#[path = "reach_tests.rs"]
mod reach_tests;
#[cfg(test)]
#[path = "exit_tests.rs"]
mod exit_tests;

use crate::glass::Float as _;
use std::cell::Cell;
use std::rc::Rc;

use rune::{Align, Anim, Color, Curve, Edge, El, HelpLook, OverlayTarget, Side, Transition, Vec2, el};
use theme::Tokens;

pub use command::{Command, CommandItem};
pub use datetime::{DateTimeField, Minute};
pub use dialog::{ConfirmDialog, ConfirmVariant, Dialog, DialogKind};
pub use floating::{HoverCard, Placement, Popover, Tooltip, at_anchor, at_point};
pub use menu::{Menu, MenuEntry, MenuItem};
pub use mobile_sheet::{MobileSheet, SheetDrag, SheetRelease};
pub use modal::Modal;
pub use select::Select;
pub use sheet::{Sheet, SheetSide};
pub use stack::{HistorySentinels, HistoryStep, Overlays};
pub use text_menu::FieldMenu;
pub use toast::{Hold, Toast, ToastKind, Toasts};

use crate::paint::shadows;
use crate::type_::TEXT_XS;

/// Where a surface built deep inside a clipped pane mounts (`El::portal`): over the whole window's
/// content and under what [`root`]'s layer holds.
pub const PANELS: OverlayTarget = OverlayTarget::new("panels");

/// Mounts `layer` above `base`, in paint and hit order: what is pushed last draws on top.
pub fn root(base: El, layer: Vec<El>) -> El {
    // Of two open modals, Rune takes keys and presses for the one painted last. While paint order
    // and tree order agree it keeps no paint order and compares node slots instead, and a slot is
    // reused, so a menu could lose to the dialog under it. This point draws nothing: last in the
    // tree and first in paint, it makes Rune keep the order whenever the layer holds something.
    let point = el().key(CORNER_POINT).pin(None, None, Some(CORNER_INSET), Some(CORNER_INSET)).a11y_hidden();
    let point = if layer.is_empty() { point } else { point.paint_order(-1) };
    let panels = el().key("overlay-panels").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).overlay_target(PANELS);
    el().key("overlay-root").w_full().h_full().child(base.w_full().h_full()).child(panels).children(layer).child(point)
}

/// How far a [`corner`] surface sits from the window's right and bottom edges (`right-4 bottom-4`).
pub const CORNER_INSET: f32 = 16.0;

/// The key of the point [`corner`] surfaces hang from, which [`root`] puts at the window's corner.
const CORNER_POINT: &str = "overlay-corner-point";

/// Puts `e` at the window's bottom-right corner, [`CORNER_INSET`] in, over the rest of the layer
/// (push it last). Rune's modal stack makes everything outside the top modal inert, and `e` is
/// exempt: it takes presses while a modal is open, and the modal keeps focus, typing and Escape,
/// as React's `z-60` Computer Use corner host sits above its `z-50` dialogs. A press on a control
/// in `e` still focuses it unless the control has `preserve_focus_on_press` too.
pub fn corner(e: El) -> El {
    e.anchored(CORNER_POINT, Side::Top, Align::End, 0.0).modal_exempt(true).preserve_focus_on_press(true)
}

thread_local! {
    static MODAL_BUILT: Cell<bool> = const { Cell::new(false) };
}

/// [`El::modal`] for every modal surface the views build: it is noted for [`take_modal_built`],
/// as Rune has no query for an open modal.
pub fn modal<S: 'static>(e: El, click_outside: bool, dismiss: impl Fn(&mut S) + 'static) -> El {
    MODAL_BUILT.with(|m| m.set(true));
    e.modal(click_outside, dismiss)
}

/// [`modal`] as a method, for a surface built in one chain.
pub trait ModalSurface {
    fn modal_surface<S: 'static>(self, click_outside: bool, dismiss: impl Fn(&mut S) + 'static) -> El;
}

impl ModalSurface for El {
    fn modal_surface<S: 'static>(self, click_outside: bool, dismiss: impl Fn(&mut S) + 'static) -> El {
        modal(self, click_outside, dismiss)
    }
}

/// Whether a modal surface was built (with [`modal`]) since the last call; the call starts the
/// count again. The view calls it once before it builds, and again where it needs the answer.
pub fn take_modal_built() -> bool {
    MODAL_BUILT.with(|m| m.replace(false))
}

/// Whether the user typed in any of `edits` since the form filled them in: a new field starts at
/// the first revision, also with a text. For [`Dialog::keep_typed`].
pub fn typed<'a>(edits: impl IntoIterator<Item = &'a rune::TextEdit>) -> bool {
    let fresh = rune::TextEdit::new("").content_revision();
    edits.into_iter().any(|e| e.content_revision() != fresh)
}

/// The full-window wash under a modal (`bg-overlay/{alpha}`); presses on it reach the modal's
/// outside-press dismissal.
pub(crate) fn scrim(key: String, color: Color) -> El {
    el().key(key).absolute(0.0, 0.0).w_full().h_full().fill(color).a11y_hidden()
}

/// [`scrim`], fading in and out with the dialog it sits under ([`OverlayMotion::Scrim`]).
pub(crate) fn scrim_animated(t: &Tokens, key: String, color: Color) -> El {
    animate(scrim(key, color), OverlayMotion::Scrim, t)
}

/// How an overlay surface enters and leaves (`index.css`'s popper, dialog and sheet keyframes,
/// `motion.md`). Every kind answers reduced motion with a plain fade.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OverlayMotion {
    /// Menus, the Select listbox, popovers and hover cards: a fade and a `scale-medium` (0.97)
    /// grow from `anchor` (the corner nearest the trigger, unit coordinates), 250 ms on
    /// `--ease-smooth-out` in, a 150 ms fade out.
    Popper { anchor: Vec2 },
    /// A tooltip: a fade and `--tt-scale` over `--tt-in-dur` on `--ease-out`, out over
    /// `--tt-out-dur`. `warm` (another tooltip closed under 300 ms ago) fades without the scale.
    Tooltip { anchor: Vec2, warm: bool },
    /// Dialogs, alert dialogs, confirms, modals and the command dialog: a fade, `scale-large`
    /// (0.96) and an 8 px rise, 200 ms on `--ease-out` in, 140 ms out.
    Dialog,
    /// The wash under a modal: a fade on the dialog's curves.
    Scrim,
    /// A side sheet or the phone's bottom sheet: in from `edge` by its own size, 300 ms on
    /// `--ease-drawer`, out in 200 ms.
    Sheet { edge: Edge },
    /// A toast: an 8 px rise and a fade, `--duration-fast` in and `--duration-quick` out on
    /// `--ease-out`.
    Toast,
}

/// The transition and its enter and exit curves for `kind`. Under reduced motion every kind is
/// an opacity fade of `--duration-quick` both ways.
pub fn motion(kind: OverlayMotion, t: &Tokens) -> (Transition, Curve, Curve) {
    let n = &t.numbers;
    let e = &t.easings;
    let tween = crate::motion::tween;
    if crate::motion::reduced_motion() {
        let fade = tween(n.duration_quick, e.ease_out);
        return (Transition::opacity(), fade, fade);
    }
    match kind {
        OverlayMotion::Popper { anchor } => (
            Transition::scale_anchor(n.scale_medium, anchor),
            tween(n.duration_fast, e.ease_smooth_out),
            tween(n.duration_quick, e.ease_out),
        ),
        OverlayMotion::Tooltip { anchor, warm } => {
            let tx = if warm { Transition::opacity() } else { Transition::scale_anchor(n.tt_scale, anchor) };
            (tx, tween(n.tt_in_dur, e.ease_out), tween(n.tt_out_dur, e.ease_out))
        }
        OverlayMotion::Dialog => (
            Transition::scale(n.scale_large).combined(Transition::offset(0.0, 8.0)),
            tween(DIALOG_IN_MS, e.ease_out),
            tween(DIALOG_OUT_MS, e.ease_out),
        ),
        OverlayMotion::Scrim => (Transition::opacity(), tween(DIALOG_IN_MS, e.ease_out), tween(DIALOG_OUT_MS, e.ease_out)),
        OverlayMotion::Sheet { edge } => (
            Transition::move_edge(edge).fade_last(0.01),
            tween(SHEET_IN_MS, e.ease_drawer),
            tween(SHEET_OUT_MS, e.ease_drawer),
        ),
        OverlayMotion::Toast => (
            Transition::offset(0.0, 8.0).combined(Transition::opacity()),
            tween(n.duration_fast, e.ease_out),
            tween(n.duration_quick, e.ease_out),
        ),
    }
}

/// A dialog's entrance and exit (`motion.md`: 200 ms in, 140 ms out).
const DIALOG_IN_MS: f32 = 200.0;
const DIALOG_OUT_MS: f32 = 140.0;
/// A sheet's slide (`motion.md`: 300 ms in, 200 ms out on `--ease-drawer`).
const SHEET_IN_MS: f32 = 300.0;
const SHEET_OUT_MS: f32 = 200.0;

/// `e` entering and leaving as `kind` does ([`motion`]).
///
/// Put it on the outermost element the overlay pushes. Rune runs only that element's exit: what
/// is inside rides along, and an outer element with no motion leaves on Rune's default fade.
pub fn animate(e: El, kind: OverlayMotion, t: &Tokens) -> El {
    let (tx, enter, exit) = motion(kind, t);
    e.transition(tx).transition_motion(enter, exit)
}

/// `e`, an anchored popover, growing out of its trigger at `placement` ([`OverlayMotion::Popper`]).
pub fn grow(e: El, placement: Placement, t: &Tokens) -> El {
    animate(e, OverlayMotion::Popper { anchor: placement_anchor(placement) }, t)
}

/// The full-width layer that centres a dialog `top` points down the window. It is as tall as its
/// card, so the card scales about its own middle. It is never beside the window's caption buttons.
pub fn top_layer(key: &str, top: f32, card: El, t: &Tokens) -> El {
    let layer = rune::col().key(key).pin(Some(0.0), Some(top.max(crate::shell::caption_height())), Some(0.0), None).items_center().px(16.0).child(card);
    animate(layer, OverlayMotion::Dialog, t)
}

/// The wash under a [`top_layer`] dialog.
pub fn top_scrim(key: &str, t: &Tokens) -> El {
    scrim_animated(t, key.to_owned(), t.colors.overlay.alpha(0.4)).backdrop_blur(4.0)
}

/// The curve a stack's layout changes (a toast pile spreading) run on: 250 ms on
/// `--ease-smooth-out`, or at once under reduced motion.
pub(crate) fn layout_curve(t: &Tokens) -> Anim {
    if crate::motion::reduced_motion() {
        Anim::INSTANT
    } else {
        crate::motion::tween(t.numbers.duration_fast, t.easings.ease_smooth_out).into()
    }
}

/// The corner of a surface nearest its trigger at `placement`, in unit coordinates: where a
/// popper grows from (`--radix-*-content-transform-origin`).
pub(crate) fn placement_anchor(placement: floating::Placement) -> Vec2 {
    let (side, align) = placement.split();
    let along = match align {
        Align::Start => 0.0,
        Align::End => 1.0,
        _ => 0.5,
    };
    match side {
        Side::Bottom => Vec2::new(along, 0.0),
        Side::Top => Vec2::new(along, 1.0),
        Side::Right => Vec2::new(0.0, along),
        Side::Left => Vec2::new(1.0, along),
    }
}

/// The ✕ every surface closes with, keyed `close`: the ghost icon [`crate::Button`] (hover wash,
/// pressed wash, pointer, the theme's focus ring, in the Tab order), `side` points square with a
/// 16 px glyph. 28 is the smallest a surface uses; a dialog's corner takes the 32 px icon size.
///
/// The drawing (fill, washes, focus ring) stays `side` square; only the hit box grows. Below
/// 32 it is `icon-xs`, which [`crate::Button`] wraps in its own hit box (40 with a mouse, 44 on
/// a coarse pointer). The dialog's 32 px `icon-sm` is not wrapped by `Button`, so on a coarse
/// pointer it is drawn as `icon-xs` at 32 to get the same 44 pt wrap. Nothing is sized after
/// `build`: on a wrapped button that would land on the hit box, not the drawing.
pub(crate) fn close_button(t: &Tokens, label: &str, side: f32) -> El {
    let x = theme::icons::named("X").expect("bundled icon");
    let wrap = side < 32.0 || (crate::pointer::coarse() && side < crate::pointer::TOUCH_TARGET);
    let size = if wrap { crate::ButtonSize::IconXs } else { crate::ButtonSize::IconSm };
    crate::Button::icon_only(x, label, size).variant(crate::ButtonVariant::Ghost).side(side).build(t).key("close")
}

/// The window's height as the overlay root last laid out, for a modal that must fit it.
pub(crate) fn window_height() -> Option<f32> {
    rune::memo::layout_size("overlay-root").map(|[_, h]| h).filter(|h| *h > 0.0)
}

/// The room over a centred card `width` wide: 16 px, or the height of the window's caption buttons
/// where the window is so narrow that the card reaches them.
pub(crate) fn above_card(width: f32) -> f32 {
    let reaches = rune::memo::layout_size("overlay-root")
        .is_some_and(|[w, _]| (w + width.min(w - 32.0)) / 2.0 > w - crate::shell::caption_width());
    if reaches { crate::shell::caption_height().max(16.0) } else { 16.0 }
}

/// The full-window layer a centred modal `width` wide sits in, 16 px in from every edge but the one
/// over it ([`above_card`]). It carries the dialog's motion ([`animate`]); its middle is the card's.
pub(crate) fn centred_layer(t: &Tokens, key: String, card: El, width: f32) -> El {
    let layer = rune::col().key(key).absolute(0.0, 0.0).w_full().h_full();
    animate(crate::paint::pad(layer, [above_card(width), 16.0, 16.0, 16.0]).center().child(card), OverlayMotion::Dialog, t)
}

/// The theme's popover shadow without the 1px line some themes put in it: a popover draws its edge.
fn popover_shadow(t: &Tokens) -> Vec<rune::Shadow> {
    t.shadows.elevation_md.iter().filter(|s| s.blur > 0.0).copied().collect()
}

/// The popover surface at `radius`, with a 0.5 edge: every menu, picker and popover.
pub fn popover_surface(t: &Tokens, e: El, radius: f32) -> El {
    let e = e.radius(radius).float_fill(t, t.colors.popover).border(0.5, crate::glass::line(t, t.colors.popover_edge));
    if crate::glass::on() {
        return crate::glass::lit(t, e);
    }
    shadows(e, &popover_shadow(t))
}

/// Every tooltip: a small popover, 28 high on one line.
pub fn help_look(t: &Tokens) -> HelpLook {
    let c = &t.colors;
    HelpLook::system(true)
        .fill(c.popover)
        .ink(c.popover_foreground)
        .ring(0.5, c.popover_edge)
        .radius(8.0)
        .padding(8.0, 6.0)
        .font(TEXT_XS)
        .shadows(popover_shadow(t))
}

/// A close request in the two places a surface takes it: as its modal's dismissal (Escape and
/// presses outside) and on its own buttons (✕, Cancel).
#[derive(Clone)]
pub(crate) struct Close {
    modal: Rc<dyn Fn(El, bool) -> El>,
    press: Rc<dyn Fn(El) -> El>,
}

impl Close {
    pub(crate) fn new<S: 'static>(f: impl Fn(&mut S) + Clone + 'static) -> Close {
        let dismiss = f.clone();
        Close {
            modal: Rc::new(move |e: El, outside: bool| modal(e, outside, dismiss.clone())),
            press: Rc::new(move |e: El| e.on_press(f.clone())),
        }
    }

    /// `e` as the modal surface this request closes.
    pub(crate) fn surface(&self, e: El) -> El {
        (self.modal)(e, true)
    }

    /// [`surface`](Self::surface), where a press outside closes it only when `outside`.
    pub(crate) fn surface_outside(&self, e: El, outside: bool) -> El {
        (self.modal)(e, outside)
    }

    pub(crate) fn press(&self, e: El) -> El {
        (self.press)(e)
    }
}
