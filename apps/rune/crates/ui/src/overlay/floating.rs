//! Surfaces anchored to a trigger: `Popover` (`components/ui/popover.tsx`), `HoverCard`
//! (`hover-card.tsx`) and `Tooltip` (`tooltip.tsx`). Each sits `gap` points off its trigger on
//! the side and alignment of its [`Placement`], flips to the other side when it doesn't fit
//! and stays 8 points inside the window (Rune's `El::anchored`).
//!
//! A popover is modal in Rune's sense (it holds focus; Escape and a press outside close it) and
//! joins the back stack. A tooltip and a hover card follow the pointer and keyboard focus: they
//! open once the pointer has rested on their trigger for their wait, or at once when the
//! trigger (or something in it) takes keyboard focus, and never join the back stack. A tooltip
//! opened within 300 ms of another closing skips the wait and the scale (Radix's
//! `skipDelayDuration`). A hover card stays open while the pointer is over the card, and closes
//! 300 ms after the pointer leaves both. Escape on a focused trigger dismisses either, and a
//! press on a tooltip's trigger dismisses the tooltip, until the pointer and focus leave it.
//!
//! Every surface grows in from its trigger's side ([`super::OverlayMotion`]).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use rune::{Align, El, Side, Tx, col, row, text};
use theme::Tokens;

use super::{Close, OverlayMotion, animate, grow, placement_anchor, popover_surface};
use crate::type_::TEXT_SM;

/// The radius of a popover and a hover card: the menus' 12 with their 4 px of padding.
pub const SURFACE_RADIUS: f32 = 12.0;
/// A tooltip's pill keeps its tighter 8.
pub const TOOLTIP_RADIUS: f32 = 8.0;
/// A tooltip opened this soon after another closed opens at once (`skipDelayDuration`).
pub const SKIP_DELAY: f64 = 0.3;
/// How long a hover card stays once the pointer leaves its trigger and card (`closeDelay`).
pub const HOVER_CARD_CLOSE: Duration = Duration::from_millis(300);

/// Where a surface sits relative to its trigger (Radix's `side` and `align`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Placement {
    Top,
    TopStart,
    TopEnd,
    #[default]
    Bottom,
    BottomStart,
    BottomEnd,
    Left,
    LeftStart,
    Right,
    RightStart,
    RightEnd,
}

impl Placement {
    pub(crate) fn split(self) -> (Side, Align) {
        match self {
            Placement::Top => (Side::Top, Align::Center),
            Placement::TopStart => (Side::Top, Align::Start),
            Placement::TopEnd => (Side::Top, Align::End),
            Placement::Bottom => (Side::Bottom, Align::Center),
            Placement::BottomStart => (Side::Bottom, Align::Start),
            Placement::BottomEnd => (Side::Bottom, Align::End),
            Placement::Left => (Side::Left, Align::Center),
            Placement::LeftStart => (Side::Left, Align::Start),
            Placement::Right => (Side::Right, Align::Center),
            Placement::RightStart => (Side::Right, Align::Start),
            Placement::RightEnd => (Side::Right, Align::End),
        }
    }
}

/// The key suffix of a context menu's press point: a 0×0 element at the press (`at_point`,
/// `Menu::at`).
const POINT: &str = "-point";

/// Anchors `surface` to the element keyed `anchor`. Above or below, a surface longer than the
/// room left is cut to fit (a long list scrolls); beside, it only flips.
///
/// A surface at a press point goes as Radix's `ContextMenu` does (`side="right"`,
/// `align="start"`): right of the point, its top on it, flipped left when it does not fit, and
/// shifted up to stay inside the window. Below the point, a menu taller than the room under it
/// and over it ran past the window's bottom edge, its last items out of reach (QA 2026-12-20,
/// a chat row's menu).
pub(crate) fn anchor(surface: El, anchor: &str, placement: Placement, gap: f32) -> El {
    let placement = if anchor.ends_with(POINT) && placement == Placement::BottomStart { Placement::RightStart } else { placement };
    let (side, align) = placement.split();
    let e = if matches!(side, Side::Top | Side::Bottom) {
        surface.anchored_fit(anchor, side, align, gap)
    } else {
        surface.anchored(anchor, side, align, gap)
    };
    e.anchored_round()
}

/// Mounts `surface` at a window point (a context menu's press), below and after it, flipped and
/// kept inside the window like any anchored surface. The point is keyed `{key}-point`.
pub fn at_point(key: &str, p: rune::PointerPress, surface: El, layer: &mut Vec<El>) {
    let point = format!("{key}{POINT}");
    layer.push(rune::el().key(point.clone()).absolute(p.x, p.y).size(0.0, 0.0));
    layer.push(anchor(surface, &point, Placement::BottomStart, 0.0));
}

/// Layers `surface` on the element keyed `anchor_key`, `gap` points off it at `placement`: a
/// popover a button opened, which has no press point to sit at.
pub fn at_anchor(anchor_key: &str, placement: Placement, gap: f32, surface: El, layer: &mut Vec<El>) {
    layer.push(anchor(surface, anchor_key, placement, gap));
}

/// `Popover::new("find").trigger(button).child(body).open(..).on_close(..).build(t, &mut layer)`
/// returns the trigger wrapped in its anchor (`{key}-trigger`); the surface is keyed
/// `{key}-content`.
pub struct Popover {
    key: String,
    trigger: El,
    label: Option<String>,
    body: Vec<El>,
    open: bool,
    placement: Placement,
    width: f32,
    padding: f32,
    end_at: Option<f32>,
    close: Option<Close>,
}

impl Popover {
    pub fn new(key: impl Into<String>, trigger: El) -> Popover {
        Popover {
            key: key.into(),
            trigger,
            label: None,
            body: Vec::new(),
            open: false,
            placement: Placement::Bottom,
            width: 288.0,
            padding: 16.0,
            end_at: None,
            close: None,
        }
    }
    /// The accessible name of the surface.
    pub fn label(mut self, l: impl Into<String>) -> Self {
        self.label = Some(l.into());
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
    pub fn placement(mut self, p: Placement) -> Self {
        self.placement = p;
        self
    }
    /// `w-72` (288) by default.
    pub fn width(mut self, w: f32) -> Self {
        self.width = w;
        self
    }
    /// `p-4` (16) by default; 0 lets a search band draw edge to edge.
    pub fn padding(mut self, p: f32) -> Self {
        self.padding = p;
        self
    }
    /// Takes `x` of the window for the trigger's right edge, for a surface that stays in place
    /// while what it changes moves its trigger.
    pub fn end_at(mut self, x: Option<f32>) -> Self {
        self.end_at = x;
        self
    }
    pub fn on_close<S: 'static>(mut self, f: impl Fn(&mut S) + Clone + 'static) -> Self {
        self.close = Some(Close::new(f));
        self
    }

    pub fn build(self, t: &Tokens, layer: &mut Vec<El>) -> El {
        let anchor_key = format!("{}-trigger", self.key);
        let trigger = row().key(anchor_key.clone()).child(self.trigger.expanded(self.open));
        let (Some(close), true) = (self.close, self.open) else { return trigger };
        let mut surface = col()
            .key(format!("{}-content", self.key))
            .role("dialog")
            .w(self.width)
            .padding(self.padding + 1.0)
            .focus_return(&anchor_key)
            .children(self.body);
        if let Some(l) = self.label {
            surface = surface.label(l);
        }
        let grow = OverlayMotion::Popper { anchor: placement_anchor(self.placement) };
        let surface = close.surface(animate(popover_surface(t, surface, SURFACE_RADIUS), grow, t));
        let held = self.end_at.and_then(|x| rune::memo::window_layout_with(&anchor_key, |[_, y, _, h]| (y, h)).map(|(y, h)| (x, y, h)));
        if let Some((x, y, h)) = held {
            let point = format!("{}-end", self.key);
            layer.push(rune::el().key(point.clone()).absolute(x, y).size(0.0, h));
            layer.push(anchor(surface, &point, self.placement, 4.0));
        } else {
            layer.push(anchor(surface, &anchor_key, self.placement, 4.0));
        }
        trigger
    }

    /// The open surface anchored to an element another view already drew, as [`Menu`](super::Menu)'s
    /// `overlay` does for a menu whose state lives above the trigger's view. Escape and a press
    /// outside close it through `on_close`, and focus returns to `anchor_to`.
    pub fn overlay(self, t: &Tokens, layer: &mut Vec<El>, anchor_to: &str) {
        if !self.open {
            return;
        }
        let Some(close) = self.close else { return };
        let mut surface = col()
            .key(format!("{}-content", self.key))
            .role("dialog")
            .w(self.width)
            .padding(self.padding + 1.0)
            .focus_return(anchor_to)
            .children(self.body);
        if let Some(l) = self.label {
            surface = surface.label(l);
        }
        let surface = grow(popover_surface(t, surface, 6.0), self.placement, t);
        layer.push(anchor(close.surface(surface), anchor_to, self.placement, 4.0));
    }
}

/// What a tooltip or hover card knows of its trigger between frames: whether the pointer rests
/// on the trigger or the card, whether the trigger holds keyboard focus, and when a deferred
/// enter was asked for.
#[derive(Clone, Copy, Debug, Default)]
struct HoverState {
    trigger: bool,
    card: bool,
    focus: bool,
    /// The clock time an enter was deferred at; the enter that comes back after the wait opens.
    pending_at: Option<f64>,
    /// Opened inside the skip-delay window: it fades without the scale.
    warm: bool,
    /// Dismissed by a press on the trigger or by Escape (WCAG 1.4.13): stays shut until the
    /// pointer and keyboard focus have both left the trigger.
    suppressed: bool,
    open: bool,
}

impl HoverState {
    fn wants_open(&self) -> bool {
        !self.suppressed && (self.trigger || self.card || self.focus)
    }

    /// The pointer and focus have both left: a dismissal ends, so the next visit opens again.
    fn release(&mut self) {
        if !self.trigger && !self.focus {
            self.suppressed = false;
        }
    }
}

/// The window in which an enter counts as the one Rune hands back after the deferred wait. A
/// pending enter cancelled by a leave, a press or a blur is dropped without a `false`, so its
/// stamp goes stale; an enter long after the wait is a fresh visit that starts a new wait.
fn waited(pending: Option<f64>, now: f64, wait: f64) -> bool {
    pending.is_some_and(|at| {
        let d = now - at;
        d >= wait - 0.002 && d <= wait + 0.05
    })
}

thread_local! {
    static HOVER: RefCell<HashMap<String, HoverState>> = RefCell::new(HashMap::new());
    /// When the last tooltip closed, on the app's clock.
    static TIP_CLOSED_AT: std::cell::Cell<Option<f64>> = const { std::cell::Cell::new(None) };
}

fn hover_state<R>(key: &str, f: impl FnOnce(&mut HoverState) -> R) -> R {
    HOVER.with(|m| f(m.borrow_mut().entry(key.to_owned()).or_default()))
}

/// Whether tooltip `key` opened inside the skip-delay window (it then fades without scaling).
fn opened_warm(key: &str) -> bool {
    HOVER.with(|m| m.borrow().get(key).is_some_and(|s| s.warm))
}

/// Settles `key`'s open state after a change and tells the app when it flips. A tooltip that
/// closes stamps the skip-delay clock.
fn settle<S>(key: &str, tooltip: bool, s: &mut S, tx: &Tx, set: &dyn Fn(&mut S, bool)) {
    let (was, now) = hover_state(key, |h| {
        let was = h.open;
        h.open = h.wants_open();
        if !h.open {
            h.warm = false;
        }
        (was, h.open)
    });
    if was && !now && tooltip {
        TIP_CLOSED_AT.with(|c| c.set(Some(tx.clock())));
    }
    // Told every time, not only on a flip: the app may have closed it in between (Escape).
    set(s, now);
}

type Setter<S> = Rc<dyn Fn(&mut S, bool)>;

/// The trigger of a tooltip or hover card, returned inside its anchor row keyed `anchor_key`:
/// the pointer resting on it for `enter` opens, as does keyboard focus landing in it; the
/// pointer leaving (after `leave`) or focus leaving closes. A tooltip trigger skips `enter`
/// inside the skip-delay window. Escape while the trigger holds focus dismisses the surface, and
/// a press on a tooltip's trigger does too (Radix closes on pointerdown); either keeps it shut
/// until the pointer and focus have left the trigger.
fn hover_trigger<S: 'static>(key: &str, anchor_key: String, trigger: El, enter: Duration, leave: Duration, tooltip: bool, set: Setter<S>) -> El {
    let k = key.to_owned();
    let on_focus = set.clone();
    let on_escape = set.clone();
    let on_down = set.clone();
    let wait = enter.as_secs_f64();
    // The trigger reports at once (a millisecond is the least `hover_delays` keeps) and asks
    // Rune to come back after the wait, unless a tooltip closed a moment ago.
    let trigger = trigger
        .hover_delays(Duration::from_millis(1), leave)
        .on_hover_change(move |s: &mut S, inside, tx: &mut Tx| {
            let now = tx.clock();
            if inside {
                let pending = hover_state(&k, |h| h.pending_at);
                let warm = tooltip && TIP_CLOSED_AT.with(|c| c.get()).is_some_and(|at| now - at < SKIP_DELAY);
                if !waited(pending, now, wait) && !warm && wait > 0.001 {
                    hover_state(&k, |h| h.pending_at = Some(now));
                    tx.defer_hover_enter(enter);
                    return;
                }
                hover_state(&k, |h| {
                    h.pending_at = None;
                    h.trigger = true;
                    h.warm = h.warm || (warm && !h.open);
                });
            } else {
                hover_state(&k, |h| {
                    h.pending_at = None;
                    h.trigger = false;
                    h.release();
                });
            }
            settle(&k, tooltip, s, tx, &*set);
        })
        .chain_on_focus_within_change({
            let k = key.to_owned();
            move |s: &mut S, focused, tx: &mut Tx| {
                let keyboard = focused && tx.focus_visible();
                hover_state(&k, |h| {
                    h.focus = keyboard;
                    if !focused {
                        h.release();
                    }
                });
                settle(&k, tooltip, s, tx, &*on_focus);
            }
        })
        .chain_on_key({
            let k = key.to_owned();
            move |s: &mut S, ev: &rune::KeyEvent, tx: &mut Tx| {
                if ev.key != rune::Key::Escape || !hover_state(&k, |h| h.open) {
                    return false;
                }
                hover_state(&k, |h| h.suppressed = true);
                settle(&k, tooltip, s, tx, &*on_escape);
                true
            }
        });
    let mut anchor = row().key(anchor_key).child(trigger);
    if tooltip {
        // A window-wide observer: it neither takes the press nor stops the trigger's own.
        let k = key.to_owned();
        anchor = anchor.on_any_press(move |s: &mut S, _, p: rune::PointerEvent, tx: &mut Tx| {
            let on_trigger = p.x >= 0.0 && p.y >= 0.0 && p.x <= p.w && p.y <= p.h;
            if !on_trigger {
                return;
            }
            hover_state(&k, |h| {
                h.pending_at = None;
                h.suppressed = true;
            });
            settle(&k, tooltip, s, tx, &*on_down);
        });
    }
    anchor
}

/// A hover card's surface: the pointer over it keeps the card open, and leaving it closes the
/// card after [`HOVER_CARD_CLOSE`] unless the pointer went back to the trigger.
fn hover_card_surface<S: 'static>(key: &str, card: El, set: Setter<S>) -> El {
    let k = key.to_owned();
    card.hover_delays(Duration::ZERO, HOVER_CARD_CLOSE).on_hover_change(move |s: &mut S, inside, tx: &mut Tx| {
        hover_state(&k, |h| h.card = inside);
        settle(&k, false, s, tx, &*set);
    })
}

/// `Tooltip::new("split", button, "Split terminal").open(s.tip).on_toggle(|s, on| s.tip = on)
/// .build(t, &mut layer)`: 14 px text in a popover pill, 4 points off its trigger, after
/// `--tt-delay` (at once within 300 ms of another tooltip closing, or on keyboard focus). The
/// tooltip's text always describes its trigger, shown or not.
pub struct Tooltip {
    key: String,
    trigger: El,
    text: String,
    open: bool,
    placement: Placement,
    toggle: Option<Box<dyn FnOnce(&str, String, El, Duration) -> El>>,
}

impl Tooltip {
    pub fn new(key: impl Into<String>, trigger: El, text: impl Into<String>) -> Tooltip {
        Tooltip { key: key.into(), trigger, text: text.into(), open: false, placement: Placement::Top, toggle: None }
    }
    pub fn open(mut self, o: bool) -> Self {
        self.open = o;
        self
    }
    pub fn placement(mut self, p: Placement) -> Self {
        self.placement = p;
        self
    }
    /// Called with true once the pointer has rested on the trigger for `--tt-delay` (or at once
    /// inside the skip-delay window, or when the trigger takes keyboard focus), and with false
    /// when the pointer and focus have left.
    pub fn on_toggle<S: 'static>(mut self, f: impl Fn(&mut S, bool) + 'static) -> Self {
        let set: Setter<S> = Rc::new(f);
        self.toggle = Some(Box::new(move |key, anchor_key, e, enter| hover_trigger(key, anchor_key, e, enter, Duration::ZERO, true, set)));
        self
    }

    pub fn build(self, t: &Tokens, layer: &mut Vec<El>) -> El {
        let anchor_key = format!("{}-trigger", self.key);
        let delay = Duration::from_secs_f32(t.numbers.tt_delay / 1000.0);
        let trigger = self.trigger.description(self.text.clone());
        let trigger = match self.toggle {
            Some(toggle) => toggle(&self.key, anchor_key.clone(), trigger, delay),
            None => row().key(anchor_key.clone()).child(trigger),
        };
        if !self.open {
            return trigger;
        }
        let c = &t.colors;
        let pill = row()
            .key(format!("{}-tooltip", self.key))
            .role("tooltip")
            .label(self.text.clone())
            .px(13.0)
            .py(7.0)
            .child(text(self.text).font(TEXT_SM).color(c.popover_foreground).a11y_hidden());
        let grow = OverlayMotion::Tooltip { anchor: placement_anchor(self.placement), warm: opened_warm(&self.key) };
        let pill = animate(popover_surface(t, pill, TOOLTIP_RADIUS), grow, t);
        layer.push(anchor(pill, &anchor_key, self.placement, 4.0));
        trigger
    }
}

type HoverWire = Box<dyn FnOnce(&str, String, El, Option<El>) -> (El, Option<El>)>;

/// `HoverCard::new("branch", link).child(body).open(..).on_toggle(..).build(t, &mut layer)`: a
/// 256 px popover card under its trigger, 16 px in, opening after 120 ms (or on keyboard focus)
/// and closing 300 ms after the pointer leaves both the trigger and the card.
pub struct HoverCard {
    key: String,
    trigger: El,
    body: Vec<El>,
    open: bool,
    placement: Placement,
    toggle: Option<HoverWire>,
}

impl HoverCard {
    pub fn new(key: impl Into<String>, trigger: El) -> HoverCard {
        HoverCard { key: key.into(), trigger, body: Vec::new(), open: false, placement: Placement::Bottom, toggle: None }
    }
    pub fn child(mut self, e: El) -> Self {
        self.body.push(e);
        self
    }
    pub fn open(mut self, o: bool) -> Self {
        self.open = o;
        self
    }
    pub fn placement(mut self, p: Placement) -> Self {
        self.placement = p;
        self
    }
    pub fn on_toggle<S: 'static>(mut self, f: impl Fn(&mut S, bool) + 'static) -> Self {
        let set: Setter<S> = Rc::new(f);
        self.toggle = Some(Box::new(move |key, anchor_key, trigger, card| {
            let card = card.map(|c| hover_card_surface(key, c, set.clone()));
            (hover_trigger(key, anchor_key, trigger, Duration::from_millis(120), HOVER_CARD_CLOSE, false, set), card)
        }));
        self
    }

    pub fn build(self, t: &Tokens, layer: &mut Vec<El>) -> El {
        let anchor_key = format!("{}-trigger", self.key);
        if !self.open {
            // A card removed under the pointer never hears its leave; it must not hold the
            // next one open.
            HOVER.with(|m| {
                if let Some(h) = m.borrow_mut().get_mut(&self.key) {
                    h.card = false;
                }
            });
        }
        let card = self.open.then(|| {
            let card = col().key(format!("{}-card", self.key)).w(256.0).padding(17.0).gap(2.0).children(self.body);
            let grow = OverlayMotion::Popper { anchor: placement_anchor(self.placement) };
            animate(popover_surface(t, card, SURFACE_RADIUS), grow, t)
        });
        let (trigger, card) = match self.toggle {
            Some(wire) => wire(&self.key, anchor_key.clone(), self.trigger, card),
            None => (row().key(anchor_key.clone()).child(self.trigger), card),
        };
        if let Some(card) = card {
            layer.push(anchor(card, &anchor_key, self.placement, 4.0));
        }
        trigger
    }
}
