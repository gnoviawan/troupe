//! The charts rune-kit has no form for: filled and stacked areas, stacked bars, scattered points,
//! pies and donuts. Values read without a pointer from the axis, the legend and each mark's name;
//! resting on one shows it too.

use std::f32::consts::{FRAC_PI_2, TAU};

use rune::{Color, El, LineCap, Path, Shape, canvas_with, col, el, row, text};
use theme::Tokens;

use super::chart::{Series, shown};
use super::functions;
use crate::base::diff_stat_counts::tabular;
use crate::type_::{TEXT_XS, TEXT_XS_MEDIUM, floored};

/// How many points a scatter chart names one by one; the rest are drawn and counted.
const MAX_NAMED: usize = 80;

/// An axis: its ends, on whole steps, and the steps between them.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Scale {
    lo: f32,
    hi: f32,
    ticks: Vec<f32>,
}

impl Scale {
    /// Room for `values`, from zero when `zero`.
    pub fn over(values: impl Iterator<Item = f32>, zero: bool) -> Scale {
        let (mut lo, mut hi) = values.filter(|v| v.is_finite()).fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), v| (lo.min(v), hi.max(v)));
        if zero || lo > hi {
            (lo, hi) = (lo.min(0.0), hi.max(0.0));
        }
        // Steps too small for the numbers beside them would all be the same number.
        let most = lo.abs().max(hi.abs());
        if hi - lo <= f32::EPSILON.max(most * 1e-6) {
            let room = (most * 1e-3).max(1.0);
            (lo, hi) = if zero && lo >= 0.0 { (0.0, hi.max(1.0)) } else { (lo - room, hi + room) };
        }
        let raw = (hi - lo) / 4.0;
        let power = 10f32.powf(raw.log10().floor());
        let step = [1.0, 2.0, 2.5, 5.0, 10.0].into_iter().map(|s| s * power).find(|s| raw <= s * 1.0001).unwrap_or(raw);
        let (first, last) = ((lo / step + 1e-4).floor(), (hi / step - 1e-4).ceil());
        let ticks: Vec<f32> = (0..=(last - first).clamp(1.0, 12.0) as usize).map(|n| (first + n as f32) * step).collect();
        Scale { lo: ticks[0], hi: ticks[ticks.len() - 1], ticks }
    }

    fn share(&self, v: f32) -> f32 {
        (v - self.lo) / (self.hi - self.lo)
    }
}

/// The marks' own drawing in a plot of this size.
type Marks = Box<dyn Fn([f32; 2], Shape) -> Shape>;

/// A plot between its axes: `under` it the names of the places along it, `over` it what names
/// the marks.
fn frame(t: &'static Tokens, key: &str, name: &str, y: Scale, height: f32, marks: Marks, over: El, under: El) -> El {
    let c = &t.colors;
    let lh = floored(TEXT_XS).line_height;
    // Each label is centred on its line, so the column starts half a line above the plot.
    let mut axis = col().h(height + lh).offset(0.0, -lh / 2.0).items_end().a11y_hidden();
    let mut top = 0.0;
    for tick in y.ticks.iter().rev() {
        let at = (1.0 - y.share(*tick)) * height;
        axis = axis.child(el().h((at - top).max(0.0))).child(text(shown(*tick)).font(tabular(floored(TEXT_XS))).color(c.muted_foreground).single_line().h(lh));
        top = at.max(top) + lh;
    }
    let (grid, zero) = (c.border, c.muted_foreground.alpha(0.5));
    let plot = canvas_with(move |[w, h], _| {
        let lines = y.ticks.iter().fold(Shape::new(), |shape, tick| {
            let at = (1.0 - y.share(*tick)) * h;
            shape.line([0.0, at], [w, at], 1.0, LineCap::Butt, if *tick == 0.0 { zero } else { grid })
        });
        marks([w, h], lines)
    });
    let plot = el().w_full().h(height).child(plot.absolute(0.0, 0.0).w_full().h_full().a11y_hidden()).child(over.absolute(0.0, 0.0).w_full().h_full());
    row()
        .key(key.to_owned())
        .role("group")
        .label(name.to_owned())
        .w_full()
        .min_w(0.0)
        .gap(6.0)
        .items_start()
        .pt(lh / 2.0)
        .child(axis)
        .child(col().grow(1.0).min_w(0.0).gap(6.0).child(plot).child(under))
}

/// The names of `labels.len()` equal places along the axis, at most `most` of them, each under
/// the middle of the places it stands for.
fn places(t: &'static Tokens, labels: &[String], most: usize) -> El {
    // An odd number of places has a middle one.
    let every = labels.len().div_ceil(most.max(1)) | 1;
    let every = if labels.len() <= most { 1 } else { every };
    row().w_full().min_w(0.0).a11y_hidden().children(labels.chunks(every).map(|chunk| {
        let middle = chunk.get(every / 2).or(chunk.last()).cloned().unwrap_or_default();
        let words = text(middle).font(floored(TEXT_XS)).color(t.colors.muted_foreground).truncate().max_w_full();
        row().flex_basis(0.0).grow(chunk.len() as f32).min_w(0.0).px(1.0).justify_center().child(words)
    }))
}

/// One place of the axis for each label, which names every series' value there.
fn bands(labels: &[String], series: &[Series]) -> El {
    row().role("list").children(labels.iter().enumerate().map(|(n, label)| {
        let values = series.iter().filter_map(|s| Some(format!("{} {}", s.name, shown(*s.values.get(n).filter(|v| v.is_finite())?))));
        let said = format!("{label}: {}", values.collect::<Vec<_>>().join(", "));
        el().grow(1.0).flex_basis(0.0).min_w(0.0).h_full().role("listitem").label(said.clone()).help(said)
    }))
}

/// Where each series starts and ends at each place: from zero, or on the one before. A missing
/// value has no end, and what is on it stands where it would have.
fn layers(series: &[Series], places: usize, stacked: bool) -> Vec<Vec<(f32, f32)>> {
    // What falls under zero stacks downwards from it.
    let groups = series.iter().map(|s| s.group + 1).max().unwrap_or(1);
    let mut ends = vec![vec![(0.0f32, 0.0f32); places]; groups];
    let layer = |s: &Series| {
        let at = |(n, end): (usize, &mut (f32, f32))| {
            let v = s.values.get(n).copied().filter(|v| v.is_finite()).unwrap_or(f32::NAN);
            if !stacked {
                return (0.0, v);
            }
            let side = if v < 0.0 { &mut end.1 } else { &mut end.0 };
            let from = *side;
            if v.is_nan() {
                return (from, v);
            }
            *side += v;
            (from, *side)
        };
        ends[s.group].iter_mut().enumerate().map(at).collect()
    };
    series.iter().map(layer).collect()
}

/// Bars one on another; the series of each group make a bar of their own.
pub(super) fn stacked_bars(t: &'static Tokens, key: &str, name: &str, labels: &[String], series: &[Series], height: f32) -> El {
    let layers = layers(series, labels.len(), true);
    let y = Scale::over(layers.iter().flatten().flat_map(|(from, to)| [*from, *to]), true);
    let inks: Vec<(Color, usize)> = series.iter().map(|s| (s.ink, s.group)).collect();
    let groups = inks.iter().map(|(_, group)| group + 1).max().unwrap_or(1) as f32;
    let (scale, count) = (y.clone(), labels.len());
    let marks: Marks = Box::new(move |[w, h], mut shape| {
        let band = w / count.max(1) as f32;
        let bar = (band * 0.64 / groups - 2.0 * (groups - 1.0) / groups).clamp(2.0, 48.0);
        for (layer, (ink, group)) in layers.iter().zip(&inks) {
            // The bars of one place sit side by side around its middle.
            let aside = (*group as f32 - (groups - 1.0) / 2.0) * (bar + 2.0) - bar / 2.0;
            for (n, (from, to)) in layer.iter().enumerate().filter(|(_, (from, to))| to.is_finite() && from != to) {
                let (a, b) = ((1.0 - scale.share(*from)) * h, (1.0 - scale.share(*to)) * h);
                // A line of the page between one part and the next.
                let (top, tall) = (a.min(b), ((a - b).abs() - 2.0).max(1.0));
                shape = shape.rounded_rect([(n as f32 + 0.5) * band + aside, top, bar, tall], 2.0, *ink);
            }
        }
        shape
    });
    frame(t, key, name, y, height, marks, bands(labels, series), places(t, labels, 8))
}

/// How a line goes from one value to the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Curve {
    Straight,
    /// Bends without passing the values at either end of a step.
    Smooth,
    /// Level, with a jump halfway.
    Steps,
}

impl Curve {
    fn through(self, points: &[[f32; 2]]) -> Vec<[f32; 2]> {
        let mut out = points.first().copied().into_iter().collect::<Vec<_>>();
        for pair in points.windows(2) {
            let ([x0, y0], [x1, y1]) = (pair[0], pair[1]);
            match self {
                Curve::Straight => {}
                Curve::Smooth => out.extend((1..8).map(|n| {
                    let at = n as f32 / 8.0;
                    [x0 + (x1 - x0) * at, y0 + (y1 - y0) * at * at * (3.0 - 2.0 * at)]
                })),
                Curve::Steps => out.extend([[(x0 + x1) / 2.0, y0], [(x0 + x1) / 2.0, y1]]),
            }
            out.push([x1, y1]);
        }
        out
    }
}

/// What is filled between a line and the axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Fill {
    None,
    Each,
    /// Each series on the one before.
    Stacked,
}

/// Lines, with the room under them filled as `under` says.
#[allow(clippy::too_many_arguments)]
pub(super) fn areas(t: &'static Tokens, key: &str, name: &str, labels: &[String], series: &[Series], under: Fill, curve: Curve, height: f32) -> El {
    let stacked = under == Fill::Stacked;
    let layers = layers(series, labels.len(), stacked);
    let y = Scale::over(layers.iter().flatten().flat_map(|(from, to)| [if under == Fill::None { *to } else { *from }, *to]), under != Fill::None);
    let inks: Vec<Color> = series.iter().map(|s| s.ink).collect();
    let (scale, count) = (y.clone(), labels.len());
    let marks: Marks = Box::new(move |[w, h], mut shape| {
        let at = |n: usize, v: f32| [(n as f32 + 0.5) * w / count.max(1) as f32, (1.0 - scale.share(v)) * h];
        for (layer, ink) in layers.iter().zip(&inks) {
            // A gap in the values is a gap in the area.
            for run in layer.iter().enumerate().collect::<Vec<_>>().split(|(_, (_, to))| !to.is_finite()).filter(|run| !run.is_empty()) {
                let line: Vec<[f32; 2]> = curve.through(&run.iter().map(|(n, (_, to))| at(*n, *to)).collect::<Vec<_>>());
                if let [[x, y]] = line[..] {
                    shape = shape.rounded_rect([x - 3.0, y - 3.0, 6.0, 6.0], 3.0, *ink);
                    continue;
                }
                if under != Fill::None {
                    let mut fill = curve.through(&run.iter().map(|(n, (from, _))| at(*n, *from)).collect::<Vec<_>>());
                    fill.reverse();
                    shape = shape.fill(line.iter().copied().chain(fill).collect::<Vec<_>>(), ink.alpha(if stacked { 0.5 } else { 0.18 }));
                }
                shape = shape.stroke(line, 2.0, *ink);
            }
        }
        shape
    });
    frame(t, key, name, y, height, marks, bands(labels, series), places(t, labels, 8))
}

/// One point, and what the size of its mark stands for.
#[derive(Clone, Copy)]
pub(super) struct Dot {
    pub at: [f32; 2],
    pub size: Option<f32>,
}

/// One set of points of a scatter chart.
pub(super) struct Dots {
    pub name: String,
    pub at: Vec<Dot>,
    pub ink: Color,
}

pub(super) fn scatter(t: &'static Tokens, key: &str, name: &str, across: &str, sets: Vec<Dots>, height: f32) -> El {
    let all = || sets.iter().flat_map(|s| &s.at);
    let (x, y) = (Scale::over(all().map(|p| p.at[0]), false), Scale::over(all().map(|p| p.at[1]), false));
    let most = all().filter_map(|p| p.size).fold(0.0, f32::max);
    // The area of a mark, not its width, stands for its size.
    let radius = move |size: Option<f32>| size.filter(|_| most > 0.0).map_or(4.0, |s| 3.0 + 11.0 * (s.max(0.0) / most).sqrt());
    let named = sets.iter().flat_map(|s| s.at.iter().map(move |p| (s, *p))).take(MAX_NAMED).map(|(s, Dot { at: [px, py], size })| {
        let who = if sets.len() > 1 { format!("{}, ", s.name) } else { String::new() };
        let across = if across.is_empty() { "x" } else { across };
        let size = size.map(|z| format!(", size {}", shown(z))).unwrap_or_default();
        let said = format!("{who}{across} {}, {} {}{size}", shown(px), if sets.len() > 1 { "value" } else { &s.name }, shown(py));
        let spot = el().size(16.0, 16.0).offset(-8.0, -8.0).role("listitem").label(said.clone()).help(said);
        let line = row().w_full().h(0.0).child(el().w_frac(x.share(px))).child(row().w(0.0).h(0.0).child(spot));
        col().absolute(0.0, 0.0).w_full().h_full().child(el().h_frac(1.0 - y.share(py))).child(line)
    });
    let more = all().count().saturating_sub(MAX_NAMED);
    let rest = (more > 0).then(|| el().absolute(0.0, 0.0).size(1.0, 1.0).role("listitem").label(format!("{more} more points")));
    let over = el().role("list").children(named).children(rest);
    let page = t.colors.card;
    let points: Vec<([f32; 2], f32, Color)> = sets.iter().flat_map(|s| s.at.iter().map(|p| ([x.share(p.at[0]), 1.0 - y.share(p.at[1])], radius(p.size), s.ink))).collect();
    let marks: Marks = Box::new(move |[w, h], shape| {
        points.iter().fold(shape, |shape, ([px, py], r, ink)| {
            let dot = |r: f32| [px * w - r, py * h - r, r * 2.0, r * 2.0];
            // A ring of the page keeps points that meet apart.
            shape.rounded_rect(dot(r + 1.0), r + 1.0, page).rounded_rect(dot(*r), *r, if *r > 4.0 { ink.alpha(0.7) } else { *ink })
        })
    });
    let end = x.ticks.len() - 1;
    let under = row().w_full().justify_between().a11y_hidden().children(x.ticks.iter().enumerate().map(|(n, tick)| {
        // Every tick is as wide as nothing, so it sits on its place.
        let words = text(shown(*tick)).font(tabular(floored(TEXT_XS))).color(t.colors.muted_foreground).single_line();
        let place = row().w(0.0).child(words);
        if n == 0 { place } else if n == end { place.justify_end() } else { place.justify_center() }
    }));
    frame(t, key, name, y, height, marks, over, under)
}

/// One part of a whole.
pub(super) struct Slice {
    pub name: String,
    pub value: f32,
    pub ink: Color,
}

/// How a pie's legend writes its parts.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Written {
    Value,
    Share,
    Both,
}

/// The shape of a pie.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Pie {
    pub donut: bool,
    /// The upper half of one.
    pub half: bool,
}

/// The ring between two radii from `from` to `to`, shares of a turn from the top.
pub(super) fn ring(centre: f32, inner: f32, outer: f32, from: f32, to: f32) -> Path {
    // Straight steps short enough to look round.
    let steps = ((to - from) * 96.0).ceil().max(1.0) as usize;
    let at = |r: f32, turn: f32| {
        let angle = turn * TAU - FRAC_PI_2;
        [centre + r * angle.cos(), centre + r * angle.sin()]
    };
    let step = |n: usize| from + (to - from) * n as f32 / steps as f32;
    let mut points: Vec<[f32; 2]> = (0..=steps).map(|n| at(outer, step(n))).collect();
    if inner > 0.0 {
        points.extend((0..=steps).rev().map(|n| at(inner, step(n))));
    } else {
        points.push([centre, centre]);
    }
    Path::new().polygon(points)
}

/// `picture` beside a list that names every part of it and its value.
pub(super) fn keyed_parts(t: &'static Tokens, key: &str, name: &str, slices: &[Slice], written: Written, picture: El) -> El {
    let c = &t.colors;
    let total: f64 = slices.iter().map(|s| f64::from(s.value)).sum();
    let share = move |v: f32| {
        let percent = f64::from(v) / total * 100.0;
        functions::format(percent, "percent", Some(if percent < 10.0 { 1.0 } else { 0.0 }), None).unwrap_or_default()
    };
    let list = slices.iter().map(|s| {
        let value = match written {
            Written::Value => shown(s.value),
            Written::Share => share(s.value),
            Written::Both => format!("{} · {}", shown(s.value), share(s.value)),
        };
        let mark = el().size(8.0, 8.0).radius(2.0).mt((floored(TEXT_XS).line_height - 8.0) / 2.0).fill(s.ink).a11y_hidden();
        let words = text(s.name.clone()).font(floored(TEXT_XS)).color(c.foreground).wrap().grow(1.0).shrink().min_w(0.0);
        row().role("listitem").w_full().min_w(0.0).gap(8.0).items_start().child(mark).child(words).child(text(value).font(tabular(floored(TEXT_XS_MEDIUM))).color(c.muted_foreground).single_line())
    });
    let list = col().role("list").grow(1.0).flex_basis(160.0).min_w(0.0).gap(6.0).children(list);
    row()
        .key(key.to_owned())
        .role("group")
        .label(name.to_owned())
        .w_full()
        .min_w(0.0)
        .flex_wrap()
        .gap(20.0)
        .items_center()
        .child(picture.a11y_hidden())
        .child(list)
}

/// A pie or donut, whole or half.
pub(super) fn pie(t: &'static Tokens, key: &str, name: &str, slices: Vec<Slice>, Pie { donut, half }: Pie, written: Written) -> El {
    const SIDE: f32 = 160.0;
    let total: f64 = slices.iter().map(|s| f64::from(s.value)).sum();
    let parts: Vec<(f32, Color)> = slices.iter().map(|s| ((f64::from(s.value) / total) as f32, s.ink)).collect();
    let picture = canvas_with(move |[w, _], _| {
        let (r, inner) = (w / 2.0, if donut { w * 0.31 } else { 0.0 });
        // Half a pie is a quarter turn to either side of the top.
        let (first, turn) = if half { (-0.25, 0.5) } else { (0.0, 1.0) };
        // Two px of the page between slices, at the middle of the ring.
        let gap = if parts.len() > 1 { 2.0 / (TAU * (r + inner) / 2.0) } else { 0.0 };
        let mut from = first;
        parts.iter().fold(Shape::new(), |shape, (part, ink)| {
            let start = from;
            from += part * turn;
            let end = (from - gap).max(start + gap * 0.25);
            shape.fill_path(&ring(r, inner, r, start, end), *ink)
        })
    });
    keyed_parts(t, key, name, &slices, written, picture.size(SIDE, if half { SIDE / 2.0 } else { SIDE }))
}

#[cfg(test)]
#[path = "plot_tests.rs"]
mod tests;
