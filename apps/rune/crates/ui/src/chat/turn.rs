//! A turn's disclosure state and motion (`TurnActivity`, `TurnSteps`, `RowReveal`,
//! `chat-motion.ts`).
//!
//! - The reader can fold a turn while it runs. A turn opens when it starts running, and folds
//!   when it stops with a final reply or a failure; otherwise the reader's pick holds.
//! - A long turn shows its newest 40 steps; "Show N earlier steps" adds 50 at a time, and the
//!   reader's reach survives the chat closing and opening again.
//! - Chevrons turn (`rotate: open ? 90 : 0`) over 250 ms on `cubic-bezier(0.22, 1, 0.36, 1)`;
//!   a press that folds or opens a turn or a work run moves the layout on the same tween
//!   (`CollapseExpandMotion motion="chat"`).
//! - A step new to the turn rises 4 px, fades and unblurs in about 220 ms, staggered 40 ms per
//!   step of a burst and capped at three steps (`rowReveal`). Rune's entrances run on springs,
//!   so the reveal uses a critically damped spring of that length.
//!
//! Reduced motion lands all of it at once. The web build keeps an up/down glyph swap for
//! chevrons: its CPU canvas stops presenting frames with a turned layer at the pinned Rune.

use rune::{Anim, Curve, El, Easing, Spring, SpringPair, Transition, Tx, icon};
use theme::icons as i;

use super::{Activity, Reader};

/// `TURN_STEP_WINDOW`: steps a turn shows at first.
pub const STEP_WINDOW: usize = 40;
/// `TURN_STEP_PAGE`: steps each "Show earlier" adds.
pub const STEP_PAGE: usize = 50;
/// `CHEVRON_TRANSITION` and `CHAT_COLLAPSE`: 250 ms.
pub const FOLD_SECS: f32 = 0.25;
/// `ROW_REVEAL_EASE` and the accordion's `--acc-ease`.
pub const EASE: [f32; 4] = [0.22, 1.0, 0.36, 1.0];
/// `rowReveal`'s content: 220 ms, rising 4 px out of a 2 px blur.
pub const REVEAL_SECS: f32 = 0.22;
pub const REVEAL_RISE: f32 = 4.0;
pub const REVEAL_BLUR: f32 = 2.0;
/// `ROW_REVEAL_STAGGER_S` and `ROW_REVEAL_MAX_STAGGER_STEPS`.
pub const REVEAL_STAGGER: f32 = 0.04;
pub const REVEAL_MAX_STAGGER_STEPS: usize = 3;

/// Whether this build turns glyphs. The web client paints on a CPU canvas until WebGPU takes
/// over, and that canvas stops at a turned layer at the pinned Rune.
pub const TURNS: bool = cfg!(not(target_arch = "wasm32"));

fn ease() -> Easing {
    let [x1, y1, x2, y2] = EASE;
    Easing::cubic(x1, y1, x2, y2)
}

/// The 250 ms accordion tween chevrons turn on and folds move on.
#[must_use]
pub fn fold_curve() -> Anim {
    Anim::new(Curve::tween(FOLD_SECS, ease()))
}

/// A press that folds or opens a disclosure: its layout moves on [`fold_curve`]. Under reduced
/// motion the change lands at once, as React's `duration: 0` does.
pub fn glide(tx: &mut Tx, still: bool) {
    if !still {
        tx.motion_curve(fold_curve());
    }
}

/// `ChevronRight` turned a quarter when `open` (`animate={{ rotate: open ? 90 : 0 }}`); on the
/// web the right and down glyphs swap instead.
#[must_use]
pub fn chevron(open: bool, size: f32, ink: rune::Color) -> El {
    if !TURNS {
        return icon(if open { &i::CHEVRON_DOWN } else { &i::CHEVRON_RIGHT }, size).color(ink).a11y_hidden();
    }
    let turn = if open { std::f32::consts::FRAC_PI_2 } else { 0.0 };
    icon(&i::CHEVRON_RIGHT, size).color(ink).rotate(turn).rotate_motion(fold_curve()).a11y_hidden()
}

/// `rowReveal(n)`: a new step's entrance and how long it waits. It rises 4 px, fades in and
/// unblurs; it leaves at once (`RowReveal` has no exit). `still` (reduced motion) shows it whole.
#[must_use]
pub fn row_reveal(n: usize, still: bool) -> (Transition, f32) {
    if still {
        return (Transition::none(), 0.0);
    }
    let spring = Spring::new(REVEAL_SECS, 0.0);
    let enter = Transition::offset(0.0, REVEAL_RISE)
        .combined(Transition::opacity())
        .combined(Transition::blur(REVEAL_BLUR))
        .springs(SpringPair::new(spring, spring));
    (Transition::asymmetric(enter, Transition::none()), n.min(REVEAL_MAX_STAGGER_STEPS) as f32 * REVEAL_STAGGER)
}

/// `Show N earlier step(s)`.
#[must_use]
pub fn show_earlier_label(hidden: usize) -> String {
    format!("Show {hidden} earlier {}", if hidden == 1 { "step" } else { "steps" })
}

impl Reader {
    /// `TurnActivity`'s open state: `useState(active || (!attentionRequired &&
    /// !hasFinalResponse))`, then the reader's pick. When the view sees the turn start running
    /// it opens; when it sees it stop with a final reply or a failure it folds; else the pick
    /// holds, so a live turn the reader folded stays folded.
    pub fn is_open(&self, key: &str, activity: &Activity) -> bool {
        let mut folds = self.folds.borrow_mut();
        match folds.get(key).copied() {
            None => activity.active || (!activity.attention && !activity.has_final),
            Some((open, was_active)) if was_active == activity.active => open,
            Some((open, _)) => {
                let next = if activity.active { true } else if activity.attention || activity.has_final { false } else { open };
                folds.insert(key.to_owned(), (next, activity.active));
                next
            }
        }
    }

    pub fn toggle(&mut self, key: &str, activity: &Activity) {
        let open = self.is_open(key, activity);
        self.folds.get_mut().insert(key.to_owned(), (!open, activity.active));
    }

    /// How many of the turn's newest steps show (`stepLimit`).
    pub fn step_limit(&self, key: &str) -> usize {
        self.step_limits.get(key).copied().unwrap_or(STEP_WINDOW)
    }

    /// `showEarlier`: 50 more of the turn's steps show.
    pub fn show_earlier(&mut self, key: &str) {
        let next = self.step_limit(key) + STEP_PAGE;
        self.step_limits.insert(key.to_owned(), next);
        log::debug!("[chat] a turn shows {next} steps");
    }

    /// The view draws the turn `key` with `count` steps. Returns how many it drew before: the
    /// steps from there on arrived since, and each rises in at its place in that burst. A turn
    /// seen for the first time arrived whole (history, or a remount): none of its steps is new.
    pub fn note_steps(&self, key: &str, count: usize) -> usize {
        let mut seen = self.steps_seen.borrow_mut();
        let before = seen.get(key).copied().unwrap_or(count);
        if seen.get(key) != Some(&count) {
            seen.insert(key.to_owned(), count);
        }
        before.min(count)
    }
}
