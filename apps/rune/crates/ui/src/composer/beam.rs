//! `ComposerBeamShell` (`border-beam`, `size="md"`, `colorVariant="mono"`): while a chat's turn
//! runs, a light runs clockwise around the composer's edge, one lap every 1.96 s.
//!
//! The web client masks a spinning conic gradient to the border ring and a soft band inside it.
//! Rune has neither a conic gradient nor a mask, so the beam is built from what it has: a fan of
//! wedges, each a little brighter towards the head (the conic gradient), drawn as an icon and
//! turned by a rotation loop about the surface's centre, clipped to the surface's corners. Over
//! it lies a blurred copy of the surface's own fill, inset a point, which hides the sweep
//! everywhere but the rim and lets it bleed a few points inward: the border ring and the inner
//! glow in one. It sits under the surface's content and over its fill and border.
//!
//! The cover is a shadow, not a blurred layer (`El::blur`): a shadow is the same Gaussian-blurred
//! rounded rect, interior and all, and the web's CPU canvas draws it. That canvas refuses a frame
//! with a blurred layer and leaves the last one up, so a turn that runs for a minute froze the
//! page on the frame before Send (#2523).
//!
//! The fan is an icon, not a `Shape`: a rotation loop turns only an element's icon, so a shape
//! under one stays still.

use std::sync::OnceLock;

use rune::{Color, El, Icon, LoopSpec, Shadow, el, icon};
use theme::Tokens;

/// One lap, as `border-beam`'s default `md` duration.
const LAP: f64 = 1.96;
/// The turning fan's side, in points: its centre sits on the surface's centre, so it covers any
/// composer up to 1600 points across the diagonal (the chat column is 768 wide).
const SIDE: f32 = 1600.0;
/// The fan's element is `SIDE / MAGNIFY` across, scaled up by `MAGNIFY`. Rune rasterizes a still
/// icon at its scaled size up to 8x and magnifies the rest, so 64x draws the fan from 200 px
/// (times the display scale). Each wedge walks the whole raster on the CPU: at 8x that was
/// 1600 px, and the page stalled for seconds on the frame a running chat opened. The fan only
/// changes with the angle, so the magnified raster stays smooth.
const MAGNIFY: f32 = 64.0;
/// Wedges in one lap: 2 degrees each, fine enough that neighbours differ by a few percent.
const WEDGES: usize = 180;
/// The head's opacity over the surface. The cover lets a little over half of it through at the
/// rim, which lands near the web's stroke and glow together.
const PEAK: f32 = 0.5;
/// How far in the cover starts, and its blur (sigma; the shadow's CSS blur is twice it): the rim
/// shows through, fading out over some 8 points inward.
const COVER_INSET: f32 = 1.0;
const COVER_BLUR: f32 = 3.0;

/// The beam layer for a surface of corner `radius` filled with `surface`, in the foreground
/// colour (`mono`: light on dark, dark on light). Mount it as the surface's first child, only
/// while the turn runs.
pub fn beam(t: &Tokens, key: &str, radius: f32, surface: Color) -> El {
    let sweep = icon(fan(), SIDE / MAGNIFY)
        .key(format!("{key}-beam-sweep"))
        .color(t.colors.foreground)
        .scale(MAGNIFY);
    // Reduced motion: the light holds still at the start of its lap (`motion.md`).
    let sweep = if crate::motion::reduced_motion() { sweep } else { sweep.looping(LoopSpec::rotation(LAP)) };
    let cover = el()
        .key(format!("{key}-beam-cover"))
        .pin(
            Some(COVER_INSET),
            Some(COVER_INSET),
            Some(COVER_INSET),
            Some(COVER_INSET),
        )
        .radius((radius - COVER_INSET).max(0.0))
        .box_shadow(Shadow {
            blur: 2.0 * COVER_BLUR,
            color: surface,
            ..Shadow::default()
        });
    el().key(format!("{key}-beam"))
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .center()
        .clip_rounded(radius)
        .a11y_hidden()
        .child(sweep)
        .child(cover)
}

/// The conic gradient as wedges from the centre of a 200-unit box, clockwise from the top, in
/// the element's colour.
fn fan() -> &'static Icon {
    static ICON: OnceLock<Icon> = OnceLock::new();
    ICON.get_or_init(|| {
        let point = |f: f32| {
            let a = f * std::f32::consts::TAU;
            (100.0 + 100.0 * a.sin(), 100.0 - 100.0 * a.cos())
        };
        let mut body = String::new();
        for i in 0..WEDGES {
            let (f0, f1) = (i as f32 / WEDGES as f32, (i + 1) as f32 / WEDGES as f32);
            let alpha = PEAK * strength((f0 + f1) / 2.0);
            if alpha <= 0.0 {
                continue;
            }
            let ((x0, y0), (x1, y1)) = (point(f0), point(f1));
            body.push_str(&format!(
                r#"<path d="M100 100L{x0:.3} {y0:.3}L{x1:.3} {y1:.3}Z" fill="currentColor" fill-opacity="{alpha:.4}"/>"#
            ));
        }
        Icon {
            name: "TroupeComposerBeam",
            view: 200.0,
            body: Box::leak(body.into_boxed_str()),
        }
    })
}

/// The beam's strength at `f` of a lap from the top: the web's ring mask (a long tail from 30 %
/// to 95 %) carrying its brighter sweep (54 % to 78 %, headed at 66 %).
pub(crate) fn strength(f: f32) -> f32 {
    const MASK: [(f32, f32); 10] = [
        (0.0, 0.0),
        (0.30, 0.0),
        (0.36, 0.1),
        (0.44, 0.35),
        (0.52, 1.0),
        (0.80, 1.0),
        (0.86, 0.35),
        (0.92, 0.1),
        (0.95, 0.0),
        (1.0, 0.0),
    ];
    const SWEEP: [(f32, f32); 11] = [
        (0.0, 0.0),
        (0.54, 0.0),
        (0.57, 0.1),
        (0.60, 0.3),
        (0.63, 0.6),
        (0.66, 0.75),
        (0.69, 0.6),
        (0.72, 0.3),
        (0.75, 0.1),
        (0.78, 0.0),
        (1.0, 0.0),
    ];
    lerp(&MASK, f) * (0.3 + 0.7 * lerp(&SWEEP, f) / 0.75)
}

/// Piecewise-linear `stops` at `f`.
fn lerp(stops: &[(f32, f32)], f: f32) -> f32 {
    for pair in stops.windows(2) {
        let ((x0, y0), (x1, y1)) = (pair[0], pair[1]);
        if f <= x1 {
            return if x1 > x0 {
                y0 + (y1 - y0) * ((f - x0) / (x1 - x0)).clamp(0.0, 1.0)
            } else {
                y1
            };
        }
    }
    stops.last().map_or(0.0, |s| s.1)
}
