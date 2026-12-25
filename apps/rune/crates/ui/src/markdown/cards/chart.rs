//! A card's charts: one series of bars and any lines on rune-kit's charts, several series of bars
//! as labelled rows, which stay readable at a phone's width, and the rest on [`plot`]'s.
//!
//! A report names its series ([`view`]); a tool gives rows of data ([`rows`]).

use openui_lang::{Element, Map, Value};
use rune::{Color, El, col, el, row, text};
use rune_kit::{BarChart, LineChart};
use theme::Tokens;

use super::draw::{elements, list, string, words};
use super::plot::{self, Dots, Slice, Written};
use super::{functions, paint};
use crate::base::diff_stat_counts::tabular;
use crate::type_::TEXT_XS;

/// How many places along the axis one chart draws.
const MAX_POINTS: usize = 120;
/// How many points one scatter chart draws.
const MAX_DOTS: usize = 1000;

pub(super) struct Series {
    pub name: String,
    pub values: Vec<f32>,
    pub ink: Color,
}

/// A value on the axis: a number, or text that reads as one ("1,200", "$9.50", "45%", "2k").
/// Anything else leaves a gap.
fn number(value: &Value) -> f32 {
    match value {
        Value::Num(n) => *n as f32,
        Value::Str(s) => written(s).unwrap_or(f32::NAN),
        _ => f32::NAN,
    }
}

fn written(words: &str) -> Option<f32> {
    let bare: String = words.trim().chars().filter(|c| !"$€£¥₹,% ".contains(*c)).map(|c| if c == '−' { '-' } else { c }).collect();
    let (digits, factor) = match bare.char_indices().last()? {
        (at, 'k' | 'K') => (&bare[..at], 1e3),
        (at, 'm' | 'M') => (&bare[..at], 1e6),
        (at, 'b' | 'B') => (&bare[..at], 1e9),
        _ => (bare.as_str(), 1.0),
    };
    // Words such as "inf" parse as numbers too.
    let plain = digits.bytes().all(|b| b.is_ascii_digit() || b"+-.eE".contains(&b));
    digits.parse::<f32>().ok().filter(|n| plain && n.is_finite()).map(|n| n * factor)
}

/// Up to two decimals; from ten thousand up as `12.3K`, which fits beside an axis.
pub(super) fn shown(v: f32) -> String {
    let kind = if v.abs() < 10_000.0 { "number" } else { "compact" };
    functions::format(v.into(), kind, None, None).unwrap_or_else(|_| "–".to_owned())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Bars,
    StackedBars,
    Lines,
    Areas,
    StackedAreas,
}

/// What a chart draws, whichever way the program wrote it.
struct Plot {
    kind: Kind,
    labels: Vec<String>,
    /// Each series' name and values.
    series: Vec<(String, Vec<f32>)>,
    x: String,
    y: String,
    height: Option<f64>,
}

/// The chart a report's `BarChart` or `LineChart` draws, and whether it left series or points
/// out. None without a value to draw.
pub(super) fn view(t: &'static Tokens, key: &str, e: &Element) -> Option<(El, bool)> {
    let series = elements(e, "series", "Series").into_iter().map(|s| (string(s, "category"), list(s, "values").iter().map(number).collect())).collect();
    let labels = list(e, "labels").iter().map(words).collect();
    let kind = if e.name == "LineChart" { Kind::Lines } else { Kind::Bars };
    draw(t, key, Plot { kind, labels, series, x: string(e, "xLabel"), y: string(e, "yLabel"), height: height(e) })
}

/// A tool's `Chart`: one place on the axis, slice or point per row of data.
pub(super) fn rows(t: &'static Tokens, key: &str, e: &Element) -> Option<(El, bool)> {
    let data: Vec<&Map> = list(e, "data")
        .iter()
        .filter_map(|row| match row {
            Value::Map(row) => Some(row),
            _ => None,
        })
        .collect();
    let first = data.first()?;
    let given = string(e, "x");
    // Names go along the axis before numbers written as text.
    let named = |numbers: bool| first.iter().find(|(_, v)| matches!(v, Value::Str(_)) && (numbers || !number(v).is_finite()));
    let x = if given.is_empty() { named(false).or_else(|| named(true)).or_else(|| first.iter().next())?.0.clone() } else { given };
    let mut names: Vec<String> = list(e, "series").iter().map(words).collect();
    let reads = |k: &str, numbers: bool| data.iter().any(|row| row.get(k).is_some_and(|v| if numbers { matches!(v, Value::Num(_)) } else { number(v).is_finite() }));
    // Text that reads as a number, such as a year beside the sales, is a series of its own accord
    // only when nothing else is.
    for numbers in [true, false] {
        if names.is_empty() {
            names = first.keys().filter(|k| **k != x && reads(k, numbers)).cloned().collect();
        }
    }
    let labels: Vec<String> = data.iter().map(|row| row.get(&x).map(words).unwrap_or_default()).collect();
    let column = |name: &str| data.iter().map(|row| row.get(name).map_or(f32::NAN, number)).collect::<Vec<f32>>();
    let stacked = matches!(e.props.get("stacked"), Some(Value::Bool(true)));
    let kind = match string(e, "type").as_str() {
        round @ ("pie" | "donut") => {
            let name = names.first()?;
            return pie(t, key, name, labels.into_iter().zip(column(name)).collect(), round == "donut", &string(e, "format"));
        }
        "scatter" => {
            let series = names.into_iter().map(|name| (column(&name), name)).collect();
            return scatter(t, key, &x, column(&x), series, height(e));
        }
        "bar" if stacked => Kind::StackedBars,
        "bar" => Kind::Bars,
        "area" if stacked => Kind::StackedAreas,
        "area" => Kind::Areas,
        _ => Kind::Lines,
    };
    let series = names.into_iter().map(|name| (name.clone(), column(&name))).collect();
    draw(t, key, Plot { kind, labels, series, x: String::new(), y: String::new(), height: height(e) })
}

/// Parts of a whole. Past the colours there are, the smallest are one part. A value under zero
/// is no part of anything.
fn pie(t: &'static Tokens, key: &str, name: &str, parts: Vec<(String, f32)>, donut: bool, format: &str) -> Option<(El, bool)> {
    let whole = parts.len();
    let mut parts: Vec<(String, f32)> = parts.into_iter().filter(|(_, v)| v.is_finite() && *v > 0.0).collect();
    let cut = parts.len() < whole;
    let inks = paint::series(t);
    if parts.is_empty() {
        return None;
    }
    if parts.len() > inks.len() {
        parts.sort_by(|a, b| b.1.total_cmp(&a.1));
        let rest = parts.split_off(inks.len() - 1);
        parts.push((format!("Other ({})", rest.len()), rest.iter().map(|(_, v)| f64::from(*v)).sum::<f64>().min(f32::MAX.into()) as f32));
    }
    let slices = parts.into_iter().zip(inks).map(|((name, value), ink)| Slice { name, value, ink }).collect();
    let written = match format {
        "percent" => Written::Share,
        "number" => Written::Value,
        _ => Written::Both,
    };
    Some((plot::pie(t, key, name, slices, donut, written), cut))
}

/// Points at (`x`, a series' value).
fn scatter(t: &'static Tokens, key: &str, across: &str, x: Vec<f32>, series: Vec<(Vec<f32>, String)>, height: Option<f64>) -> Option<(El, bool)> {
    let inks = paint::series(t);
    let mut cut = series.len() > inks.len();
    let mut room = MAX_DOTS;
    let dots = |((values, name), ink): ((Vec<f32>, String), Color)| {
        let mut at: Vec<[f32; 2]> = x.iter().zip(values).map(|(x, y)| [*x, y]).filter(|p| p[0].is_finite() && p[1].is_finite()).collect();
        cut |= at.len() > room;
        at.truncate(room);
        room -= at.len();
        Dots { name, at, ink }
    };
    let sets: Vec<Dots> = series.into_iter().zip(inks).map(dots).collect();
    if sets.iter().all(|s| s.at.is_empty()) {
        return None;
    }
    let name = sets.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", ");
    let keys = (sets.len() > 1).then(|| legend(t, sets.iter().map(|s| (s.name.as_str(), s.ink))));
    let plot = plot::scatter(t, key, &name, across, sets, tall(height));
    let across = text(across.to_owned()).font(TEXT_XS).color(t.colors.muted_foreground).wrap().self_center();
    Some((col().w_full().min_w(0.0).gap(8.0).children(keys).child(plot).child(across), cut))
}

fn height(e: &Element) -> Option<f64> {
    match e.props.get("height") {
        Some(Value::Num(h)) => Some(*h),
        _ => None,
    }
}

fn tall(height: Option<f64>) -> f32 {
    height.map_or(180.0, |h| (h as f32).clamp(120.0, 360.0))
}

fn draw(t: &'static Tokens, key: &str, plot: Plot) -> Option<(El, bool)> {
    let Plot { kind, labels, series: all, x, y, height } = plot;
    let points = all.iter().map(|(_, values)| values.len()).max().unwrap_or(0).max(labels.len());
    let inks = paint::series(t);
    let cut = all.len() > inks.len() || points > MAX_POINTS;
    let series: Vec<Series> =
        all.into_iter().zip(inks).map(|((name, values), ink)| Series { name, values: values.into_iter().take(MAX_POINTS).collect(), ink }).collect();
    if !series.iter().any(|s| s.values.iter().any(|v| v.is_finite())) {
        return None;
    }
    let labels: Vec<String> = (0..points.min(MAX_POINTS)).map(|n| labels.get(n).cloned().unwrap_or_default()).collect();
    let height = tall(height);
    let name = if y.is_empty() { series.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", ") } else { y.clone() };
    let kit = theme::kit(&t.family, t.dark);
    let plot = match (kind, series.as_slice()) {
        (Kind::StackedBars, all) => plot::stacked_bars(t, key, &name, &labels, all, height),
        (Kind::Areas | Kind::StackedAreas, all) => plot::areas(t, key, &name, &labels, all, kind == Kind::StackedAreas, height),
        (Kind::Lines, all) => {
            let chart = LineChart::new(key).label(name).labels(labels).height(height).format(shown);
            all.iter().fold(chart, |chart, s| chart.series_colored(s.name.clone(), s.values.clone(), s.ink)).build(kit)
        }
        (Kind::Bars, [one]) => {
            let value = |n: usize| one.values.get(n).copied().unwrap_or(f32::NAN);
            BarChart::new(key).label(name).bars(labels.into_iter().enumerate().map(|(n, l)| (l, value(n)))).height(height).color(one.ink).format(shown).build(kit)
        }
        (Kind::Bars, many) => grouped(t, key, &name, &labels, many),
    };
    let caption = |words: String| text(words).font(TEXT_XS).color(t.colors.muted_foreground).wrap();
    let mut out = col().w_full().min_w(0.0).gap(8.0);
    if !y.is_empty() {
        out = out.child(caption(y));
    }
    // A line chart names its own series over the plot.
    if series.len() > 1 && kind != Kind::Lines {
        out = out.child(legend(t, series.iter().map(|s| (s.name.as_str(), s.ink))));
    }
    out = out.child(plot);
    // Grouped rows name each place themselves.
    if !x.is_empty() && (kind != Kind::Bars || series.len() == 1) {
        out = out.child(caption(x).self_center());
    }
    Some((out, cut))
}

fn legend<'n>(t: &'static Tokens, series: impl Iterator<Item = (&'n str, Color)>) -> El {
    row().w_full().gap(12.0).flex_wrap().children(series.map(|(name, ink)| {
        row()
            .gap(6.0)
            .items_center()
            .child(el().size(8.0, 8.0).radius(2.0).fill(ink).a11y_hidden())
            .child(text(name.to_owned()).font(TEXT_XS).color(t.colors.foreground))
    }))
}

/// Each label over one bar per series, from a shared zero, with every value written out.
fn grouped(t: &'static Tokens, key: &str, name: &str, labels: &[String], series: &[Series]) -> El {
    let c = &t.colors;
    let finite = || series.iter().flat_map(|s| &s.values).copied().filter(|v| v.is_finite());
    let (lo, hi) = (finite().fold(0.0, f32::min), finite().fold(0.0, f32::max));
    let span = (hi - lo).max(f32::EPSILON);
    col().key(key.to_owned()).role("group").label(name.to_owned()).w_full().gap(12.0).children(labels.iter().enumerate().map(|(n, label)| {
        let bars = series.iter().map(|s| {
            let v = s.values.get(n).copied().unwrap_or(f32::NAN);
            let (start, length) = if v.is_finite() { ((v.min(0.0) - lo) / span, v.abs() / span) } else { (0.0, 0.0) };
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(
                    row()
                        .grow(1.0)
                        .flex_basis(0.0)
                        .min_w(0.0)
                        .h(8.0)
                        .child(el().w_frac(start))
                        .child(el().w_frac(length).h(8.0).radius(3.0).fill(s.ink).a11y_hidden()),
                )
                .child(
                    row()
                        .w(56.0)
                        .justify_end()
                        .child(text(shown(v)).font(tabular(TEXT_XS)).color(c.muted_foreground).single_line().label(format!("{}: {}", s.name, shown(v)))),
                )
        });
        col().w_full().gap(4.0).child(text(label.clone()).font(TEXT_XS).color(c.foreground).wrap()).children(bars)
    }))
}
