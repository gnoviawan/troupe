//! `Button` (`components/ui/button.tsx`): seven variants and nine sizes. There is no `primary`
//! variant; `default` is the filled one, and `composer` is the same fill reserved for send, stop
//! and launch.

use rune::{Color, El, Icon, Transition, el, icon, row, text};
use theme::Tokens;

use super::spinner::Spinner;
use crate::motion::{quick, reduced_motion};
use crate::paint::shadows;
use crate::pointer::{TOUCH_TARGET, coarse, hit_area};
use crate::type_::{TEXT_SM_MEDIUM, TEXT_TOUCH_MEDIUM, TEXT_XS_MEDIUM};

/// The press squeeze of the main buttons (`active:scale-[0.97]`).
pub const PRESS_SCALE: f32 = 0.97;
/// The hit floor of an `icon-xs` button with a mouse; a coarse pointer gets [`TOUCH_TARGET`].
pub const ICON_XS_HIT: f32 = 40.0;
/// How much of a control shows while [`Button::settling`] says that it takes no press yet.
pub const SETTLING_OPACITY: f32 = 0.5;
/// The leading slot a glyph or spinner takes (`[&_svg]:size-4`).
const SLOT: f32 = 16.0;
/// The spinner in place of an icon-only button's glyph.
const ICON_SPINNER: f32 = 12.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonVariant {
    #[default]
    Default,
    Destructive,
    Outline,
    Secondary,
    Ghost,
    Link,
    Composer,
}

impl ButtonVariant {
    pub const ALL: [ButtonVariant; 7] = [
        ButtonVariant::Default,
        ButtonVariant::Secondary,
        ButtonVariant::Outline,
        ButtonVariant::Ghost,
        ButtonVariant::Destructive,
        ButtonVariant::Link,
        ButtonVariant::Composer,
    ];

    pub fn name(self) -> &'static str {
        match self {
            ButtonVariant::Default => "default",
            ButtonVariant::Destructive => "destructive",
            ButtonVariant::Outline => "outline",
            ButtonVariant::Secondary => "secondary",
            ButtonVariant::Ghost => "ghost",
            ButtonVariant::Link => "link",
            ButtonVariant::Composer => "composer",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonSize {
    #[default]
    Default,
    Xs,
    Sm,
    Lg,
    Icon,
    IconXs,
    IconSm,
    IconLg,
    /// The 44 px phone floor, with words of 15/24: `default`'s 16 px sides, at least 44 wide, with a 6 px invisible
    /// slop all round (`after:-inset-1.5`).
    Touch,
}

impl ButtonSize {
    pub const TEXT: [ButtonSize; 5] = [
        ButtonSize::Xs,
        ButtonSize::Sm,
        ButtonSize::Default,
        ButtonSize::Lg,
        ButtonSize::Touch,
    ];
    pub const ICON: [ButtonSize; 4] = [
        ButtonSize::IconXs,
        ButtonSize::IconSm,
        ButtonSize::Icon,
        ButtonSize::IconLg,
    ];

    pub fn name(self) -> &'static str {
        match self {
            ButtonSize::Default => "default",
            ButtonSize::Xs => "xs",
            ButtonSize::Sm => "sm",
            ButtonSize::Lg => "lg",
            ButtonSize::Icon => "icon",
            ButtonSize::IconXs => "icon-xs",
            ButtonSize::IconSm => "icon-sm",
            ButtonSize::IconLg => "icon-lg",
            ButtonSize::Touch => "touch",
        }
    }

    /// Height, horizontal padding (None for a square icon button), radius and font size.
    fn metrics(self) -> (f32, Option<f32>, f32, f32) {
        match self {
            ButtonSize::Default => (40.0, Some(16.0), 8.0, 14.0),
            ButtonSize::Xs => (28.0, Some(8.0), 6.0, 12.0),
            ButtonSize::Sm => (36.0, Some(12.0), 8.0, 14.0),
            ButtonSize::Lg => (44.0, Some(32.0), 8.0, 14.0),
            ButtonSize::Touch => (44.0, Some(16.0), 8.0, 15.0),
            ButtonSize::Icon => (40.0, None, 8.0, 14.0),
            ButtonSize::IconLg => (44.0, None, 8.0, 14.0),
            ButtonSize::IconXs => (24.0, None, 6.0, 14.0),
            ButtonSize::IconSm => (32.0, None, 8.0, 14.0),
        }
    }
}

/// A pointer state drawn at rest, for galleries and docs (`className="bg-primary-fill-hover"`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonPin {
    #[default]
    None,
    Hover,
    Pressed,
}

/// The ghost button's hover wash, in `foreground`.
pub const GHOST_HOVER: f32 = 0.08;
/// What a press adds over the ghost hover, in `foreground`.
pub const GHOST_PRESS: f32 = 0.06;

/// How one variant paints at rest, under the pointer and while pressed.
struct Look {
    fill: Option<Color>,
    hover: Option<Color>,
    press: Option<Color>,
    ink: Color,
    hover_ink: Option<Color>,
    shadow: Vec<rune::Shadow>,
    /// Opacity when disabled; the filled variants swap colours instead (opacity 1).
    disabled_opacity: f32,
    /// The main buttons squeeze to .97 under a press; rows, chips and icons answer with fill.
    press_scale: bool,
    /// `hover:underline underline-offset-4`: the link's answer to the pointer.
    hover_underline: bool,
}

fn look(t: &Tokens, variant: ButtonVariant, disabled: bool) -> Look {
    let c = &t.colors;
    match variant {
        ButtonVariant::Default | ButtonVariant::Composer if disabled => Look {
            fill: Some(c.muted),
            hover: None,
            press: None,
            ink: c.disabled_foreground,
            hover_ink: None,
            shadow: Vec::new(),
            disabled_opacity: 1.0,
            press_scale: false,
            hover_underline: false,
        },
        ButtonVariant::Default | ButtonVariant::Composer => Look {
            fill: Some(c.primary_fill),
            hover: Some(c.primary_fill_hover),
            press: Some(c.primary_fill_active),
            ink: c.primary_foreground,
            hover_ink: None,
            shadow: t.shadows.shadow_emboss.clone(),
            disabled_opacity: 1.0,
            press_scale: true,
            hover_underline: false,
        },
        ButtonVariant::Destructive => Look {
            fill: Some(c.destructive_fill),
            // `hover:bg-destructive-fill/90` over the page: a tenth of the background on top.
            hover: Some(c.background.alpha(0.1)),
            press: None,
            ink: c.destructive_foreground,
            hover_ink: None,
            shadow: Vec::new(),
            disabled_opacity: 0.5,
            press_scale: true,
            hover_underline: false,
        },
        ButtonVariant::Outline | ButtonVariant::Secondary => Look {
            fill: Some(c.control_fill),
            hover: Some(c.control_fill_hover),
            // Over the hover fill while held, with the .97 squeeze.
            press: Some(c.foreground.alpha(0.04)),
            ink: c.foreground,
            hover_ink: None,
            shadow: t.shadows.shadow_control.clone(),
            disabled_opacity: 0.6,
            press_scale: true,
            hover_underline: false,
        },
        // `bg-secondary` equals the card and popover fill in Troupe Dark (a 7/255 change there),
        // so the ghost washes in `foreground` instead: 8 % under the pointer, and a press adds
        // 6 % on top so it reads as pressed, not just hovered.
        ButtonVariant::Ghost => Look {
            fill: None,
            hover: Some(c.foreground.alpha(GHOST_HOVER)),
            press: Some(c.foreground.alpha(GHOST_PRESS)),
            ink: c.foreground,
            hover_ink: Some(c.ghost_hover_foreground),
            shadow: Vec::new(),
            disabled_opacity: 0.5,
            press_scale: false,
            hover_underline: false,
        },
        // A link answers the pointer with an underline 4 px under the baseline; its ink stays.
        ButtonVariant::Link => Look {
            fill: None,
            hover: None,
            press: None,
            ink: c.primary,
            hover_ink: None,
            shadow: Vec::new(),
            disabled_opacity: 0.5,
            press_scale: false,
            hover_underline: true,
        },
    }
}

pub struct Button {
    label: String,
    variant: ButtonVariant,
    size: ButtonSize,
    icon: Option<&'static Icon>,
    leading: Option<El>,
    loading: Option<bool>,
    disabled: bool,
    settling: bool,
    ring: bool,
    show_label: bool,
    role: &'static str,
    pin: ButtonPin,
    fill: Option<Color>,
    ink: Option<Color>,
    rest_ink: Option<Color>,
    side: Option<f32>,
    reach: Option<f32>,
    glyph: Option<f32>,
    trailing: Option<El>,
    round: bool,
    wrap: bool,
    cut: bool,
}

impl Button {
    pub fn new(label: impl Into<String>) -> Button {
        Button {
            label: label.into(),
            variant: ButtonVariant::Default,
            size: ButtonSize::Default,
            icon: None,
            leading: None,
            loading: None,
            disabled: false,
            settling: false,
            ring: false,
            show_label: true,
            role: "button",
            pin: ButtonPin::None,
            fill: None,
            ink: None,
            rest_ink: None,
            side: None,
            reach: None,
            glyph: None,
            trailing: None,
            round: false,
            wrap: false,
            cut: false,
        }
    }

    /// A square button that shows only `icon`; `label` is its accessible name.
    pub fn icon_only(icon: &'static Icon, label: impl Into<String>, size: ButtonSize) -> Button {
        Button {
            icon: Some(icon),
            show_label: false,
            size,
            ..Button::new(label)
        }
    }

    pub fn variant(mut self, v: ButtonVariant) -> Self {
        self.variant = v;
        self
    }
    pub fn size(mut self, s: ButtonSize) -> Self {
        self.size = s;
        self
    }
    /// A 16 px glyph before the label.
    pub fn icon(mut self, i: &'static Icon) -> Self {
        self.icon = Some(i);
        self
    }
    /// A label someone else wrote (an agent's option): one wider than the container wraps and
    /// the button grows taller, so the whole choice stays readable.
    pub fn wrap(mut self) -> Self {
        self.wrap = true;
        self
    }
    /// A label that ends in "…" where a row gives the button less room than its words need. The
    /// button itself has to give way too, after [`Self::build`] (`.grow(1.0)`, `.shrink()`).
    pub fn cut(mut self) -> Self {
        self.cut = true;
        self
    }
    /// Only what [`Self::leading`] gives shows; the label stays the accessible name. For a glyph
    /// that is not a bundled [`Icon`].
    pub fn bare(mut self) -> Self {
        self.show_label = false;
        self
    }
    /// Any element before the label. For a wait, prefer [`Self::loading`], which keeps the
    /// button one width whether it waits or not.
    pub fn leading(mut self, e: El) -> Self {
        self.leading = Some(e);
        self
    }
    /// A button that may wait: it always keeps a 16 px leading slot, empty at rest and a spinner
    /// in the ink while `on`, so starting and ending the wait never changes its width. The slot
    /// stands in for [`Self::leading`] while the spinner shows. On an icon-only button the glyph
    /// and the spinner share the glyph's place and cross-fade.
    pub fn loading(mut self, on: bool) -> Self {
        self.loading = Some(on);
        self
    }
    pub fn disabled(mut self, d: bool) -> Self {
        self.disabled = d;
        self
    }
    /// For the moment in which a press does not count, because the button only just came to stand
    /// here: dim, and no answer to the pointer. It keeps the focus, which [`Self::disabled`] ends.
    pub fn settling(mut self, on: bool) -> Self {
        self.settling = on;
        self
    }
    /// The 2 px `ring` edge drawn at rest, as `className="ring-2 ring-ring"` forces it.
    pub fn ring(mut self, on: bool) -> Self {
        self.ring = on;
        self
    }
    /// Draw the hover or pressed look at rest.
    pub fn pin(mut self, p: ButtonPin) -> Self {
        self.pin = p;
        self
    }
    /// A call site's own fill (`className="bg-secondary"`).
    pub fn fill(mut self, c: Color) -> Self {
        self.fill = Some(c);
        self
    }
    /// A call site's own ink (`className="text-ghost-hover-foreground"`).
    pub fn ink(mut self, c: Color) -> Self {
        self.ink = Some(c);
        self
    }
    /// The drawn side of a square icon size (`icon-xs`, `icon-sm`, `icon`, `icon-lg`) in place
    /// of its own (`className="size-7"`); text sizes ignore it. Set it here, never with
    /// `.w()`/`.h()` after [`Self::build`]: `icon-xs` comes back wrapped in its larger hit box,
    /// so a size applied to the built element lands on that box, not on the drawing. The hit box
    /// grows from this side: `icon-xs` still reaches at least [`ICON_XS_HIT`] (44 on a coarse
    /// pointer), and a side already that large is not wrapped at all.
    pub fn side(mut self, side: f32) -> Self {
        self.side = Some(side);
        self
    }
    /// How far a finger reaches a square icon size, past its drawing and without moving its
    /// neighbours; `icon-xs` has a reach of its own.
    pub fn reach(mut self, side: f32) -> Self {
        self.reach = Some(side);
        self
    }
    /// A quieter ink at rest that still lights to the variant's hover ink (or `foreground`) under
    /// the pointer: `text-muted-foreground hover:text-foreground`. [`Self::ink`] instead fixes the
    /// ink in every state.
    pub fn rest_ink(mut self, c: Color) -> Self {
        self.rest_ink = Some(c);
        self
    }
    /// The glyph's size in place of 16 (`[&_svg]:size-5`).
    pub fn glyph(mut self, px: f32) -> Self {
        self.glyph = Some(px);
        self
    }
    /// An element after the label: a chevron, a count, a key hint. The label then shrinks and
    /// truncates with "…" so a long value never pushes the trailing element out.
    pub fn trailing(mut self, e: El) -> Self {
        self.trailing = Some(e);
        self
    }
    /// A full pill, or a circle for an icon size (`rounded-full`).
    pub fn round(mut self) -> Self {
        self.round = true;
        self
    }
    /// `asChild` around an anchor: the same look, read as a link.
    pub fn as_link(mut self) -> Self {
        self.role = "link";
        self
    }

    pub fn build(mut self, t: &Tokens) -> El {
        let mut look = look(t, self.variant, self.disabled);
        let primary = matches!(self.variant, ButtonVariant::Default | ButtonVariant::Composer);
        let live = !self.disabled;
        let settling = live && self.settling;
        if settling {
            (look.hover, look.press, look.hover_ink) = (None, None, None);
            (look.press_scale, look.hover_underline) = (false, false);
        }
        // `shadow-emboss hover:shadow-emboss-hover`: Rune has no hover shadow, so a live button
        // keeps its rest emboss under the pointer (the fill still steps); a pinned hover draws the
        // hover emboss. (Fading emboss overlays over the fill does not work: a shadow on an
        // unfilled box paints the box, which hides the fill.)
        let mut underline_at_rest = false;
        match self.pin {
            ButtonPin::None => {}
            ButtonPin::Hover => {
                look.fill = look.hover.or(look.fill);
                if primary && live {
                    look.shadow = t.shadows.shadow_emboss_hover.clone();
                }
                underline_at_rest = look.hover_underline;
            }
            ButtonPin::Pressed => look.fill = look.press.or(look.fill),
        }
        if let Some(f) = self.fill {
            look.fill = Some(f);
        }
        // The ghost's own hover ink, which a wrapped press still answers with under a custom ink.
        let variant_hover_ink = look.hover_ink;
        if let Some(i) = self.ink {
            look.ink = i;
            look.hover_ink = None;
        }
        if let Some(i) = self.rest_ink {
            look.hover_ink = Some(look.hover_ink.unwrap_or(look.ink));
            look.ink = i;
        }
        let (h, px, radius, size) = self.size.metrics();
        let h = match (px, self.side) {
            (None, Some(side)) => side,
            _ => h,
        };
        let radius = if self.round { h / 2.0 } else { radius };
        let font = match size {
            s if s < 14.0 => TEXT_XS_MEDIUM,
            s if s > 14.0 => TEXT_TOUCH_MEDIUM,
            _ => TEXT_SM_MEDIUM,
        };
        let spinning = self.loading == Some(true);
        let has_lead = self.icon.is_some() || self.leading.is_some() || self.loading.is_some();
        // The size with a hit area larger than the drawing: `icon-xs`, reached at 40 px with a
        // mouse and 44 on a coarse pointer. Rune hit-tests only the element that holds the
        // handler, so a larger invisible box holds the role, focus and press, and the drawing
        // inside keeps the fill and hover (through the box's hover group). `touch` is already
        // 44 px; it is not wrapped, because callers size it after `build` (`.w_full()`, `.px()`)
        // and those would land on the box rather than the button. A wrapped size is resized
        // through [`Self::side`], never after `build`.
        let slop = match self.size {
            ButtonSize::IconXs => Some((((if coarse() { TOUCH_TARGET } else { ICON_XS_HIT }) - h) / 2.0).max(0.0)),
            _ => self.reach.filter(|_| px.is_none()).map(|reach| (reach - h) / 2.0).filter(|&d| d > 0.0),
        };
        let wrapped = slop.is_some();
        let v = if self.wrap { row().min_h(h).max_w_full().py((h - font.line_height) / 2.0) } else { row().h(h) };
        let mut v = v.gap(8.0).center().radius(radius);
        v = match px {
            // `has-[>svg]:px-*`: the glyph side sits 2 px tighter than the text side.
            // An icon-only touch button is the 44 px square, not a padded pill.
            Some(_) if self.size == ButtonSize::Touch && !self.show_label => v.w(h),
            Some(px) if has_lead && self.show_label => v.pl((px - 2.0).max(0.0)).pr(px),
            Some(px) => v.px(px),
            None => v.w(h),
        };
        if self.size == ButtonSize::Touch {
            v = v.min_w(TOUCH_TARGET);
        }
        if let Some(f) = look.fill {
            v = v.fill(f);
        }
        // What answers the pointer: the button itself, or the hit box around it.
        let mut hover_group = false;
        let mut pointer_only = false;
        let mut press_color = None;
        if live {
            if let Some(c) = look.hover {
                if wrapped {
                    // Over the fill, as `hover` lays it, but lit by the hit box's group. Only the
                    // pointer lights it, as React's `hover:` classes do; keyboard focus answers
                    // with the ring alone (the hover ink below follows the same group).
                    v = v.group_fill(look.fill.map_or(c, |f| f.mix(c.alpha(1.0), c.a)));
                    hover_group = true;
                    pointer_only = true;
                } else {
                    v = v.hover(c);
                }
            }
            if let Some(c) = look.press
                && !wrapped
            {
                // A press fill draws on the element pressed, so a wrapped size answers with
                // its ink and squeeze instead.
                v = v.press(c);
            }
            if let Some(c) = look.hover_ink {
                hover_group = true;
                press_color = Some(c);
            } else if look.hover_underline {
                // Only the pointer draws the underline; focus has its ring.
                hover_group = true;
                pointer_only = true;
            }
            if wrapped && look.press.is_some() && !look.press_scale && press_color.is_none() {
                // A wrapped size draws no press fill and a ghost has no squeeze, so under a
                // custom ink (which drops the hover ink) a touch, which never hovers, would get
                // no answer at all: the press still brightens the glyph.
                press_color = Some(variant_hover_ink.unwrap_or(t.colors.foreground));
            }
        }
        let mut ring = Vec::new();
        if self.ring {
            ring.push(rune::Shadow {
                x: 0.0,
                y: 0.0,
                blur: 0.0,
                spread: 2.0,
                color: t.colors.ring,
                inset: false,
            });
        }
        v = shadows(v, &[ring, look.shadow].concat());
        let ink = |el: El| match look.hover_ink {
            Some(c) if live => el.color(look.ink).group_color(c),
            _ => el.color(look.ink),
        };
        if let (false, Some(_), Some(i)) = (self.show_label, self.loading, self.icon) {
            let glyph = self.glyph.unwrap_or(SLOT);
            let mark = if spinning {
                Spinner::new().size(ICON_SPINNER).decorative().build(t.colors.muted_foreground, false)
            } else {
                ink(icon(i, glyph))
            };
            let swap = if reduced_motion() { Transition::opacity() } else { Transition::scale(0.9) };
            let mark = row().center().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).key(if spinning { "waits" } else { "rests" }).child(mark);
            v = v.child(el().w(glyph).h(glyph).child(mark.transition(swap).transition_motion(quick(t), quick(t))));
            self.loading = None;
            self.icon = None;
        }
        match (self.loading, self.leading) {
            (Some(_), lead) => {
                let slot = row().w(SLOT).h(SLOT).center().a11y_hidden();
                v = v.child(if spinning {
                    slot.child(Spinner::new().size(SLOT).decorative().build(look.ink, false))
                } else {
                    match lead {
                        Some(lead) => slot.child(lead),
                        None => slot,
                    }
                });
            }
            (None, Some(lead)) => v = v.child(lead),
            (None, None) => {}
        }
        if let Some(i) = self.icon {
            v = v.child(ink(icon(i, self.glyph.unwrap_or(16.0))));
        }
        let gives_way = self.trailing.is_some() || self.cut;
        if self.show_label {
            let label = ink(text(self.label.clone()).font(font));
            // Beside a trailing element the label gives way first, cut with "…".
            let label = match (self.wrap, gives_way) {
                (true, _) => label.wrap_anywhere().shrink().min_w(0.0),
                (false, true) => label.shrink().truncate().min_w(0.0),
                (false, false) => label,
            };
            v = v.child(if look.hover_underline && (live || underline_at_rest) {
                // `underline-offset-4`: a 1 px rule at the foot of the 20 px line, 4 px under the
                // baseline, out of flow so the button keeps its size.
                let rule = el().pin(Some(0.0), None, Some(0.0), Some(0.0)).h(1.0).fill(look.ink).a11y_hidden();
                let rule = if underline_at_rest { rule } else { rule.group_opacity(0.0, 1.0) };
                el().a11y_hidden().child(label).child(rule)
            } else {
                label
            });
        }
        if let Some(trailing) = self.trailing {
            v = v.child(trailing);
        }
        // The interactive element: the drawing itself, or the hit box around it with its focus
        // ring drawn back at the drawing's edge.
        // Only a square is wrapped, so the drawing is `h`×`h`.
        let mut e = match slop {
            Some(d) => hit_area(v, h, h, h + 2.0 * d, h + 2.0 * d).focus_ring(2.0, -d, t.colors.focus_ring).focus_ring_radius(radius + 2.0),
            // `focus-visible:ring-2 ring-focus-ring`: one 2 px ring, no offset (FOCUS_RING_CLASS).
            None => v.focus_ring(2.0, 0.0, t.colors.focus_ring),
        };
        e = e.role(self.role).label(self.label).focusable(live).disabled(self.disabled);
        if hover_group {
            e = if pointer_only { e.hover_group_pointer() } else { e.hover_group() };
        }
        if let Some(c) = press_color {
            e = e.press_color(c);
        }
        if live && look.press_scale {
            // `transition-[scale] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)]`.
            e = e.press_scale(PRESS_SCALE).press_motion(quick(t), quick(t));
        }
        if self.pin == ButtonPin::Pressed && look.press_scale && live {
            e = e.scale(PRESS_SCALE);
        }
        if self.disabled && look.disabled_opacity < 1.0 {
            e = e.opacity(look.disabled_opacity);
        }
        if settling {
            e = e.opacity(SETTLING_OPACITY);
        }
        e
    }
}

#[cfg(test)]
#[path = "button_tests.rs"]
mod tests;
