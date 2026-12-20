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
//! - [`corner`] hangs a surface from a point every modal surface carries, which keeps it
//!   pressable above the top modal.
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
mod tests;

use std::cell::Cell;
use std::rc::Rc;

use rune::{Align, Color, El, Side, el};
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

/// Mounts `layer` above `base`, in paint and hit order: what is pushed last draws on top.
pub fn root(base: El, layer: Vec<El>) -> El {
    let point = el().key(CORNER_POINT).pin(None, None, Some(CORNER_INSET), Some(CORNER_INSET)).a11y_hidden();
    el().key("overlay-root").w_full().h_full().child(point).child(base.w_full().h_full()).children(layer)
}

/// How far a [`corner`] surface sits from the window's right and bottom edges (`right-4 bottom-4`).
pub const CORNER_INSET: f32 = 16.0;

/// The key of the point [`corner`] surfaces hang from. [`root`] puts it first, at the window's
/// corner, so an anchor lookup finds that one; every modal surface carries a copy too, which
/// brings what hangs from it into the modal's input scope.
const CORNER_POINT: &str = "overlay-corner-point";

/// Puts `e` at the window's bottom-right corner, [`CORNER_INSET`] in, over the rest of the layer
/// (push it last). Rune's modal stack makes everything outside the top modal inert, except the
/// overlays anchored inside it: `e` hangs from the corner point, which every modal surface
/// carries, so it takes presses while a modal is open, and the modal keeps focus, typing and
/// Escape, as React's `z-60` Computer Use corner host sits above its `z-50` dialogs.
pub fn corner(e: El) -> El {
    e.anchored(CORNER_POINT, Side::Top, Align::End, 0.0)
}

thread_local! {
    static MODAL_BUILT: Cell<bool> = const { Cell::new(false) };
}

/// [`El::modal`] for every modal surface the views build: it carries the corner point, so a
/// [`corner`] surface stays pressable above it, and it is noted for [`take_modal_built`], as
/// Rune has no query for an open modal.
pub fn modal<S: 'static>(e: El, click_outside: bool, dismiss: impl Fn(&mut S) + 'static) -> El {
    MODAL_BUILT.with(|m| m.set(true));
    let point = el().key(CORNER_POINT).absolute(0.0, 0.0).a11y_hidden();
    e.child(point).modal(click_outside, dismiss)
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

/// The full-window wash under a modal (`bg-overlay/{alpha}`); presses on it reach the modal's
/// outside-press dismissal.
pub(crate) fn scrim(key: String, color: Color) -> El {
    el().key(key).absolute(0.0, 0.0).w_full().h_full().fill(color).a11y_hidden()
}

/// The ✕ every surface closes with, keyed `close`: the ghost icon [`crate::Button`] (hover wash,
/// pressed wash, pointer, the theme's focus ring, in the Tab order), `side` points square with a
/// 16 px glyph. 28 is the smallest a surface uses; a dialog's corner takes the 32 px icon size.
pub(crate) fn close_button(t: &Tokens, label: &str, side: f32) -> El {
    let x = theme::icons::named("X").expect("bundled icon");
    let size = if side >= 32.0 { crate::ButtonSize::IconSm } else { crate::ButtonSize::IconXs };
    let button = crate::Button::icon_only(x, label, size).variant(crate::ButtonVariant::Ghost).build(t).key("close");
    button.size(side, side).radius(if side >= 32.0 { 8.0 } else { 6.0 })
}

/// The popover surface (`bg-popover border shadow-md`) at `radius`.
pub(crate) fn popover_surface(t: &Tokens, e: El, radius: f32) -> El {
    shadows(e.radius(radius).fill(t.colors.popover).border(1.0, t.colors.border), &t.shadows.elevation_md)
}

/// A close request in the two places a surface takes it: as its modal's dismissal (Escape and
/// presses outside) and on its own buttons (✕, Cancel).
#[derive(Clone)]
pub(crate) struct Close {
    modal: Rc<dyn Fn(El) -> El>,
    press: Rc<dyn Fn(El) -> El>,
}

impl Close {
    pub(crate) fn new<S: 'static>(f: impl Fn(&mut S) + Clone + 'static) -> Close {
        let dismiss = f.clone();
        Close {
            modal: Rc::new(move |e: El| modal(e, true, dismiss.clone())),
            press: Rc::new(move |e: El| e.on_press(f.clone())),
        }
    }

    /// `e` as the modal surface this request closes.
    pub(crate) fn surface(&self, e: El) -> El {
        (self.modal)(e)
    }

    pub(crate) fn press(&self, e: El) -> El {
        (self.press)(e)
    }
}
