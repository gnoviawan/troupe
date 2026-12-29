//! `IconActionButton` and `IconActionGroup` (`components/ui/icon-action-button.tsx`): compact
//! chat and code-block icon controls. Hover changes only the ink; there is no press scale. The
//! default slot is the 44 px touch target; `sm` is a 24 px slot for dense chrome, which a coarse
//! pointer reaches through an invisible 44 px hit area. On a coarse pointer a press also washes
//! the slot in `row-hover`, since a finger has no hover. The web client's tooltip is the overlay
//! layer's (R4c); until then the label is Rune's help text.

use rune::{El, Icon, icon, row};
use theme::Tokens;

use crate::paint::pad;
use crate::pointer::{TOUCH_TARGET, coarse, hit_area};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IconActionSize {
    #[default]
    Default,
    Sm,
}

impl IconActionSize {
    pub const fn side(self) -> f32 {
        match self {
            IconActionSize::Default => 44.0,
            IconActionSize::Sm => 24.0,
        }
    }
}

pub struct IconActionButton {
    glyph: &'static Icon,
    label: String,
    size: IconActionSize,
    disabled: bool,
    custom_icon: Option<El>,
    destructive: bool,
    wash: bool,
}

impl IconActionButton {
    pub fn new(glyph: &'static Icon, label: impl Into<String>) -> IconActionButton {
        IconActionButton {
            glyph,
            label: label.into(),
            size: IconActionSize::Default,
            disabled: false,
            custom_icon: None,
            destructive: false,
            wash: false,
        }
    }
    pub fn size(mut self, s: IconActionSize) -> Self {
        self.size = s;
        self
    }
    pub fn disabled(mut self, d: bool) -> Self {
        self.disabled = d;
        self
    }
    /// A destructive action (remove, delete): the ink turns `destructive` on hover and press
    /// instead of `foreground` (`hover:text-destructive`).
    pub fn destructive(mut self) -> Self {
        self.destructive = true;
        self
    }
    /// A `row-hover` wash under the pointer as well as the ink, for a row action that sits on a
    /// plain surface (`hover:bg-row-hover`).
    pub fn wash(mut self) -> Self {
        self.wash = true;
        self
    }
    /// A custom glyph element (an `IconSwap`), replacing the static glyph.
    pub fn icon_element(mut self, icon: El) -> Self {
        self.custom_icon = Some(icon);
        self
    }

    pub fn build(self, t: &Tokens) -> El {
        let c = &t.colors;
        let side = self.size.side();
        let ink = if self.disabled { c.disabled_foreground } else { c.muted_foreground };
        let lit = if self.destructive { c.destructive } else { c.foreground };
        let glyph = match self.custom_icon {
            Some(custom) => custom,
            None => {
                let mut glyph = icon(self.glyph, 14.0).color(ink);
                if !self.disabled {
                    glyph = glyph.group_color(lit);
                }
                glyph
            }
        };
        let touch = coarse();
        // A dense slot on a coarse pointer is reached through an invisible 44 px box, which
        // holds the role, focus and press (Rune hit-tests the element with the handler).
        let wrapped = touch && side < TOUCH_TARGET;
        let mut v = row().w(side).h(side).center().radius(6.0).child(glyph);
        if self.wash && !self.disabled {
            // Lit by the hover group, so a wrapped slot washes at its own size too.
            v = v.group_fill(c.row_hover);
        }
        if touch && !self.disabled && !wrapped {
            // A finger has no hover: the press washes the slot as well as brightening the ink.
            v = v.press(c.row_hover);
        }
        let mut e = if wrapped {
            let d = (TOUCH_TARGET - side) / 2.0;
            // The ring stays at the slot's edge. A press fill would draw on the 44 px box, so a
            // wrapped slot answers with its ink alone.
            hit_area(v, side, side, TOUCH_TARGET, TOUCH_TARGET).focus_ring(2.0, -d, c.focus_ring).focus_ring_radius(8.0)
        } else {
            v.focus_ring(2.0, 0.0, c.focus_ring)
        };
        e = e.role("button").label(self.label.clone()).focusable(!self.disabled).disabled(self.disabled);
        if !self.disabled {
            e = e.hover_group().press_color(lit).help(self.label);
        }
        e
    }
}

/// The pill around a row of icon actions: a `sidebar` edge on a 70 % `sidebar` wash. `dense`
/// is the tight variant for `sm` buttons. Gaps follow the web defaults with a mouse: 4 px
/// between 44 px slots, 2 px between dense 24 px slots; on a coarse pointer dense slots sit
/// 20 px apart, so their 44 px hit areas don't overlap.
pub fn icon_action_group(t: &Tokens, dense: bool, buttons: Vec<El>) -> El {
    let c = &t.colors;
    let dense_gap = if coarse() { 20.0 } else { 2.0 };
    let (padding, gap) = if dense { ([3.0, 5.0, 3.0, 5.0], dense_gap) } else { ([5.0, 7.0, 5.0, 7.0], 4.0) };
    pad(row(), padding)
        .role("group")
        .items_center()
        .gap(gap)
        .radius(6.0)
        .fill(c.sidebar_background.alpha(0.7))
        .border(1.0, c.sidebar_background)
        .children(buttons)
}

#[cfg(test)]
#[path = "icon_action_button_tests.rs"]
mod tests;
