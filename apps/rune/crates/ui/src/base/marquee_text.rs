//! `MarqueeText` (`components/ui/marquee-text.tsx`): a row label that clips to its width. When
//! the text overflows it scrolls on a slow scroll-pause-return loop so the tail stays readable
//! (`@keyframes termul-marquee`): it holds at the start for the first 18 % of the loop, eases to
//! its tail by 46 %, holds to 54 %, eases back by 82 % and holds to the end. A fitting label,
//! and any label under reduced motion, is a plain truncated line.
//!
//! The web client pauses the loop while its parent control is hovered, pressed or has keyboard
//! focus (WCAG 2.2.2). A Rune loop can't freeze mid-sweep, so [`marquee_text_paused`] takes the
//! pause from the caller, which knows its row's hover, press and focus: paused, the label rests
//! at its start, the head of the text readable, and resumes from the start.

use std::cell::RefCell;
use std::collections::HashMap;

use rune::{Beat, Easing, El, LoopSpec, Sequence, TextStyle, el, text};
use theme::Tokens;

/// Slowest and fastest loops, and the extra time per point of overflow (as the web client).
const MIN_S: f64 = 6.0;
const MAX_S: f64 = 16.0;
const S_PER_PT: f64 = 0.030;

/// The keyframe stops, as fractions of the loop: hold, sweep out, hold, sweep back, hold.
pub const STOPS: [f64; 4] = [0.18, 0.46, 0.54, 0.82];

/// The loop's length for `overflow` points of overflow, in seconds.
pub fn period(overflow: f32) -> f64 {
    (MIN_S + f64::from(overflow.max(0.0)) * S_PER_PT).min(MAX_S)
}

/// The loop's beats for `overflow` points over `period` seconds: `translateX` 0 → −overflow →
/// 0 with holds, each move on `ease-in-out`.
pub fn beats(overflow: f32, period: f64) -> [Beat; 6] {
    let at = |f: f64| f * period;
    let ease = Easing::EASE_IN_OUT;
    [
        Beat::new(0.0),
        Beat::new(at(STOPS[0])).easing(Easing::LINEAR),
        Beat::new(at(STOPS[1])).translate(-overflow, 0.0).easing(ease),
        Beat::new(at(STOPS[2])).translate(-overflow, 0.0).easing(Easing::LINEAR),
        Beat::new(at(STOPS[3])).easing(ease),
        Beat::new(period).easing(Easing::LINEAR),
    ]
}

/// The beats for `overflow`, kept for the life of the thread: a `Sequence` borrows them for
/// `'static`. Keyed to the half point, so a label that keeps its width reuses one copy.
fn sequence(overflow: f32) -> Sequence {
    thread_local! {
        static BEATS: RefCell<HashMap<i32, &'static [Beat]>> = RefCell::new(HashMap::new());
    }
    let half = (overflow * 2.0).round() as i32;
    let frames = BEATS.with(|m| {
        *m.borrow_mut().entry(half).or_insert_with(|| {
            let overflow = half as f32 / 2.0;
            Box::leak(Box::new(beats(overflow, period(overflow))))
        })
    });
    Sequence::new(frames).repeating()
}

/// `content` is the text's natural width and `room` the box's, in points.
pub fn marquee_text(
    t: &Tokens,
    s: impl Into<String>,
    font: TextStyle,
    content: f32,
    room: f32,
    still: bool,
) -> El {
    marquee_text_paused(t, s, font, content, room, still, false)
}

/// [`marquee_text`] that rests at its start while `paused`: pass true while the row that holds
/// it is hovered (on a fine pointer), pressed, or has keyboard focus, as the web client pauses
/// its loop.
pub fn marquee_text_paused(
    t: &Tokens,
    s: impl Into<String>,
    font: TextStyle,
    content: f32,
    room: f32,
    still: bool,
    paused: bool,
) -> El {
    let overflow = content - room;
    let line = text(s.into()).font(font).color(t.colors.foreground).single_line();
    if overflow <= 0.0 || still || crate::motion::reduced_motion() {
        return line.truncate().min_w(0.0).grow(1.0);
    }
    let line = if paused { line } else { line.looping(LoopSpec::sequence(sequence(overflow))) };
    el().min_w(0.0).grow(1.0).clip_soft(0.0).child(line)
}

#[cfg(test)]
#[path = "marquee_text_tests.rs"]
mod tests;
