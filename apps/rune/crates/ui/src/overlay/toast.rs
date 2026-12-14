//! Toasts (`components/ui/sonner.tsx`): a bottom-right stack, 20 px from the window edges, at
//! most four on screen, newest at the bottom, each 356 px wide on `bg-card` with a close
//! button, dismissed after four seconds. The phone shell keeps the stack expanded, as here;
//! the desktop collapses a stack of toasts into sonner's pile (the newest toast whole, the
//! older ones peeking out above it) and spreads it while the pointer rests on it
//! ([`Toasts::build_stacked`]). Like sonner, a toast's clock stops while the pointer rests on
//! the stack and while the page or window is hidden.

use rune::{El, col, el, icon, row, text};
use theme::Tokens;

use crate::paint::shadows;
use crate::type_::sans;
use crate::{Button, ButtonSize, ButtonVariant, Spinner};

/// How long a toast stays, in seconds (`duration={4000}`).
pub const DURATION: f64 = 4.0;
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
    /// Seconds it stays once shown (`duration`), [`DURATION`] unless set.
    pub duration: f64,
}

/// Older toasts that peek out above a collapsed pile (`visibleToasts` 4: the newest and three).
pub const PEEKS: usize = 3;
/// How far each older toast of a collapsed pile sits above the one in front of it (sonner's
/// `--gap`), and the part of it that shows once its scale is counted.
const GAP: f32 = 14.0;
const PEEK_SHOWN: f32 = 10.0;
const WIDTH: f32 = 356.0;

/// The `k`th older toast of a collapsed pile: a card behind the newest, scaled down 5 % for each
/// place and lifted so a sliver of it shows above. It carries none of the toast, as sonner hides
/// its content while collapsed.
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
        self.list.push(Toast {
            id: self.next,
            kind,
            title: title.into(),
            description: description.map(str::to_owned),
            action: None,
            cancel: None,
            until: None,
            sticky: false,
            duration: DURATION,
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

    /// Gives toast `id` an action button.
    pub fn action(&mut self, id: u64, label: impl Into<String>) {
        if let Some(t) = self.list.iter_mut().find(|t| t.id == id) {
            t.action = Some(label.into());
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
        let c = &t.colors;
        // The app's poll holds the clocks while `toaster` is hovered (sonner's mouseenter and
        // mouseleave). A pointer that leaves onto plain background draws no frame by itself,
        // so the region asks for a poll as it enters and leaves.
        let mut region = col()
            .key("toaster")
            .role("region")
            .label("Notifications")
            .w(356.0)
            .gap(14.0)
            .on_hover_change_any(|_, tx| tx.request_poll());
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
            let mut body = col().grow(1.0).shrink().gap(2.0).child(text(toast.title.clone()).font(sans(13.0, 500.0, 19.5)).color(c.foreground).wrap());
            if let Some(d) = &toast.description {
                body = body.child(text(d.clone()).font(sans(13.0, 400.0, 19.5)).color(c.muted_foreground).wrap());
            }
            let mut card = row()
                .key(format!("toast{}", toast.id))
                .role("status")
                .label(toast.title.clone())
                .w_full()
                .padding(17.0)
                .gap(6.0)
                .items_center()
                .radius(8.0)
                .fill(c.card)
                .border(1.0, c.border);
            if let Some((name, ink)) = glyph {
                card = card.child(icon(theme::icons::named(name).expect("bundled icon"), 16.0).color(ink).a11y_hidden());
            } else if toast.kind == ToastKind::Loading {
                card = card.child(Spinner::new().size(16.0).decorative().build(c.muted_foreground, false));
            }
            card = card.child(body);
            if let Some(label) = &toast.cancel {
                let mut button = Button::new(label.clone()).variant(ButtonVariant::Secondary).size(ButtonSize::Xs).build(t).key("cancel");
                if let Some(press) = cancel(toast.id) {
                    button = button.on_press(press);
                }
                card = card.child(button);
            }
            if let Some(label) = &toast.action {
                let mut button = Button::new(label.clone()).variant(ButtonVariant::Default).size(ButtonSize::Xs).build(t).key("action");
                if let Some(press) = action(toast.id) {
                    button = button.on_press(press);
                }
                card = card.child(button);
            }
            let x = theme::icons::named("X").expect("bundled icon");
            let close_button = row()
                .key("close")
                .role("button")
                .label("Close toast")
                .size(20.0, 20.0)
                .radius(crate::paint::PILL)
                .fill(c.card)
                .border(1.0, c.border)
                .center()
                .child(icon(x, 12.0).color(c.foreground))
                .focusable(true)
                .on_press(close(toast.id));
            card = card.child(row().key("corner").absolute(-7.0, -7.0).child(close_button));
            region = region.child(shadows(card, &t.shadows.elevation_lg));
        }
        col().key("toaster-layer").absolute(0.0, 0.0).w_full().h_full().justify_end().items_end().padding(20.0).child(region)
    }
}
