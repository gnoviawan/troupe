//! `ShimmerText` (`components/ui/shimmer-text.tsx`, `.t-shimmer` in `index.css`): a loading label
//! in `shimmer-base` with a `shimmer-highlight` band sweeping across its glyphs, left to right,
//! once every `--shimmer-dur`, at a constant speed.
//!
//! The CSS paints a `linear-gradient(90deg, transparent 40%, highlight 50%, transparent 60%)`
//! at `background-size: 400%` into the glyphs and moves it from `background-position: 100%` to
//! `0%`. For a label `w` wide that is a band `0.8 w` across, bright at its centre and fading
//! linearly to nothing at its edges, whose centre runs from `-w` to `2 w`: on the label for 60%
//! of the period, off it for the rest. Rune has no text-clipped gradient, so the band is the
//! toolkit's shimmer shape: a window with linear soft edges slides across the label while a
//! bright copy inside it slides back by the same amount, so the copy stays on the dim glyphs.
//! Reduced motion shows the base colour only, as the CSS does (`animation: none` parks the band
//! off the label): the toolkit would hold the slide at its midpoint, on the label, so the band is
//! left out instead. The app passes the window's setting in each build (`sync_reduced_motion`).

use std::cell::Cell;

use rune::{Easing, El, LoopSpec, TextStyle, el, text};
use theme::Tokens;

/// The band's width, in label widths (`transparent 40%` to `transparent 60%` of `400%`).
pub const BAND: f32 = 0.8;
/// Where the band's left edge starts and ends each period, in label widths.
const FROM: f32 = -1.0 - BAND / 2.0;
const TO: f32 = 2.0 - BAND / 2.0;

thread_local! {
    static REDUCED: Cell<bool> = const { Cell::new(false) };
}

/// The window reduces motion (`Cx::is_reduced_motion`): the app sets it at the top of each build,
/// before any shimmer is drawn. A flag rather than a parameter because the shimmer's callers
/// (thought, tool call, worktree card and step rows) have no `Cx` and their chat `Ctx` carries no
/// motion setting. (A wrapper loop hiding the band instead would be a cycle with children, which
/// the toolkit's loop-only step refuses, so every frame would paint the whole scene again.)
/// Streaming prose does not read it: a reply draws new words on the arrival frame
/// (`markdown::stream_reveal`), the same result reduced motion used to force.
pub fn sync_reduced_motion(on: bool) {
    REDUCED.with(|r| r.set(on));
}

/// The window's reduced-motion setting, as last synced by [`sync_reduced_motion`].
pub fn reduced_motion() -> bool {
    REDUCED.with(Cell::get)
}

/// One line, cut with "…" when its box is narrower than the label (`className="block truncate"`
/// on the React side): a long command or path never pushes past its row. The band and its
/// bright copy size to the box the label was given, not to the whole label, so the copy cuts at
/// the same "…" as the dim glyphs under it.
pub fn shimmer_text(t: &Tokens, s: impl Into<String>, font: TextStyle, still: bool) -> El {
    let s = s.into();
    let base = text(s.clone()).font(font).color(t.colors.shimmer_base).single_line().truncate().min_w(0.0);
    if still || reduced_motion() {
        return base;
    }
    let (w, _) = rune::text::measure(&s, &[], font, None);
    if w <= 0.0 {
        return base;
    }
    // The fade runs from each edge of the band to its centre; for a cut label the box is
    // narrower than `w`, and the toolkit clamps a fade wider than its box.
    let fade = w * BAND / 2.0;
    let period = f64::from(t.numbers.shimmer_dur) / 1000.0;
    // A slide moves in fractions of the sliding node's own width: both nodes are the band's width.
    let sweep = |from: f32, to: f32| LoopSpec::slide(period, [from, 0.0], [to, 0.0]).easing(Easing::LINEAR);
    let (from, to) = (FROM / BAND, TO / BAND);
    // The copy is the box's width (the band's `1 / BAND`), so it truncates where `base` does.
    let copy = text(s).font(font).color(t.colors.shimmer_highlight).single_line().truncate().absolute(0.0, 0.0).w_frac(1.0 / BAND);
    let lit = el().key("shimmer-lit").absolute(0.0, 0.0).w_full().h_full().looping(sweep(-from, -to)).child(copy);
    let window = el()
        .key("shimmer-band")
        .absolute(0.0, 0.0)
        .w_frac(BAND)
        .h_full()
        .clip_fade_linear(fade, 0.0, fade, 0.0)
        .looping(sweep(from, to))
        .child(lit);
    // Fits its label, shrinks below it in a narrow row, and never stretches across a column.
    el().w_fit().shrink().min_w(0.0).child(base).child(window.a11y_hidden())
}
