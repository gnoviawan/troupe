//! A turn's disclosure state and motion (`TurnActivity`, `TurnSteps`, `RowReveal`,
//! `chat-motion.ts`).
//!
//! - The reader can fold a turn while it runs. A turn opens when it starts running, and each
//!   time it needs attention or gets its final reply while running; it folds when it stops
//!   with a final reply or a failure; otherwise the reader's pick holds.
//! - A long turn shows its newest 40 steps; "Show N earlier steps" adds 50 at a time, and the
//!   reader's reach survives the chat closing and opening again.
//! - Chevrons turn (`rotate: open ? 90 : 0`) over 250 ms on `cubic-bezier(0.22, 1, 0.36, 1)`;
//!   a press that folds or opens a turn, a work run or a tool card moves the layout on the
//!   same tween (`CollapseExpandMotion motion="chat"`).
//! - A step that arrived live (`enter.rs`) rises 4 px, fades and unblurs in about 220 ms,
//!   staggered 40 ms per step of a burst and capped at three steps (`rowReveal`). Rune's
//!   entrances run on springs, so the reveal uses a critically damped spring of that length.
//!   A step already seen mounts in place, and none leaves with motion.
//!
//! Reduced motion lands all of it at once. The web build keeps an up/down glyph swap for
//! chevrons: its CPU canvas stops presenting frames with a turned layer at the pinned Rune.

use rune::{Anim, Effect, El, Spring, SpringPair, Transition, Tx, el, icon};
use theme::icons as i;

use super::{Activity, Reader};

/// `TURN_STEP_WINDOW`: steps a turn shows at first.
pub const STEP_WINDOW: usize = 40;
/// `TURN_STEP_PAGE`: steps each "Show earlier" adds.
pub const STEP_PAGE: usize = 50;
/// `CHEVRON_TRANSITION` and `CHAT_COLLAPSE`: `--acc-expand` (250 ms), in seconds. Springs take
/// seconds, so the token is read here rather than typed.
pub fn fold_secs() -> f32 {
    (theme::tokens(theme::DEFAULT_FAMILY, false).numbers.acc_expand / 1000.0).max(0.001)
}
/// `rowReveal`'s content: 220 ms (React's `ROW_REVEAL`, which has no duration token), rising
/// 4 px out of a 2 px blur.
pub const REVEAL_SECS: f32 = 0.22;
pub const REVEAL_RISE: f32 = 4.0;
pub const REVEAL_BLUR: f32 = 2.0;
/// `ROW_REVEAL_STAGGER_S` and `ROW_REVEAL_MAX_STAGGER_STEPS`.
pub const REVEAL_STAGGER: f32 = 0.04;
pub const REVEAL_MAX_STAGGER_STEPS: usize = 3;

/// Whether a chevron turns a layer, which the web client's CPU canvas cannot draw. None does:
/// [`chevron`] turns its glyph (`icon_rotation`) on every build. `subagent_tick_tests` still
/// reads this; drop it with that read.
pub const TURNS: bool = false;

/// Steps taller than this, in points, would reach the top speed the list's own motion has for
/// text that grows (Rune's `LONG_DISTANCE`): a long turn slid past for seconds.
pub const FAR: f32 = 240.0;

/// The 250 ms accordion tween chevrons turn on and folds move on.
#[must_use]
pub fn fold_curve() -> Anim {
    let t = theme::tokens(theme::DEFAULT_FAMILY, false);
    Anim::new(crate::motion::tween(t.numbers.acc_expand, t.easings.acc_ease))
}

/// A press that folds or opens a disclosure: its layout moves on [`fold_curve`]. Under reduced
/// motion the change lands at once, as React's `duration: 0` does.
pub fn glide(tx: &mut Tx, still: bool) {
    if !still {
        tx.motion_curve(fold_curve());
    }
}

/// `ChevronRight` turned a quarter when `open` (`animate={{ rotate: open ? 90 : 0 }}`), over
/// [`fold_secs`] without overshoot. Only the glyph turns (`icon_rotation`): an `El::rotate`
/// opens a turned layer, which the web client's CPU canvas cannot draw, and it stops repainting.
#[must_use]
pub fn chevron(open: bool, size: f32, ink: rune::Color) -> El {
    let turn = if open { std::f32::consts::FRAC_PI_2 } else { 0.0 };
    icon(&i::CHEVRON_RIGHT, size).color(ink).icon_rotation(turn).motion(Spring::new(fold_secs(), 0.0)).a11y_hidden()
}

/// `RowReveal` around a step keyed `key`: `arrival` is its place in the burst it arrived in
/// (`enter.staggerIndex`), or None for a step already seen or loaded with history, which mounts
/// in place. A new step rises 4 px and fades in on the outer element and unblurs on the inner
/// one, since the toolkit keeps a travelling element sharp. It waits 40 ms per earlier step of
/// its burst, at most three. It leaves at once (`RowReveal` has no exit), and `still` (reduced
/// motion) shows it whole. Both elements are always there, so the step keeps its subtree when
/// its window passes.
#[must_use]
pub fn row_reveal(key: String, arrival: Option<usize>, still: bool, body: El) -> El {
    let inner = el().key(format!("{key}-unblur")).w_full().min_w(0.0);
    let outer = el().key(key).w_full().min_w(0.0);
    let Some((rise, unblur, delay)) = reveal_motion(arrival, still) else {
        return outer.transition(Transition::none()).child(inner.transition(Transition::none()).child(body));
    };
    outer.transition(rise).enter_delay(delay).child(inner.transition(unblur).enter_delay(delay).child(body))
}

/// [`row_reveal`]'s motion for a step that plays it: the outer rise and fade, the inner unblur,
/// and the wait. None when it mounts in place.
#[must_use]
pub fn reveal_motion(arrival: Option<usize>, still: bool) -> Option<(Transition, Transition, f32)> {
    let n = arrival.filter(|_| !still)?;
    let delay = n.min(REVEAL_MAX_STAGGER_STEPS) as f32 * REVEAL_STAGGER;
    let springs = SpringPair::new(Spring::new(REVEAL_SECS, 0.0), Spring::NONE);
    let rise = Transition::asymmetric(Transition::offset(0.0, REVEAL_RISE).combined(Transition::opacity()), Transition::identity()).springs(springs);
    let unblur = Transition { insertion: Effect::blur(REVEAL_BLUR), removal: Effect::IDENTITY, pop_layout: true, springs };
    Some((rise, unblur, delay))
}

/// [`fold_secs`] as a spring, for what moves on springs only.
#[must_use]
pub fn fold_spring() -> Spring {
    Spring::new(fold_secs(), 0.0)
}

/// A folding body's presence (`CollapseExpandMotion motion="chat"`): no fade, its slot closing
/// as it leaves while the row's height moves on the press's 250 ms tween; none when `still`.
#[must_use]
pub fn fold_body(still: bool) -> Transition {
    if still {
        return Transition::none();
    }
    let spring = fold_spring();
    Transition::identity().hold_layout().springs(SpringPair::new(spring, spring))
}

/// `Show N earlier step(s)`.
#[must_use]
pub fn show_earlier_label(hidden: usize) -> String {
    format!("Show {hidden} earlier {}", if hidden == 1 { "step" } else { "steps" })
}

/// What a turn's open state follows: `active`, `attentionRequired` and `hasFinalResponse`,
/// as the view last saw them.
pub type Seen = (bool, bool, bool);

fn seen(activity: &Activity) -> Seen {
    (activity.active, activity.attention, activity.has_final)
}

impl Reader {
    /// `TurnActivity`'s open state: `useState(active || (!attentionRequired &&
    /// !hasFinalResponse))`, then its effect each time one of the three changes: running, it
    /// opens; having just stopped with a final reply or a failure, it folds; else the reader's
    /// pick holds. So a live turn the reader folded stays folded until it needs attention or
    /// gets its final reply while still running, as React's effect reopens it then.
    pub fn is_open(&self, key: &str, activity: &Activity) -> bool {
        let now = seen(activity);
        let mut folds = self.folds.borrow_mut();
        let next = match folds.get(key).copied() {
            None => activity.active || (!activity.attention && !activity.has_final),
            Some((open, then)) if then == now => return open,
            Some((open, (was_active, _, _))) => {
                if activity.active {
                    true
                } else if was_active && (activity.attention || activity.has_final) {
                    false
                } else {
                    open
                }
            }
        };
        folds.insert(key.to_owned(), (next, now));
        next
    }

    /// The open steps of the turn `key` are `height` points tall.
    pub fn measure_steps(&mut self, key: &str, height: f32) {
        self.step_heights.insert(key.to_owned(), height);
    }

    /// Whether the turn `key` stands folded after steps taller than [`FAR`]: its row folds on a
    /// spring of its own ([`fold_spring`]).
    pub fn folds_far(&self, key: &str, activity: &Activity) -> bool {
        !self.is_open(key, activity) && self.step_heights.get(key).is_some_and(|height| *height > FAR)
    }

    pub fn toggle(&mut self, key: &str, activity: &Activity) {
        let open = self.is_open(key, activity);
        self.folds.get_mut().insert(key.to_owned(), (!open, seen(activity)));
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

    /// Whether this commit of `session`'s transcript gives a reply its own row: its last visible
    /// reply is another than in the last commit drawn. A session's first draw answers false.
    /// Rune can build one commit more than once, and every build of it answers the same.
    pub fn reply_moved(&self, session: &str, rows: &[super::Row]) -> bool {
        let commit = rune::commit_generation();
        let last = rows.iter().rev().find(|row| matches!(row.kind, super::RowKind::Reply { .. })).map(|row| row.key.as_str());
        let mut replies = self.last_reply.borrow_mut();
        match replies.get_mut(session) {
            None => {
                replies.insert(session.to_owned(), (last.map(str::to_owned), None));
                false
            }
            Some((shown, moved)) if shown.as_deref() == last => *moved == Some(commit),
            Some(entry) => {
                *entry = (last.map(str::to_owned), last.is_some().then_some(commit));
                last.is_some()
            }
        }
    }

    /// The transcript of `session` draws `ids` in timeline order (`useEnterTracker`): the first
    /// draw of a session takes them all as history; later ones note the live arrivals.
    pub fn track_enter(&self, session: &str, ids: &[String]) {
        let now = super::subagents::now_ms();
        let mut trackers = self.enter.borrow_mut();
        match trackers.get_mut(session) {
            Some(tracker) => tracker.track(ids, now),
            None => {
                trackers.insert(session.to_owned(), super::enter::Tracker::baseline(ids));
            }
        }
    }

    /// The burst index of `id` while it is a live arrival in `session` (`enter.animate` and
    /// `enter.staggerIndex`), else None.
    #[must_use]
    pub fn arrival(&self, session: &str, id: &str) -> Option<usize> {
        let now = super::subagents::now_ms();
        self.enter.borrow().get(session).and_then(|tracker| tracker.arrival(id, now))
    }
}
