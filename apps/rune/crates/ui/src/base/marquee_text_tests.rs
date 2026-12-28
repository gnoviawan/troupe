//! `@keyframes termul-marquee`: hold, sweep to the tail, hold, sweep back, hold.

use super::{STOPS, beats, period};

/// The offset the loop draws at `f` of its period, linearly between beats with each segment's
/// easing (as `Sequence` samples).
fn x_at(overflow: f32, f: f64) -> f32 {
    let p = period(overflow);
    let b = beats(overflow, p);
    let t = f * p;
    let i = b.windows(2).position(|w| t < w[1].at).unwrap_or(b.len() - 2);
    let (a, z) = (b[i], b[i + 1]);
    let k = z.easing.eval(((t - a.at) / (z.at - a.at)).clamp(0.0, 1.0) as f32);
    a.translate[0] + (z.translate[0] - a.translate[0]) * k
}

#[test]
fn the_marquee_holds_at_the_start_the_tail_and_the_start_again() {
    let overflow = 40.0;
    for f in [0.0, 0.05, 0.10, STOPS[0]] {
        assert_eq!(x_at(overflow, f), 0.0, "holds at the start at {f}");
    }
    for f in [STOPS[1], 0.50, STOPS[2]] {
        assert!((x_at(overflow, f) + overflow).abs() < 1e-3, "holds at the tail at {f}: {}", x_at(overflow, f));
    }
    for f in [STOPS[3], 0.9, 0.999] {
        assert!(x_at(overflow, f).abs() < 1e-3, "holds back at the start at {f}: {}", x_at(overflow, f));
    }
    let mid = x_at(overflow, (STOPS[0] + STOPS[1]) / 2.0);
    assert!(mid < 0.0 && mid > -overflow, "sweeps between the holds: {mid}");
}

#[test]
fn the_loop_lasts_six_to_sixteen_seconds() {
    assert_eq!(period(0.0), 6.0);
    assert!((period(100.0) - 9.0).abs() < 1e-9);
    assert_eq!(period(10_000.0), 16.0);
}
