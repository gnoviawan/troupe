//! A card's charts: one series of bars and any lines on rune-kit's charts, several series of bars
//! as labelled rows, which stay readable at a phone's width.
//!
//! A report names its series ([`view`]); a tool gives rows of data ([`rows`]).

use openui_lang::{Element, Value};
use rune::{Color, El, col, el, row, text};
use rune_kit::{BarChart, LineChart};
use theme::Tokens;

use super::draw::{elements, list, string, words};
use super::functions;
use crate::base::diff_stat_counts::tabular;
use crate::type_::TEXT_XS;

/// How many places along the axis one chart draws.
const MAX_POINTS: usize = 120;

struct Series {
    name: String,
    values: Vec<f32>,
    ink: Color,
}

/// The series' colours, in order: apart in hue for colour-blind readers too. A fifth series would
/// need a colour that is not, so a chart draws four.
fn inks(t: &Tokens) -> [Color; 4] {
    let c = &t.colors;
    [c.project_blue, c.project_orange, c.project_purple, c.project_pink]
}

/// A value on the axis; text that is not a number leaves a gap.
fn number(value: &Value) -> f32 {
    match value {
        Value::Num(n) => *n as f32,
        Value::Str(s) => s.trim().parse().unwrap_or(f32::NAN),
        _ => f32::NAN,
    }
}

/// Up to two decimals; from ten thousand up as `12.3K`, which fits beside an axis.
fn shown(v: f32) -> String {
    let kind = if v.abs() < 10_000.0 { "number" } else { "compact" };
    functions::format(v.into(), kind, None, None).unwrap_or_else(|_| "–".to_owned())
}

/// What a chart draws, whichever way the program wrote it.
struct Plot {
    lines: bool,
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
    draw(t, key, Plot { lines: e.name == "LineChart", labels, series, x: string(e, "xLabel"), y: string(e, "yLabel"), height: height(e) })
}

/// A tool's `Chart`: one place on the axis per row of data. An area draws as its line, and
/// stacked series side by side, which rune-kit's charts have no form for.
pub(super) fn rows(t: &'static Tokens, key: &str, e: &Element) -> Option<(El, bool)> {
    let data: Vec<_> = list(e, "data")
        .iter()
        .filter_map(|row| match row {
            Value::Map(row) => Some(row),
            _ => None,
        })
        .collect();
    let x = string(e, "x");
    let mut names: Vec<String> = list(e, "series").iter().map(words).collect();
    if names.is_empty() {
        names = data.first()?.iter().filter(|(k, v)| **k != x && matches!(v, Value::Num(_))).map(|(k, _)| k.clone()).collect();
    }
    let labels = data.iter().map(|row| row.get(&x).map(words).unwrap_or_default()).collect();
    let series = names.into_iter().map(|name| (name.clone(), data.iter().map(|row| row.get(&name).map_or(f32::NAN, number)).collect())).collect();
    draw(t, key, Plot { lines: string(e, "type") != "bar", labels, series, x: String::new(), y: String::new(), height: height(e) })
}

fn height(e: &Element) -> Option<f64> {
    match e.props.get("height") {
        Some(Value::Num(h)) => Some(*h),
        _ => None,
    }
}

fn draw(t: &'static Tokens, key: &str, plot: Plot) -> Option<(El, bool)> {
    let Plot { lines, labels, series: all, x, y, height } = plot;
    let points = all.iter().map(|(_, values)| values.len()).max().unwrap_or(0).max(labels.len());
    let cut = all.len() > inks(t).len() || points > MAX_POINTS;
    let series: Vec<Series> =
        all.into_iter().zip(inks(t)).map(|((name, values), ink)| Series { name, values: values.into_iter().take(MAX_POINTS).collect(), ink }).collect();
    if !series.iter().any(|s| s.values.iter().any(|v| v.is_finite())) {
        return None;
    }
    let labels: Vec<String> = (0..points.min(MAX_POINTS)).map(|n| labels.get(n).cloned().unwrap_or_default()).collect();
    let height = height.map_or(180.0, |h| (h as f32).clamp(120.0, 360.0));
    let name = if y.is_empty() { series.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", ") } else { y.clone() };
    let kit = theme::kit(&t.family, t.dark);
    let plot = match series.as_slice() {
        _ if lines => {
            let chart = LineChart::new(key).label(name).labels(labels).height(height).format(shown);
            series.iter().fold(chart, |chart, s| chart.series_colored(s.name.clone(), s.values.clone(), s.ink)).build(kit)
        }
        [one] => {
            let value = |n: usize| one.values.get(n).copied().unwrap_or(f32::NAN);
            BarChart::new(key).label(name).bars(labels.into_iter().enumerate().map(|(n, l)| (l, value(n)))).height(height).color(one.ink).format(shown).build(kit)
        }
        many => grouped(t, key, &name, &labels, many),
    };
    let caption = |words: String| text(words).font(TEXT_XS).color(t.colors.muted_foreground).wrap();
    let mut out = col().w_full().min_w(0.0).gap(8.0);
    if !y.is_empty() {
        out = out.child(caption(y));
    }
    // A line chart names its own series over the plot.
    if series.len() > 1 && !lines {
        out = out.child(legend(t, &series));
    }
    out = out.child(plot);
    // Grouped rows name each place themselves.
    if !x.is_empty() && (lines || series.len() == 1) {
        out = out.child(caption(x).self_center());
    }
    Some((out, cut))
}

fn legend(t: &'static Tokens, series: &[Series]) -> El {
    row().w_full().gap(12.0).flex_wrap().children(series.iter().map(|s| {
        row()
            .gap(6.0)
            .items_center()
            .child(el().size(8.0, 8.0).radius(2.0).fill(s.ink).a11y_hidden())
            .child(text(s.name.clone()).font(TEXT_XS).color(t.colors.foreground))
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
