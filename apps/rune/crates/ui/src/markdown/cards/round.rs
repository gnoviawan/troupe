//! The standard library's charts of a few numbers: rings, a radar, and one bar cut in parts.

use std::f32::consts::{FRAC_PI_2, TAU};

use rune::{Color, El, LineCap, Path, Shape, canvas_with, el, row, text};
use theme::Tokens;

use super::chart::{Series, shown};
use super::plot::{Slice, Written, keyed_parts, ring};
use crate::type_::{TEXT_XS, floored};

/// How many labels a radar has room for.
pub(super) const MAX_SPOKES: usize = 12;
/// A radar's room, its centre and its reach. It fits the narrowest phone.
const ROOM: [f32; 2] = [304.0, 200.0];
const REACH: f32 = 70.0;
/// How wide a radar's label may be.
const LABEL_W: f32 = 76.0;

/// `RadialChart`: a ring for each value, all of the way round for the largest.
pub(super) fn rings(t: &'static Tokens, key: &str, slices: Vec<Slice>) -> El {
    const SIDE: f32 = 160.0;
    let most = slices.iter().map(|s| s.value).fold(f32::EPSILON, f32::max);
    let parts: Vec<(f32, Color)> = slices.iter().map(|s| (s.value / most, s.ink)).collect();
    let track = t.colors.muted;
    let picture = canvas_with(move |[w, _], _| {
        let r = w / 2.0;
        let wide = (r * 0.75 / parts.len().max(1) as f32).min(16.0);
        parts.iter().enumerate().fold(Shape::new(), |shape, (n, (part, ink))| {
            let outer = r - n as f32 * wide;
            let inner = outer - wide + 3.0;
            shape.fill_path(&ring(r, inner, outer, 0.0, 1.0), track).fill_path(&ring(r, inner, outer, 0.0, part.max(0.004)), *ink)
        })
    });
    keyed_parts(t, key, "Radial chart", &slices, Written::Value, picture.size(SIDE, SIDE))
}

/// `SingleStackedBarChart`: the parts of one whole, end to end.
pub(super) fn bar(t: &'static Tokens, key: &str, slices: Vec<Slice>) -> El {
    let parts = slices.iter().filter(|s| s.value > 0.0).map(|s| {
        let said = format!("{} {}", s.name, shown(s.value));
        el().grow(s.value).flex_basis(0.0).min_w(1.0).h(14.0).radius(3.0).fill(s.ink).help(said)
    });
    let bar = row().w_full().min_w(0.0).gap(2.0).children(parts);
    keyed_parts(t, key, "Stacked bar", &slices, Written::Both, bar)
}

/// The point at `reach` of the way out on spoke `n` of `count`, the first one straight up.
fn on_spoke(n: usize, count: usize, reach: f32) -> [f32; 2] {
    let angle = n as f32 / count as f32 * TAU - FRAC_PI_2;
    [ROOM[0] / 2.0 + reach * angle.cos(), ROOM[1] / 2.0 + reach * angle.sin()]
}

/// `RadarChart`: each label a spoke from zero to the largest value, each series a shape across
/// them. None with fewer than three labels, or nothing over zero.
pub(super) fn radar(t: &'static Tokens, key: &str, labels: &[String], series: &[Series]) -> Option<El> {
    let c = &t.colors;
    let count = labels.len().min(MAX_SPOKES);
    let value = |s: &Series, n: usize| s.values.get(n).copied().filter(|v| v.is_finite()).unwrap_or(0.0).max(0.0);
    let most = series.iter().flat_map(|s| (0..count).map(move |n| value(s, n))).fold(0.0, f32::max);
    if count < 3 || most <= 0.0 {
        return None;
    }
    let shapes: Vec<(Vec<[f32; 2]>, Color)> = series.iter().map(|s| ((0..count).map(|n| on_spoke(n, count, REACH * value(s, n) / most)).collect(), s.ink)).collect();
    let grid = c.border;
    let web = canvas_with(move |_, _| {
        let spoke = |reach: f32| (0..count).map(move |n| on_spoke(n, count, reach));
        let mut shape = Shape::new();
        for part in [0.25, 0.5, 0.75, 1.0] {
            let mut round: Vec<[f32; 2]> = spoke(REACH * part).collect();
            round.push(round[0]);
            shape = shape.stroke(round, 1.0, grid);
        }
        for end in spoke(REACH) {
            shape = shape.line([ROOM[0] / 2.0, ROOM[1] / 2.0], end, 1.0, LineCap::Butt, grid);
        }
        for (points, ink) in &shapes {
            let mut edge = points.clone();
            edge.push(points[0]);
            shape = shape.fill_path(&Path::new().polygon(points.clone()), ink.alpha(0.16)).stroke(edge, 2.0, *ink);
            for [x, y] in points {
                shape = shape.rounded_rect([x - 3.0, y - 3.0, 6.0, 6.0], 3.0, *ink);
            }
        }
        shape
    });
    let names = labels.iter().take(count).enumerate().map(|(n, label)| {
        let [x, y] = on_spoke(n, count, REACH + 14.0);
        let values = series.iter().map(|s| format!("{} {}", s.name, shown(s.values.get(n).copied().unwrap_or(f32::NAN))));
        let said = format!("{label}: {}", values.collect::<Vec<_>>().join(", "));
        // A label beside the web starts or ends at it; one over or under it is centred.
        let aside = (x - ROOM[0] / 2.0) / (REACH + 14.0);
        let left = (x - LABEL_W / 2.0 * (1.0 - aside)).clamp(0.0, ROOM[0] - LABEL_W);
        let words = text(label.clone()).font(floored(TEXT_XS)).color(c.muted_foreground).truncate().max_w_full();
        let place = row().absolute(left, y - floored(TEXT_XS).line_height / 2.0).w(LABEL_W).role("listitem").label(said.clone()).help(said).child(words);
        if aside > 0.3 { place } else if aside < -0.3 { place.justify_end() } else { place.justify_center() }
    });
    let web = el().size(ROOM[0], ROOM[1]).child(web.absolute(0.0, 0.0).size(ROOM[0], ROOM[1]).a11y_hidden()).children(names);
    Some(row().key(key.to_owned()).role("list").label("Radar chart").w_full().justify_center().child(web))
}

#[cfg(test)]
#[path = "round_tests.rs"]
mod tests;
