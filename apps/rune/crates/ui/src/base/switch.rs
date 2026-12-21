//! `Switch` (`components/ui/switch.tsx`): a pill track with a round thumb, colours from the
//! per-theme `--switch-*` tokens. `default` is 36x20, `sm` 28x16 for dense rows, `ios` the
//! phone sheet's 51x31 with a 23 px knob. The knob slides over `--duration-quick` on
//! `--ease-out` (it lands at once under reduced motion); a coarse pointer reaches the track
//! through an invisible 12 px margin all round.

use rune::{Anim, El, el, row};
use theme::Tokens;

use crate::motion::{quick, reduced_motion};
use crate::paint::PILL;
use crate::pointer::{coarse, hit_area};

/// The invisible margin a coarse pointer gets round the track (36x20 reads as 60x44).
pub const TOUCH_SLOP: f32 = 12.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SwitchSize {
    #[default]
    Default,
    Sm,
    Ios,
}

impl SwitchSize {
    /// Track width and height, thumb size, and the thumb's left inset off and on.
    fn metrics(self) -> (f32, f32, f32, f32, f32) {
        match self {
            SwitchSize::Default => (36.0, 20.0, 16.0, 2.0, 18.0),
            SwitchSize::Sm => (28.0, 16.0, 12.0, 2.0, 14.0),
            SwitchSize::Ios => (51.0, 31.0, 23.0, 4.0, 24.0),
        }
    }
}

/// A state the gallery pins without a pointer (`switch.states` "forced" row).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SwitchPin {
    #[default]
    None,
    Hover,
    Pressed,
    Focus,
}

pub struct Switch {
    checked: bool,
    size: SwitchSize,
    disabled: bool,
    label: Option<String>,
    pin: SwitchPin,
    decorative: bool,
}

impl Switch {
    pub fn new(checked: bool) -> Switch {
        Switch {
            checked,
            size: SwitchSize::Default,
            disabled: false,
            label: None,
            pin: SwitchPin::None,
            decorative: false,
        }
    }
    pub fn size(mut self, s: SwitchSize) -> Self {
        self.size = s;
        self
    }
    pub fn disabled(mut self, d: bool) -> Self {
        self.disabled = d;
        self
    }
    pub fn label(mut self, l: impl Into<String>) -> Self {
        self.label = Some(l.into());
        self
    }
    /// Draw the hover, pressed or focus look at rest.
    pub fn pin(mut self, p: SwitchPin) -> Self {
        self.pin = p;
        self
    }

    /// Only the drawing, for a row that is itself the switch (`SheetSwitchRow`, a settings row
    /// with `role="switch"` and its own press): no hit box on a coarse pointer, no hover or press
    /// of its own, not focusable and hidden from assistive tech, so a tap anywhere on it reaches
    /// the row and Tab stops once, on the row. The track still lights through an enclosing
    /// hover group.
    pub fn decorative(mut self) -> Self {
        self.decorative = true;
        self
    }

    pub fn build(self, t: &Tokens) -> El {
        let c = &t.colors;
        let (w, h, knob, off, on) = self.size.metrics();
        let (track, hover, active, thumb) = match (self.checked, self.disabled) {
            (true, false) => (c.switch_track_on, c.switch_track_on_hover, c.switch_track_on_active, c.switch_thumb_on),
            (false, false) => (c.switch_track_off, c.switch_track_off_hover, c.switch_track_off_active, c.switch_thumb_off),
            (true, true) => (c.switch_track_on_disabled, c.switch_track_on_disabled, c.switch_track_on_disabled, c.switch_thumb_on_disabled),
            (false, true) => (c.switch_track_off_disabled, c.switch_track_off_disabled, c.switch_track_off_disabled, c.switch_thumb_off_disabled),
        };
        let fill = match self.pin {
            SwitchPin::Hover => hover,
            SwitchPin::Pressed => active,
            _ => track,
        };
        let inset = (h - knob) / 2.0;
        // The knob sits at its off place in layout and slides by an offset, so a change of
        // `checked` animates without a commit of its own: paint and hit testing follow the shift.
        let slide = if reduced_motion() { Anim::INSTANT } else { quick(t).into() };
        let mut knob_el = el()
            .absolute(off, inset)
            .offset(if self.checked { on - off } else { 0.0 }, 0.0)
            .offset_motion(slide)
            .w(knob)
            .h(knob)
            .radius(PILL)
            .fill(thumb);
        if self.size == SwitchSize::Ios {
            knob_el = crate::paint::shadows(knob_el, &t.shadows.switch_thumb_shadow);
        }
        // On a coarse pointer an invisible box 12 px larger all round holds the role, focus and
        // press (Rune hit-tests the element with the handler); the track keeps its fill.
        let wrapped = coarse() && !self.decorative;
        let mut track_el = row().w(w).h(h).radius(PILL).fill(fill).child(knob_el);
        if !self.disabled && self.pin == SwitchPin::None {
            track_el = if wrapped || self.decorative {
                // Hover through the box's group (a decorative switch: the row's); a press fill
                // would draw on the whole box.
                track_el.group_fill(hover)
            } else {
                track_el.hover(hover).press(active)
            };
        }
        if self.pin == SwitchPin::Focus {
            // The focus ring drawn at rest: the same 2 px `focus-ring`, no offset.
            track_el = track_el.box_shadow(rune::Shadow {
                x: 0.0,
                y: 0.0,
                blur: 0.0,
                spread: 2.0,
                color: c.focus_ring,
                inset: false,
            });
        }
        if self.decorative {
            return track_el.focusable(false).a11y_hidden();
        }
        let mut e = if wrapped {
            hit_area(track_el, w, h, w + 2.0 * TOUCH_SLOP, h + 2.0 * TOUCH_SLOP)
                .focus_ring(2.0, -TOUCH_SLOP, c.focus_ring)
                .focus_ring_radius(h / 2.0 + 2.0)
                .hover_group_pointer()
        } else {
            track_el.focus_ring(2.0, 0.0, c.focus_ring)
        };
        e = e.role("switch").checked(self.checked).focusable(!self.disabled).disabled(self.disabled);
        if let Some(l) = self.label {
            e = e.label(l);
        }
        e
    }
}

#[cfg(test)]
#[path = "switch_tests.rs"]
mod tests;
