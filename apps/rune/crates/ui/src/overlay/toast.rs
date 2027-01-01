//! Toasts (`components/ui/sonner.tsx`): a bottom-right stack, [`INSET`] in from the window edges
//! (the app insets it further past the tool strip and a docked composer), at most four on
//! screen, newest at the bottom, each 356 px wide on `bg-card` with a close button, dismissed
//! after four seconds, or six for an error or a toast with an action. The phone shell keeps the stack expanded, as here;
//! the desktop collapses a stack of toasts into sonner's pile (the newest toast whole, the
//! older ones peeking out above it) and spreads it while the pointer rests on it
//! ([`Toasts::build_stacked`]). Like sonner, a toast's clock stops while the pointer rests on
//! the stack and while the page or window is hidden.

use crate::glass::Float as _;
use rune::{El, Transition, col, el, icon, row, text};
use theme::Tokens;

use crate::paint::shadows;
use crate::type_::sans;
use crate::{Button, ButtonSize, ButtonVariant, Spinner};

/// How long a toast stays, in seconds (`duration={4000}`).
pub const DURATION: f64 = 4.0;
/// How long an error toast, or a toast with an action, stays: long enough to read a long error
/// or reach its button.
pub const LONG_DURATION: f64 = 6.0;
/// The region's inset from the right and bottom edges of what holds it (`right-4 bottom-4`).
/// A toast enters with a fade and an 8 px rise (`OverlayMotion::Toast`), a fade alone under
/// reduced motion.
pub const INSET: f32 = 16.0;
/// Toasts on screen at once (`visibleToasts={4}`); the rest wait their turn.
pub const VISIBLE: usize = 4;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToastKind {
    #[default]
    Message,
    Success,
    Error,
    Warning,
    Info,
    /// `toast.loading`: a spinner in the icon slot, for work that is still running.
    Loading,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Toast {
    pub id: u64,
    pub kind: ToastKind,
    pub title: String,
    pub description: Option<String>,
    /// An action button's label (`action: { label }`); the app handles its press.
    pub action: Option<String>,
    /// A cancel button's label (`cancel: { label }`), drawn before the action; the app handles
    /// its press.
    pub cancel: Option<String>,
    /// When it leaves, in the app's clock seconds; None while it waits off screen or before
    /// its clock starts (it is held, or it was raised while the clocks were). Its clock starts
    /// once it shows and the stack is not held.
    pub until: Option<f64>,
    /// No timer (`duration: Infinity`): it stays until closed or its action runs.
    pub sticky: bool,
    /// Seconds it stays once shown (`duration`): [`DURATION`], or [`LONG_DURATION`] for an error
    /// or a toast with an action, unless set.
    pub duration: f64,
}

/// How far above the window's bottom a composer's bottom edge can sit and still count as docked
/// under the stack.
const DOCK_REACH: f32 = 200.0;
/// The room between a docked composer's top edge and the stack above it.
const COMPOSER_GAP: f32 = 8.0;

/// The stack's `[right, bottom]` inset in a `window` (`[w, h]`), `right` in from its right edge
/// (past the tool strip), clear of the `blockers` (window rects `[x, y, w, h]`, the composers
/// drawn): one docked under the stack's column lifts the stack to [`COMPOSER_GAP`] above its top,
/// so the toasts never cover its Send, agent selector or connectors. A blocker that fills the
/// window lifts it no higher than the middle.
pub fn inset_clear_of(window: [f32; 2], right: f32, blockers: &[[f32; 4]]) -> [f32; 2] {
    let [w, h] = window;
    let (left_edge, right_edge) = (w - right - WIDTH, w - right);
    let mut bottom = INSET;
    for &[x, y, bw, bh] in blockers {
        let under = x < right_edge && x + bw > left_edge;
        let docked = y + bh > h - DOCK_REACH;
        if under && docked {
            bottom = bottom.max(h - y + COMPOSER_GAP);
        }
    }
    [right, bottom.min((h / 2.0).max(INSET))]
}

/// Older toasts that peek out above a collapsed pile (`visibleToasts` 4: the newest and three).
pub const PEEKS: usize = 3;
/// How far each older toast of a collapsed pile sits above the one in front of it (sonner's
/// `--gap`), and the part of it that shows once its scale is counted.
pub const GAP: f32 = 14.0;
const PEEK_SHOWN: f32 = 10.0;
/// A toast's width (`--width: 356px`).
pub const WIDTH: f32 = 356.0;

/// The longest label of a button that a phone's toast has room for beside its words. A longer one,
/// or two of them, stand under the words.
const BESIDE: usize = 9;

/// The `k`th older toast of a collapsed pile: a card behind the newest, scaled down 5 % for each
/// place and lifted so a sliver of it shows above. It carries none of the toast, as sonner hides
/// its content while collapsed. It slides out from behind the card in front of it as the pile
/// collapses or grows (250 ms on `--ease-smooth-out`), and shows at once under reduced motion.
fn peek(t: &Tokens, k: usize) -> El {
    let c = &t.colors;
    let scale = 1.0 - 0.05 * k as f32;
    let width = WIDTH * scale;
    let shown = PEEK_SHOWN * k as f32;
    el().key(format!("toast-peek-{k}"))
        .a11y_hidden()
        .absolute((WIDTH - width) / 2.0, -shown)
        .size(width, shown + GAP)
        .radius(8.0)
        .fill(c.card)
        .border(1.0, c.border)
        .paint_order(-(k as i16))
        .transition(peek_transition())
        .transition_motion(super::layout_curve(t), super::layout_curve(t))
        .frame_motion(super::layout_curve(t))
}

/// A peek enters from the place of the card in front of it: down one sliver and 5 % wider.
fn peek_transition() -> Transition {
    if crate::motion::reduced_motion() {
        return Transition::none();
    }
    Transition::offset(0.0, PEEK_SHOWN).combined(Transition::scale(1.0 / 0.95)).combined(Transition::opacity())
}

/// Why a toast's clock is stopped, as sonner's timer pauses: the pointer rests on the stack
/// (`expanded` there) or the page/window is hidden (`document.hidden`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hold {
    /// The page or window is off screen.
    Hidden = 1,
    /// The pointer rests on the toast stack.
    Pointer = 2,
}

/// The toasts raised and not yet gone, oldest first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Toasts {
    list: Vec<Toast>,
    next: u64,
    /// The [`Hold`] reasons in force, as bits.
    holds: u8,
    /// When the clocks stopped; None while they run.
    paused_at: Option<f64>,
}

impl Toasts {
    /// Raises a toast at clock time `now`; returns its id.
    pub fn push(&mut self, now: f64, kind: ToastKind, title: impl Into<String>, description: Option<&str>) -> u64 {
        self.next += 1;
        let duration = if kind == ToastKind::Error { LONG_DURATION } else { DURATION };
        self.list.push(Toast {
            id: self.next,
            kind,
            title: title.into(),
            description: description.map(str::to_owned),
            action: None,
            cancel: None,
            until: None,
            sticky: false,
            duration,
        });
        self.settle(now);
        self.next
    }

    /// Stops the clocks of toasts off screen and starts those of toasts just shown.
    fn settle(&mut self, now: f64) {
        let waiting = self.list.len().saturating_sub(VISIBLE);
        let paused = self.paused_at.is_some();
        for (i, t) in self.list.iter_mut().enumerate() {
            if i < waiting || t.sticky {
                t.until = None;
            } else if t.until.is_none() && !paused {
                t.until = Some(now + t.duration);
            }
        }
    }

    /// Holds (`held`) or releases one reason to stop the clocks. The first hold freezes every
    /// shown toast's remaining time; the last release gives it back from `now`.
    pub fn hold(&mut self, why: Hold, held: bool, now: f64) {
        let was_paused = self.paused_at.is_some();
        if held {
            self.holds |= why as u8;
        } else {
            self.holds &= !(why as u8);
        }
        if self.holds != 0 {
            if !was_paused {
                self.paused_at = Some(now);
            }
            return;
        }
        let Some(start) = self.paused_at.take() else { return };
        let held_for = (now - start).max(0.0);
        for t in &mut self.list {
            if let Some(until) = &mut t.until {
                *until += held_for;
            }
        }
        self.settle(now);
    }

    /// Whether the clocks are stopped right now.
    pub fn paused(&self) -> bool {
        self.paused_at.is_some()
    }

    /// Toast `id` stays `seconds` once shown (`duration`), counted from `now` if it shows.
    pub fn lasts(&mut self, id: u64, seconds: f64, now: f64) {
        let base = self.paused_at.unwrap_or(now);
        if let Some(t) = self.list.iter_mut().find(|t| t.id == id) {
            t.duration = seconds;
            if t.until.is_some() {
                t.until = Some(base + seconds);
            }
        }
    }

    /// Keeps toast `id` until it is closed (`duration: Number.POSITIVE_INFINITY`).
    pub fn stick(&mut self, id: u64) {
        if let Some(t) = self.list.iter_mut().find(|t| t.id == id) {
            t.sticky = true;
            t.until = None;
        }
    }

    /// Replaces toast `id`'s words in place (sonner's `toast(…, { id })` on a live id): it keeps
    /// its place in the stack and its clock.
    pub fn update(&mut self, id: u64, title: impl Into<String>, description: Option<&str>) {
        if let Some(t) = self.list.iter_mut().find(|t| t.id == id) {
            t.title = title.into();
            t.description = description.map(str::to_owned);
        }
    }

    /// Gives toast `id` an action button. A toast on the default time stays [`LONG_DURATION`]
    /// instead, so the button can be reached; a time set with [`Toasts::lasts`] stands.
    pub fn action(&mut self, id: u64, label: impl Into<String>) {
        if let Some(t) = self.list.iter_mut().find(|t| t.id == id) {
            t.action = Some(label.into());
            if t.duration == DURATION {
                t.duration = LONG_DURATION;
                if let Some(until) = &mut t.until {
                    *until += LONG_DURATION - DURATION;
                }
            }
        }
    }

    /// Gives toast `id` a cancel button.
    pub fn cancel(&mut self, id: u64, label: impl Into<String>) {
        if let Some(t) = self.list.iter_mut().find(|t| t.id == id) {
            t.cancel = Some(label.into());
        }
    }

    /// Whether toast `id` is still in the stack.
    pub fn contains(&self, id: u64) -> bool {
        self.list.iter().any(|t| t.id == id)
    }

    /// Closes toast `id`. A toast that moves on screen in its place starts its clock at the
    /// next [`Toasts::expire`].
    pub fn dismiss(&mut self, id: u64) {
        self.list.retain(|t| t.id != id);
        let waiting = self.list.len().saturating_sub(VISIBLE);
        for t in &mut self.list[..waiting] {
            t.until = None;
        }
    }

    /// Drops the toasts whose time is up; true when any left. A waiting toast's clock starts
    /// only once it is on screen, and a held stack keeps every clock where it was.
    pub fn expire(&mut self, now: f64) -> bool {
        if self.paused_at.is_some() {
            return false;
        }
        self.settle(now);
        let before = self.list.len();
        self.list.retain(|t| t.until.is_none_or(|until| until > now));
        self.settle(now);
        self.list.len() != before
    }

    /// The toasts on screen, oldest first.
    pub fn visible(&self) -> &[Toast] {
        &self.list[self.list.len().saturating_sub(VISIBLE)..]
    }

    /// The soonest a shown toast leaves, for `Tx::wake_at`; nothing while the clocks are held
    /// (leaving the stack or showing the page wakes the poll).
    pub fn next_expiry(&self) -> Option<f64> {
        if self.paused_at.is_some() {
            return None;
        }
        self.visible().iter().filter_map(|t| t.until).min_by(f64::total_cmp)
    }

    /// The region keyed `toaster`, bottom-right; push it into the overlay layer. `close` builds
    /// each close button's handler from the toast's id.
    pub fn build<S: 'static>(&self, t: &Tokens, close: impl Fn(u64) -> Box<dyn Fn(&mut S)>) -> El {
        self.build_with_action(t, close, |_| None)
    }

    /// [`Toasts::build`], with `action` giving each action button's handler (`action.onClick`).
    pub fn build_with_action<S: 'static>(
        &self,
        t: &Tokens,
        close: impl Fn(u64) -> Box<dyn Fn(&mut S)>,
        action: impl Fn(u64) -> Option<Box<dyn Fn(&mut S)>>,
    ) -> El {
        self.build_with_actions(t, close, action, |_| None)
    }

    /// [`Toasts::build_with_action`], with `cancel` giving each cancel button's handler
    /// (`cancel.onClick`). The stack stays spread, as on the phone shell (`expand`).
    pub fn build_with_actions<S: 'static>(
        &self,
        t: &Tokens,
        close: impl Fn(u64) -> Box<dyn Fn(&mut S)>,
        action: impl Fn(u64) -> Option<Box<dyn Fn(&mut S)>>,
        cancel: impl Fn(u64) -> Option<Box<dyn Fn(&mut S)>>,
    ) -> El {
        self.build_stacked(t, false, close, action, cancel)
    }

    /// Whether the pointer rests on the stack: sonner's `expanded`.
    pub fn expanded(&self) -> bool {
        self.holds & Hold::Pointer as u8 != 0
    }

    /// [`Toasts::build_with_actions`]. With `collapse` (the desktop's sonner default, where the
    /// phone shell sets `expand`), a stack of two or more shows only its newest toast, and up to
    /// three older ones peek out above it, each narrower by 5 % and 14 px higher, until the
    /// pointer rests on the stack and it spreads. The older toasts' buttons wait for that, as in
    /// sonner.
    pub fn build_stacked<S: 'static>(
        &self,
        t: &Tokens,
        collapse: bool,
        close: impl Fn(u64) -> Box<dyn Fn(&mut S)>,
        action: impl Fn(u64) -> Option<Box<dyn Fn(&mut S)>>,
        cancel: impl Fn(u64) -> Option<Box<dyn Fn(&mut S)>>,
    ) -> El {
        self.build_stacked_at(t, collapse, [INSET, INSET], close, action, cancel)
    }

    /// [`Toasts::build_stacked`], the region pinned `inset` (`[right, bottom]`) points in from the
    /// bottom-right of what holds it. This is the one place the stack is positioned: the region
    /// itself is the pinned element, with no wrapper adding its own offset.
    ///
    /// A stack that does not collapse is the phone shell's: words of 15 px, and buttons and a ✕ that
    /// a finger reaches at 44.
    pub fn build_stacked_at<S: 'static>(
        &self,
        t: &Tokens,
        collapse: bool,
        inset: [f32; 2],
        close: impl Fn(u64) -> Box<dyn Fn(&mut S)>,
        action: impl Fn(u64) -> Option<Box<dyn Fn(&mut S)>>,
        cancel: impl Fn(u64) -> Option<Box<dyn Fn(&mut S)>>,
    ) -> El {
        let c = &t.colors;
        let phone = !collapse;
        // A window too narrow for a whole toast gives it what is between its two insets.
        let window = rune::memo::layout_size("overlay-root").map_or(WIDTH + 2.0 * INSET, |[w, _]| w);
        // The app's poll holds the clocks while `toaster` is hovered (sonner's mouseenter and
        // mouseleave). A pointer that leaves onto plain background draws no frame by itself,
        // so the region asks for a poll as it enters and leaves.
        // It draws over every dialog. Rune makes all that is outside the top one inert, and this
        // is exempt, so an Undo works while the sheet it is about is open. A press here leaves the
        // focus, and with it a phone's keyboard, where it is.
        let mut region = col()
            .key("toaster")
            .role("region")
            .label("Notifications")
            .pin(None, None, Some(inset[0]), Some(inset[1]))
            .w(WIDTH.min((window - 2.0 * INSET).max(0.0)))
            .gap(14.0)
            .on_hover_change_any(|_, tx| tx.request_poll())
            .modal_exempt(true)
            .preserve_focus_on_press(true);
        let visible = self.visible();
        let piled = collapse && !self.expanded() && visible.len() > 1;
        let shown = if piled { &visible[visible.len() - 1..] } else { visible };
        if piled {
            let behind = (visible.len() - 1).min(PEEKS);
            for k in (1..=behind).rev() {
                region = region.child(peek(t, k));
            }
        }
        for toast in shown {
            let glyph = match toast.kind {
                ToastKind::Message | ToastKind::Loading => None,
                ToastKind::Success => Some(("CircleCheck", c.foreground)),
                ToastKind::Error => Some(("XCircle", c.foreground)),
                ToastKind::Warning => Some(("AlertTriangle", c.foreground)),
                ToastKind::Info => Some(("Info", c.foreground)),
            };
            let font = |weight: f32| if phone { sans(15.0, weight, 20.0) } else { sans(13.0, weight, 19.5) };
            let mut body = col().grow(1.0).shrink().min_w(0.0).gap(2.0).child(text(toast.title.clone()).font(font(500.0)).color(c.foreground).wrap());
            if let Some(d) = &toast.description {
                body = body.child(text(d.clone()).font(font(400.0)).color(c.muted_foreground).wrap());
            }
            let card = row().key(format!("toast{}", toast.id)).role("status").label(toast.title.clone()).w_full();
            // The room at the end of a phone's is what the ✕ is reached with past its drawing.
            let card = if phone { card.min_h(56.0).pl(16.0).pr(8.0).py(10.0).gap(8.0) } else { card.padding(17.0).gap(6.0) };
            let mut card = card
                .items_center()
                .radius(8.0)
                .float_fill(t, c.card)
                .border(1.0, crate::glass::line(t, c.border))
                // A spreading pile slides its toasts to their places rather than jumping.
                .frame_motion(super::layout_curve(t));
            card = super::animate(card, super::OverlayMotion::Toast, t);
            if let Some((name, ink)) = glyph {
                card = card.child(icon(theme::icons::named(name).expect("bundled icon"), 16.0).color(ink).a11y_hidden());
            } else if toast.kind == ToastKind::Loading {
                card = card.child(Spinner::new().size(16.0).decorative().build(c.muted_foreground, false));
            }
            let button = |label: &str, variant: ButtonVariant, key: &'static str| {
                let size = if phone { ButtonSize::Touch } else { ButtonSize::Xs };
                Button::new(label).variant(variant).size(size).build(t).key(key).shrink_by(0.0).preserve_focus_on_press(true)
            };
            let mut buttons = Vec::new();
            if let Some(label) = &toast.cancel {
                let button = button(label, ButtonVariant::Secondary, "cancel");
                buttons.push(match cancel(toast.id) {
                    Some(press) => button.on_press(press),
                    None => button,
                });
            }
            if let Some(label) = &toast.action {
                let button = button(label, ButtonVariant::Default, "action");
                buttons.push(match action(toast.id) {
                    Some(press) => button.on_press(press),
                    None => button,
                });
            }
            let long = toast.action.as_ref().is_some_and(|label| label.chars().count() > BESIDE);
            card = if phone && (buttons.len() > 1 || long) {
                card.child(body.child(row().key("buttons").w_full().pt(6.0).gap(8.0).flex_wrap().children(buttons)))
            } else {
                card.child(body).children(buttons)
            };
            // The ✕ sits in the card's row, after its buttons: a 28 px ghost button with hover and
            // pressed washes and the focus ring, not a 20 px chip hanging off the corner.
            let x = if phone {
                let glyph = theme::icons::named("X").expect("bundled icon");
                let x = Button::icon_only(glyph, "Close toast", ButtonSize::IconSm).variant(ButtonVariant::Ghost).side(28.0);
                x.reach(crate::pointer::TOUCH_TARGET).build(t).key("close")
            } else {
                super::close_button(t, "Close toast", 28.0)
            };
            card = card.child(x.on_press(close(toast.id)).preserve_focus_on_press(true));
            region = region.child(shadows(card, &t.shadows.elevation_md));
        }
        region
    }
}

#[cfg(test)]
#[path = "toast_tests.rs"]
mod tests;
