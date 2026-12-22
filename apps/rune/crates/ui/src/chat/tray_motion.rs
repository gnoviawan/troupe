//! The agents tray's motion presets (`chat-motion.ts`, Wonder "M1 Agents Tray Motion Spec",
//! #2974). Every value is a combination of tokens that already exist in `index.css`: no new
//! curve and no new duration.
//!
//! | token | value |
//! |---|---|
//! | `--ease-out` | `cubic-bezier(0.23, 1, 0.32, 1)` |
//! | `--ease-smooth-out` | `cubic-bezier(0.22, 1, 0.36, 1)` |
//! | `--ease-in-out` | `cubic-bezier(0.77, 0, 0.175, 1)` |
//! | `--duration-quick` / `-fast` / `-medium` / `-slow` | 150 / 250 / 350 / 400 ms |
//! | `--distance-micro` / `-base` / `-medium` | 4 / 8 / 12 px |
//!
//! A preset is a [`Leg`] (where an element starts or ends, and the tween that gets it there) or
//! a pair of them ([`Preset`]). Under reduced motion every preset is instant with no travel, as
//! the TS twins return `REDUCED_TRANSITION`; only the spinner keeps turning, and that lives in
//! the spinner, not here. Reused as they are: [`super::turn::fold_curve`] for
//! `CHEVRON_TRANSITION`, [`super::turn::row_reveal`] for `rowReveal(i)` (40 ms stagger, three
//! steps), [`super::plan::status_pop`] for `iconPop`, [`chat_spring`] and
//! [`super::plan::spring_soft`] for `CHAT_SPRING` and `CHAT_SPRING_SOFT`.

use rune::{Anim, Beat, Curve, Easing, Sequence, Spring, SpringPair, Transition};

fn tokens() -> &'static theme::Tokens {
    theme::tokens(theme::DEFAULT_FAMILY, false)
}

/// `--ease-out` (`EASE_OUT` in `lib/motion.ts`), read from the theme.
pub fn ease_out() -> [f32; 4] {
    tokens().easings.ease_out
}
/// `--ease-smooth-out`, the curve of `CHEVRON_TRANSITION` and `rowReveal`.
pub fn ease_smooth_out() -> [f32; 4] {
    tokens().easings.ease_smooth_out
}
/// `--ease-in-out`.
pub fn ease_in_out() -> [f32; 4] {
    tokens().easings.ease_in_out
}

/// `--duration-quick`, in milliseconds.
pub fn duration_quick() -> f32 {
    tokens().numbers.duration_quick
}
/// `--duration-fast`.
pub fn duration_fast() -> f32 {
    tokens().numbers.duration_fast
}
/// `--duration-medium`.
pub fn duration_medium() -> f32 {
    tokens().numbers.duration_medium
}
/// `--duration-slow`.
pub fn duration_slow() -> f32 {
    tokens().numbers.duration_slow
}

/// `--distance-micro`, in points.
pub fn distance_micro() -> f32 {
    tokens().numbers.distance_micro
}
/// `--distance-base`.
pub fn distance_base() -> f32 {
    tokens().numbers.distance_base
}
/// `--distance-medium`.
pub fn distance_medium() -> f32 {
    tokens().numbers.distance_medium
}

/// `detailEnter`'s wait: the detail starts 60 ms after the chat starts leaving.
pub const DETAIL_ENTER_DELAY: f32 = 0.06;
/// `revealRing`: the hold between the fade in and the fade out.
pub const REVEAL_RING_HOLD: f32 = 1.2;
/// `revealRing`'s fade in, in milliseconds (`--duration-quick`'s length).
pub const REVEAL_RING_IN_MS: f32 = 150.0;

/// A tween of `ms` milliseconds on a cubic-bezier token.
fn tween(ms: f32, ease: [f32; 4]) -> Anim {
    Anim::new(crate::motion::tween(ms, ease))
}

/// `Anim::INSTANT` when `still`, else `anim`.
fn unless_still(still: bool, anim: Anim) -> Anim {
    if still { Anim::INSTANT } else { anim }
}

/// `CHAT_SPRING`: stiffness 520, damping 30, mass 0.8 (a new avatar popping into the stack).
#[must_use]
pub fn chat_spring() -> Spring {
    Spring::from_stiffness_damping(520.0, 30.0, 0.8)
}

/// One side of a preset: the pose an element takes while it is absent, and how it moves
/// between that pose and rest. Entering, it starts here; leaving, it ends here.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Leg {
    /// Opacity while absent; `1.0` for a preset that does not fade.
    pub opacity: f32,
    /// Horizontal travel in points.
    pub x: f32,
    /// Vertical travel in points (positive is down).
    pub y: f32,
    /// Whether the element's height goes with it (`gridTemplateRows` 0fr to 1fr).
    pub height: bool,
    /// The tween; [`Anim::INSTANT`] under reduced motion.
    pub anim: Anim,
}

impl Leg {
    /// The leg of a preset that holds still: nothing moves, nothing fades, at once.
    pub const STILL: Leg = Leg { opacity: 1.0, x: 0.0, y: 0.0, height: false, anim: Anim::INSTANT };

    /// How long it takes, in seconds (the curve's logical duration plus its delay).
    #[must_use]
    pub fn secs(&self) -> f32 {
        self.anim.curve.logical_duration() + self.anim.delay
    }

    /// Whether the element moves at all while it comes and goes.
    #[must_use]
    pub fn travels(&self) -> bool {
        self.x != 0.0 || self.y != 0.0
    }

    /// The leg as an effect the toolkit blends: the toolkit's presence is a critically damped
    /// spring of the tween's length, as `turn::reveal_motion` does for `rowReveal`.
    #[must_use]
    pub fn transition(&self) -> Transition {
        let mut t = Transition::identity();
        if self.travels() {
            t = t.combined(Transition::offset(self.x, self.y));
        }
        if self.opacity < 1.0 {
            t = t.combined(Transition::opacity());
        }
        t
    }

    fn spring(&self) -> Spring {
        Spring::new(self.anim.curve.logical_duration().max(0.001), 0.0)
    }
}

/// A preset that arrives and leaves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Preset {
    pub enter: Leg,
    pub exit: Leg,
}

impl Preset {
    /// Instant, no travel, whatever the preset.
    pub const STILL: Preset = Preset { enter: Leg::STILL, exit: Leg::STILL };

    /// The presence the toolkit draws: each side on a spring of its own tween's length; no
    /// motion at all when both legs are still.
    #[must_use]
    pub fn transition(&self) -> Transition {
        if *self == Preset::STILL {
            return Transition::none();
        }
        let enter = self.enter.transition();
        let exit = self.exit.transition();
        let pair = SpringPair::new(self.enter.spring(), self.exit.spring());
        let t = Transition::asymmetric(enter, exit).springs(pair);
        // A leg that takes its height with it keeps its slot closing as it leaves.
        if self.exit.height { t.hold_layout() } else { t }
    }
}

/// `trayRowsOpen`: the rows area grows 0fr to 1fr over `--duration-fast` on `--ease-smooth-out`.
/// The header stays put and the composer below never moves.
#[must_use]
pub fn tray_rows_open(still: bool) -> Anim {
    unless_still(still, tween(duration_fast(), ease_smooth_out()))
}

/// `trayRowsClose`: 1fr to 0fr over `--duration-quick`, no stagger.
#[must_use]
pub fn tray_rows_close(still: bool) -> Anim {
    unless_still(still, tween(duration_quick(), ease_smooth_out()))
}

/// `trayAppear`: when the first subagent or command starts, the tray grows 0fr to 1fr, fades in
/// and rises from 4 px below over `--duration-fast` on `--ease-out`. It leaves when the next
/// prompt starts: height and opacity only, over `--duration-quick`.
#[must_use]
pub fn tray_appear(still: bool) -> Preset {
    if still {
        return Preset::STILL;
    }
    Preset {
        enter: Leg { opacity: 0.0, x: 0.0, y: distance_micro(), height: true, anim: tween(duration_fast(), ease_out()) },
        exit: Leg { opacity: 0.0, x: 0.0, y: 0.0, height: true, anim: tween(duration_quick(), ease_out()) },
    }
}

/// `countRoll`: a summary count changing. The old text rises 4 px and fades out, the new text
/// comes in from 4 px below, over `--duration-quick` on `--ease-in-out`.
#[must_use]
pub fn count_roll(still: bool) -> Preset {
    if still {
        return Preset::STILL;
    }
    let anim = tween(duration_quick(), ease_in_out());
    Preset {
        enter: Leg { opacity: 0.0, x: 0.0, y: distance_micro(), height: false, anim },
        exit: Leg { opacity: 0.0, x: 0.0, y: -distance_micro(), height: false, anim },
    }
}

/// The detail line changing (`TrayDetail`): an opacity crossfade, no travel, over
/// `--duration-quick` on `--ease-in-out`. (The line also changes at most once per 500 ms; see
/// [`DETAIL_THROTTLE_MS`].)
#[must_use]
pub fn detail_line(still: bool) -> Preset {
    if still {
        return Preset::STILL;
    }
    let leg = Leg { opacity: 0.0, x: 0.0, y: 0.0, height: false, anim: tween(duration_quick(), ease_in_out()) };
    Preset { enter: leg, exit: leg }
}

/// `DETAIL_THROTTLE_MS`: a detail line changes at most this often, so a fast run of tool calls
/// does not flicker.
pub const DETAIL_THROTTLE_MS: f64 = 500.0;

/// The rows area's presence (`trayRowsOpen` / `trayRowsClose`): the slot grows over 250 ms and
/// shrinks over 150 ms with no fade, as `fold_body` does for a turn; none when `still`.
#[must_use]
pub fn rows_transition(still: bool) -> Transition {
    if still {
        return Transition::none();
    }
    let secs = |anim: Anim| Spring::new(anim.curve.logical_duration(), 0.0);
    Transition::identity().hold_layout().springs(SpringPair::new(secs(tray_rows_open(false)), secs(tray_rows_close(false))))
}

/// `settledDim`'s two poses: the avatars' opacity and the tween between them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dim {
    pub opacity: f32,
    pub anim: Anim,
}

/// The opacity the avatars rest at once the tray settles (`SETTLED_OPACITY`, the inline
/// group's 60 % dim).
pub const SETTLED_OPACITY: f32 = 0.6;

/// `settledDim(settled)`: avatars at 1 while something runs, 0.6 once the last running item
/// ends, over `--duration-medium` on `--ease-in-out`. Runs once.
#[must_use]
pub fn settled_dim(settled: bool, still: bool) -> Dim {
    Dim { opacity: if settled { SETTLED_OPACITY } else { 1.0 }, anim: unless_still(still, tween(duration_medium(), ease_in_out())) }
}

/// `detailExit`: the chat column leaving as a subagent's detail opens: opacity to 0 and 8 px
/// left over `--duration-quick` on `--ease-out`.
#[must_use]
pub fn detail_exit(still: bool) -> Leg {
    if still {
        return Leg { opacity: 0.0, ..Leg::STILL };
    }
    Leg { opacity: 0.0, x: -distance_base(), y: 0.0, height: false, anim: tween(duration_quick(), ease_out()) }
}

/// `detailEnter`: the detail coming in from 12 px right, fading in over `--duration-fast` on
/// `--ease-out`, 60 ms after the chat starts leaving.
#[must_use]
pub fn detail_enter(still: bool) -> Leg {
    if still {
        return Leg::STILL;
    }
    let mut anim = tween(duration_fast(), ease_out());
    anim.delay = DETAIL_ENTER_DELAY;
    Leg { opacity: 0.0, x: distance_medium(), y: 0.0, height: false, anim }
}

/// The detail leaving on Back (`detailEnter`'s mirror): opacity to 0 and 12 px right over
/// `--duration-quick` on `--ease-out`, as the chat comes back.
#[must_use]
pub fn detail_return(still: bool) -> Leg {
    if still {
        return Leg { opacity: 0.0, ..Leg::STILL };
    }
    Leg { opacity: 0.0, x: distance_medium(), y: 0.0, height: false, anim: tween(duration_quick(), ease_out()) }
}

/// The chat column coming back on Back (`detailExit`'s mirror): from 8 px left and clear to rest
/// over `--duration-fast` on `--ease-out`, 60 ms after the detail starts leaving.
#[must_use]
pub fn chat_return(still: bool) -> Leg {
    if still {
        return Leg::STILL;
    }
    let mut anim = tween(duration_fast(), ease_out());
    anim.delay = DETAIL_ENTER_DELAY;
    Leg { opacity: 0.0, x: -distance_base(), y: 0.0, height: false, anim }
}

/// The chat column's presence while a subagent's detail replaces it: it leaves as
/// [`detail_exit`] says and, on Back, comes in as [`chat_return`] says.
#[must_use]
pub fn chat_column(still: bool) -> Preset {
    if still {
        return Preset::STILL;
    }
    Preset { enter: chat_return(false), exit: detail_exit(false) }
}

/// The detail column's presence: it comes in as [`detail_enter`] says and, on Back, leaves as
/// [`detail_return`] says.
#[must_use]
pub fn detail_column(still: bool) -> Preset {
    if still {
        return Preset::STILL;
    }
    Preset { enter: detail_enter(false), exit: detail_return(false) }
}

/// The avatar's flight between its tray row and the detail's header icon (`layoutId` on
/// `CHAT_SPRING_SOFT`); instant under reduced motion, where the toolkit matches nothing.
#[must_use]
pub fn avatar_morph(still: bool) -> Anim {
    if still { Anim::INSTANT } else { Anim::from(super::plan::spring_soft()) }
}

/// The shared-element id of a subagent's avatar: the tray row's and the detail header's carry it.
#[must_use]
pub fn avatar_id(session: &str, tool_call: &str) -> String {
    format!("subagent-avatar-{session}-{tool_call}")
}

/// Which way a sibling switch travels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    /// `1`: the next sibling (down).
    Next,
    /// `-1`: the previous one (up).
    Prev,
}

impl Dir {
    fn sign(self) -> f32 {
        match self {
            Dir::Next => 1.0,
            Dir::Prev => -1.0,
        }
    }
}

/// `siblingSwitch(dir)`: stepping to the next or previous sibling. The body crossfades with
/// y of 8 px in the direction of travel over `--duration-fast` on `--ease-out`: the new body
/// enters from `dir` and the old one leaves the other way.
#[must_use]
pub fn sibling_switch(dir: Dir, still: bool) -> Preset {
    if still {
        return Preset::STILL;
    }
    let anim = tween(duration_fast(), ease_out());
    let dy = dir.sign() * distance_base();
    Preset {
        enter: Leg { opacity: 0.0, x: 0.0, y: dy, height: false, anim },
        exit: Leg { opacity: 0.0, x: 0.0, y: -dy, height: false, anim },
    }
}

/// `revealRing`: the overlay over a revealed tool card. Its opacity goes 0 to 1 in 150 ms, holds
/// for 1.2 s, then 1 to 0 over `--duration-slow`; the segment easings are ease-out, linear,
/// ease-out. It is an overlay whose opacity fades, never an animated shadow. Reduced motion keeps
/// the ring for the same hold, without the fades.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ring {
    pub fade_in: Anim,
    /// The hold at full opacity: a linear segment.
    pub hold: Anim,
    pub fade_out: Anim,
}

impl Ring {
    /// How long the ring is on screen in all, in seconds.
    #[must_use]
    pub fn total(&self) -> f32 {
        [self.fade_in, self.hold, self.fade_out].iter().map(|a| a.curve.logical_duration()).sum()
    }
}

/// The hold's tween: linear over 1.2 s whatever the motion setting (it is the ring's presence).
fn hold_anim() -> Anim {
    Anim::new(Curve::linear(REVEAL_RING_HOLD))
}

/// The ring's keyframes: opacity 0 to 1 over 150 ms on ease-out, level for 1.2 s, then 1 to 0 over
/// 400 ms on ease-out (one easing per segment: ease-out, linear, ease-out).
pub static REVEAL_RING_BEATS: [Beat; 4] = [
    Beat::new(0.0).opacity(0.0),
    Beat::new(0.15).opacity(1.0).easing(Easing::cubic(0.23, 1.0, 0.32, 1.0)),
    Beat::new(1.35).opacity(1.0).easing(Easing::LINEAR),
    Beat::new(1.75).opacity(0.0).easing(Easing::cubic(0.23, 1.0, 0.32, 1.0)),
];

/// The ring's fade as an element sequence, or none under reduced motion (the ring then shows at
/// full opacity for the hold, with no fades). Mount the ring under a new key to replay it.
#[must_use]
pub fn reveal_ring_sequence(still: bool) -> Option<Sequence> {
    (!still).then(|| Sequence::new(&REVEAL_RING_BEATS))
}

/// How long a ring stays on screen, in milliseconds: fades and hold, or the hold alone when `still`.
#[must_use]
pub fn reveal_ring_ms(still: bool) -> f64 {
    f64::from(reveal_ring(still).total()) * 1000.0
}

#[must_use]
pub fn reveal_ring(still: bool) -> Ring {
    if still {
        return Ring { fade_in: Anim::INSTANT, hold: hold_anim(), fade_out: Anim::INSTANT };
    }
    Ring { fade_in: tween(REVEAL_RING_IN_MS, ease_out()), hold: hold_anim(), fade_out: tween(duration_slow(), ease_out()) }
}

#[cfg(test)]
#[path = "tray_motion_tests.rs"]
mod tests;
