//! The design's CSS keyframes as Rune loops. Rune samples them on its own clock, so a face
//! never rebuilds or redraws its SVG to move, and a face off screen or gone costs nothing.

use std::cell::RefCell;
use std::collections::HashMap;

use model::crew_face::FaceState;
use rune::{Beat, Cycle, LoopSpec, Sequence};

use super::svg::Size;

/// Movement sampled at this rate: smooth at avatar sizes, a fraction of a display's frames.
const FPS: f32 = 30.0;
/// A blink lasts about 120 ms; at this rate it shows for at least one frame.
const BLINK_FPS: f32 = 12.0;

/// One CSS `@keyframes` rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Clip {
    /// `breathe`: the idle bob of the whole face.
    Breathe,
    /// `concentrate`: the working nod.
    Concentrate,
    /// `cheerFace`: the done hop.
    Cheer,
    /// `hop`: the jump when the preview is tapped.
    Hop,
    /// `lookFace`: the idle glance.
    Look,
    /// `scan`: the working eyes reading left to right.
    Scan,
    /// `floatHeart`: hearts rising from a tap.
    Hearts,
}

/// `(at, x, y, degrees, scale, opacity)`, with `at` a fraction of `seconds` and `x`, `y` in
/// the face's SVG units.
type Key = (f64, f32, f32, f32, f32, f32);

impl Clip {
    fn seconds(self) -> f64 {
        match self {
            Clip::Breathe | Clip::Look => 4.8,
            Clip::Concentrate | Clip::Cheer | Clip::Scan => 2.4,
            Clip::Hop => 0.85,
            Clip::Hearts => 0.95,
        }
    }

    fn keys(self) -> &'static [Key] {
        match self {
            Clip::Breathe => &[
                (0.0, 0.0, 3.0, -2.0, 1.0, 1.0),
                (0.24, 0.0, -4.0, -1.0, 1.0, 1.0),
                (0.40, 0.0, -1.0, 6.0, 1.0, 1.0),
                (0.50, 0.0, -1.0, 6.0, 1.0, 1.0),
                (0.67, 0.0, 4.0, 1.0, 1.0, 1.0),
                (0.81, 0.0, -4.0, -4.0, 1.0, 1.0),
                (1.0, 0.0, 3.0, -2.0, 1.0, 1.0),
            ],
            Clip::Concentrate => &[
                (0.0, -2.0, 0.0, -3.0, 1.0, 1.0),
                (0.42, 3.0, 4.0, 3.0, 1.0, 1.0),
                (0.53, -2.0, 2.0, -2.0, 1.0, 1.0),
                (0.89, 0.0, 5.0, 2.0, 1.0, 1.0),
                (1.0, -2.0, 0.0, -3.0, 1.0, 1.0),
            ],
            Clip::Cheer => &[
                (0.0, 0.0, 0.0, 0.0, 1.0, 1.0),
                (0.10, 0.0, 4.0, 0.0, 0.97, 1.0),
                (0.23, 0.0, -10.0, -7.0, 1.0, 1.0),
                (0.34, 0.0, 2.0, 3.0, 1.0, 1.0),
                (0.42, 0.0, -3.0, 0.0, 1.0, 1.0),
                (0.50, 0.0, 0.0, 0.0, 1.0, 1.0),
                (0.74, 0.0, 0.0, 4.0, 1.0, 1.0),
                (1.0, 0.0, 0.0, 0.0, 1.0, 1.0),
            ],
            Clip::Hop => &[
                (0.0, 0.0, 0.0, 0.0, 1.0, 1.0),
                (0.14, 0.0, 3.0, 0.0, 0.95, 1.0),
                (0.38, 0.0, -12.0, -9.0, 1.0, 1.0),
                (0.62, 0.0, 1.0, 5.0, 1.0, 1.0),
                (0.81, 0.0, 0.0, -2.0, 1.0, 1.0),
                (1.0, 0.0, 0.0, 0.0, 1.0, 1.0),
            ],
            Clip::Look => &[
                (0.0, 0.0, 0.0, 0.0, 1.0, 1.0),
                (0.24, 0.0, 0.0, 0.0, 1.0, 1.0),
                (0.31, 6.0, -4.0, 0.0, 1.0, 1.0),
                (0.54, 6.0, -4.0, 0.0, 1.0, 1.0),
                (0.60, 0.0, 0.0, 0.0, 1.0, 1.0),
                (0.70, -5.0, 2.0, 0.0, 1.0, 1.0),
                (0.87, -5.0, 2.0, 0.0, 1.0, 1.0),
                (1.0, 0.0, 0.0, 0.0, 1.0, 1.0),
            ],
            Clip::Scan => &[
                (0.0, -6.0, 2.0, 0.0, 1.0, 1.0),
                (0.14, -1.0, 3.0, 0.0, 1.0, 1.0),
                (0.32, 6.0, 5.0, 0.0, 1.0, 1.0),
                (0.43, 6.0, 5.0, 0.0, 1.0, 1.0),
                (0.50, -6.0, 2.0, 0.0, 1.0, 1.0),
                (0.65, -1.0, 3.0, 0.0, 1.0, 1.0),
                (0.82, 6.0, 5.0, 0.0, 1.0, 1.0),
                (0.92, 6.0, 5.0, 0.0, 1.0, 1.0),
                (1.0, -6.0, 2.0, 0.0, 1.0, 1.0),
            ],
            Clip::Hearts => &[
                (0.0, 0.0, 0.0, 0.0, 1.0, 0.0),
                (0.24, 0.0, -10.0, 0.0, 1.0, 1.0),
                (0.62, 0.0, -10.0, 0.0, 1.0, 1.0),
                (1.0, 0.0, -35.0, 0.0, 1.0, 0.0),
            ],
        }
    }
}

thread_local! {
    /// Beats per clip and points-per-unit. Sequences take `'static` beats; the distinct avatar
    /// sizes are a handful, so each table is built and kept once.
    static BEATS: RefCell<HashMap<(Clip, u32), &'static [Beat]>> = RefCell::new(HashMap::new());
}

/// The clip's beats with its moves scaled from SVG units to points (`unit` points each).
pub(super) fn beats(clip: Clip, unit: f32) -> &'static [Beat] {
    BEATS.with(|memo| {
        *memo
            .borrow_mut()
            .entry((clip, unit.to_bits()))
            .or_insert_with(|| {
                let seconds = clip.seconds();
                let beats: Vec<Beat> = clip
                    .keys()
                    .iter()
                    .map(|&(at, x, y, degrees, scale, opacity)| {
                        Beat::new(at * seconds)
                            .translate(x * unit, y * unit)
                            .rotate(degrees.to_radians())
                            .scale(scale)
                            .opacity(opacity)
                    })
                    .collect();
                Box::leak(beats.into_boxed_slice())
            })
    })
}

/// A clip that repeats while the face stays in this state.
pub(super) fn repeating(clip: Clip, unit: f32) -> LoopSpec {
    LoopSpec::sequence(Sequence::new(beats(clip, unit)).repeating().fps(FPS))
}

/// A clip that plays once, then leaves the element as it was.
pub(super) fn once(clip: Clip, unit: f32) -> LoopSpec {
    LoopSpec::sequence(Sequence::new(beats(clip, unit)).release().fps(FPS))
}

/// A clip that plays once and holds its last beat.
pub(super) fn play(clip: Clip, unit: f32) -> LoopSpec {
    LoopSpec::sequence(Sequence::new(beats(clip, unit)).fps(FPS))
}

/// How the whole face moves: a bob at rest, a nod at work, a hop when done. Rail-size faces
/// only move while something happens.
pub(super) fn body(state: FaceState, size: Size) -> Option<Clip> {
    match state {
        FaceState::Idle if size == Size::Mini => None,
        FaceState::Idle => Some(Clip::Breathe),
        FaceState::Working => Some(Clip::Concentrate),
        FaceState::Done => Some(Clip::Cheer),
    }
}

/// How the eyes move over the face: a glance at rest, reading at work.
pub(super) fn gaze(state: FaceState, size: Size) -> Option<Clip> {
    match state {
        FaceState::Idle if size == Size::Mini => None,
        FaceState::Idle => Some(Clip::Look),
        FaceState::Working => Some(Clip::Scan),
        FaceState::Done => None,
    }
}

/// The shut-eyes frame's opacity: one blink, then a double blink, every 4.8 s (`blinkFace`).
/// `phase` spreads faces apart so a crew never blinks in unison. It stays inside the long stretch
/// with open eyes, so a face is awake on the first frame and in a picture taken of it.
pub(super) fn blink(phase: f32) -> Cycle {
    Cycle {
        period: 4.8,
        phase: phase * 0.34 - 0.18,
        stops: &[
            (0.0, 0.0),
            (0.22, 0.0),
            (0.2201, 1.0),
            (0.245, 1.0),
            (0.2451, 0.0),
            (0.74, 0.0),
            (0.7401, 1.0),
            (0.765, 1.0),
            (0.7651, 0.0),
            (0.81, 0.0),
            (0.8101, 1.0),
            (0.83, 1.0),
            (0.8301, 0.0),
            (1.0, 0.0),
        ],
        still: 0.0,
        fps: BLINK_FPS,
    }
}

/// The tapped face shows its loved frame for the length of the design's reaction (1.11 s),
/// then holds it hidden. A loop's opacity multiplies the element's own, so the frame's own
/// opacity stays 1.
pub(super) fn loved() -> LoopSpec {
    const SHOW: &[Beat] = &[
        Beat::new(0.0).opacity(1.0),
        Beat::new(1.11).opacity(1.0),
        Beat::new(1.12).opacity(0.0),
    ];
    LoopSpec::sequence(Sequence::new(SHOW))
}
