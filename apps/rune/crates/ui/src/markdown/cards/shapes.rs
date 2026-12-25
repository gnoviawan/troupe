//! `Svg`: a drawing of shapes and labels in its own units, fitted to the card's width. Every
//! number and path in it is parsed here; nothing in one loads or runs anything.

use std::str::FromStr;

use openui_lang::{Element, Value};
use rune::memo::layout_size;
use rune::{Color, El, LineCap, LineJoin, Path, Shape, StrokeStyle, canvas_with, col, el, row, text};
use svgtypes::{PointsParser, SimplePathSegment, SimplifyingPathParser, Transform, ViewBox};

use super::draw::{Pen, string};
use super::tool::{name, nodes, number};
use super::paint::{self, Length};
use crate::pointer;
use crate::type_::sans;

/// The most shapes one drawing holds.
const MAX_SHAPES: usize = 1000;
/// The longest path or point list, in bytes.
const MAX_PATH: usize = 20_000;
/// How deep groups nest.
const MAX_GROUPS: usize = 16;

/// An outline in the drawing's units.
#[derive(Clone, Debug, PartialEq)]
enum Piece {
    Move([f64; 2]),
    Line([f64; 2]),
    Quad([f64; 2], [f64; 2]),
    Cubic([f64; 2], [f64; 2], [f64; 2]),
    Close,
}

struct Mark {
    outline: Vec<Piece>,
    fill: Option<Color>,
    /// Its colour and width.
    stroke: Option<(Color, f64)>,
    at: Transform,
}

struct Label {
    words: String,
    place: [f64; 2],
    at: Transform,
    size: f64,
    weight: f32,
    ink: Color,
    anchor: String,
}

/// What a drawing holds. A later one covers an earlier one.
enum Item {
    Mark(Mark),
    Label(Label),
}

/// `a` after `b`: a point goes through `b` first.
fn join(a: Transform, b: Transform) -> Transform {
    Transform::new(a.a * b.a + a.c * b.b, a.b * b.a + a.d * b.b, a.a * b.c + a.c * b.d, a.b * b.c + a.d * b.d, a.a * b.e + a.c * b.f + a.e, a.b * b.e + a.d * b.f + a.f)
}

fn through(t: &Transform, [x, y]: [f64; 2]) -> [f32; 2] {
    [(t.a * x + t.c * y + t.e) as f32, (t.b * x + t.d * y + t.f) as f32]
}

fn path(outline: &[Piece], at: &Transform) -> Path {
    outline.iter().fold(Path::new(), |path, piece| match *piece {
        Piece::Move(p) => path.move_to(through(at, p)),
        Piece::Line(p) => path.line_to(through(at, p)),
        Piece::Quad(c, p) => path.quad_to(through(at, c), through(at, p)),
        Piece::Cubic(a, b, p) => path.cubic_to(through(at, a), through(at, b), through(at, p)),
        Piece::Close => path.close(),
    })
}

/// SVG path data, or nothing when any of it does not parse: half a path is a wrong picture.
fn parsed(d: &str) -> Vec<Piece> {
    let pieces: Result<Vec<Piece>, _> = SimplifyingPathParser::from(d)
        .map(|segment| {
            segment.map(|segment| match segment {
                SimplePathSegment::MoveTo { x, y } => Piece::Move([x, y]),
                SimplePathSegment::LineTo { x, y } => Piece::Line([x, y]),
                SimplePathSegment::Quadratic { x1, y1, x, y } => Piece::Quad([x1, y1], [x, y]),
                SimplePathSegment::CurveTo { x1, y1, x2, y2, x, y } => Piece::Cubic([x1, y1], [x2, y2], [x, y]),
                SimplePathSegment::ClosePath => Piece::Close,
            })
        })
        .collect();
    pieces.unwrap_or_default()
}

fn points(written: &str, closed: bool) -> Vec<Piece> {
    let mut out: Vec<Piece> = PointsParser::from(written).map(|(x, y)| Piece::Line([x, y])).collect();
    if let Some(Piece::Line(first)) = out.first().cloned() {
        out[0] = Piece::Move(first);
    }
    if closed && !out.is_empty() {
        out.push(Piece::Close);
    }
    out
}

fn ellipse(cx: f64, cy: f64, rx: f64, ry: f64) -> Vec<Piece> {
    if rx <= 0.0 || ry <= 0.0 {
        return Vec::new();
    }
    // A quarter of a circle as one cubic.
    const K: f64 = 0.552_284_75;
    let (kx, ky) = (rx * K, ry * K);
    vec![
        Piece::Move([cx + rx, cy]),
        Piece::Cubic([cx + rx, cy + ky], [cx + kx, cy + ry], [cx, cy + ry]),
        Piece::Cubic([cx - kx, cy + ry], [cx - rx, cy + ky], [cx - rx, cy]),
        Piece::Cubic([cx - rx, cy - ky], [cx - kx, cy - ry], [cx, cy - ry]),
        Piece::Cubic([cx + kx, cy - ry], [cx + rx, cy - ky], [cx + rx, cy]),
        Piece::Close,
    ]
}

fn rect(x: f64, y: f64, w: f64, h: f64, rx: f64) -> Vec<Piece> {
    if w <= 0.0 || h <= 0.0 {
        return Vec::new();
    }
    let r = rx.clamp(0.0, w.min(h) / 2.0);
    let (right, bottom) = (x + w, y + h);
    if r == 0.0 {
        return vec![Piece::Move([x, y]), Piece::Line([right, y]), Piece::Line([right, bottom]), Piece::Line([x, bottom]), Piece::Close];
    }
    let k = r * (1.0 - 0.552_284_75);
    vec![
        Piece::Move([x + r, y]),
        Piece::Line([right - r, y]),
        Piece::Cubic([right - k, y], [right, y + k], [right, y + r]),
        Piece::Line([right, bottom - r]),
        Piece::Cubic([right, bottom - k], [right - k, bottom], [right - r, bottom]),
        Piece::Line([x + r, bottom]),
        Piece::Cubic([x + k, bottom], [x, bottom - k], [x, bottom - r]),
        Piece::Line([x, y + r]),
        Piece::Cubic([x, y + k], [x + k, y], [x + r, y]),
        Piece::Close,
    ]
}

/// The outline of a shape, and whether it is filled when it names no colour.
fn outline(e: &Element) -> Option<(Vec<Piece>, bool)> {
    let n = |prop: &str| number(e, prop).unwrap_or(0.0);
    Some(match e.name.as_str() {
        "Circle" => (ellipse(n("cx"), n("cy"), n("r"), n("r")), true),
        "Ellipse" => (ellipse(n("cx"), n("cy"), n("rx"), n("ry")), true),
        "Rect" => (rect(n("x"), n("y"), n("width"), n("height"), n("rx")), true),
        "Line" => (vec![Piece::Move([n("x1"), n("y1")]), Piece::Line([n("x2"), n("y2")])], false),
        "Polyline" => (points(&string(e, "points"), false), false),
        "Polygon" => (points(&string(e, "points"), true), true),
        "Path" => (parsed(&string(e, "d")), false),
        _ => return None,
    })
}

/// Whether `Svg` draws an element of this name.
pub(super) fn is_shape(name: &str) -> bool {
    matches!(name, "Circle" | "Ellipse" | "Rect" | "Line" | "Polyline" | "Polygon" | "Path" | "SvgText" | "G")
}

impl<S: 'static> Pen<'_, S> {
    fn collect(&self, e: &Element, at: Transform, share: f32, depth: usize, out: &mut Vec<Item>) {
        if out.len() >= MAX_SHAPES || depth > MAX_GROUPS || ["d", "points"].iter().any(|p| string(e, p).len() > MAX_PATH) {
            return self.leave_out();
        }
        let share = share * number(e, "opacity").unwrap_or(1.0).clamp(0.0, 1.0) as f32;
        let faded = |c: Color| Color { a: c.a * share, ..c };
        let ink = |prop: &str| paint::ink(self.t, &string(e, prop)).map(faded);
        if e.name == "G" {
            // One with the wrong number of arguments is dropped, as the original does.
            let own = Transform::from_str(&string(e, "transform")).unwrap_or_default();
            for child in nodes(e) {
                if let Value::Element(child) = child {
                    self.collect(child, join(at, own), share, depth + 1, out);
                }
            }
        } else if e.name == "SvgText" {
            let weight = match string(e, "weight").as_str() {
                "medium" => 500.0,
                "semibold" => 600.0,
                _ => 400.0,
            };
            out.push(Item::Label(Label {
                words: string(e, "text"),
                place: [number(e, "x").unwrap_or(0.0), number(e, "y").unwrap_or(0.0)],
                at,
                size: number(e, "size").unwrap_or(12.0).clamp(1.0, 400.0),
                weight,
                ink: ink("fill").unwrap_or_else(|| faded(self.fore())),
                anchor: string(e, "anchor"),
            }));
        } else if let Some((outline, filled)) = outline(e) {
            let named = |prop: &str| e.props.contains_key(prop) && !matches!(e.props.get(prop), Some(Value::Null));
            let fill = match named("fill") {
                true => paint::filling(self.t, &string(e, "fill")).map(faded),
                false => (filled && !named("stroke")).then(|| faded(self.fore())),
            };
            let line = match named("stroke") {
                true => ink("stroke"),
                false => (!filled && !(e.name == "Path" && named("fill"))).then(|| faded(self.fore())),
            };
            let width = number(e, "strokeWidth").unwrap_or(if filled { 1.0 } else { 2.0 }).clamp(0.0, 1000.0);
            out.push(Item::Mark(Mark { outline, fill, stroke: line.map(|ink| (ink, width)), at }));
        }
    }

    /// `Svg`, or a shape on its own, which draws on a small 0 to 100 grid.
    pub fn drawing(&self, e: &Element, path: &str) -> El {
        let alone = is_shape(&e.name);
        let written = if alone { None } else { ViewBox::from_str(&string(e, "viewBox")).ok() };
        let view = written.filter(|v| v.w.is_finite() && v.h.is_finite()).unwrap_or(ViewBox::new(0.0, 0.0, 100.0, 100.0));
        let mut drawing = Vec::new();
        let mut rest = Vec::new();
        if alone {
            self.collect(e, Transform::default(), 1.0, 0, &mut drawing);
        } else {
            for (n, child) in nodes(e).into_iter().enumerate() {
                match child {
                    Value::Element(shape) if is_shape(name(child)) => self.collect(shape, Transform::default(), 1.0, 0, &mut drawing),
                    other => rest.extend(self.value(other, &format!("{path}.{n}")).map(|el| el.key(format!("{n}")))),
                }
            }
        }
        // Without a width it fills the card up to half as large again as its units, so its text
        // stays in scale.
        let natural = if alone { 160.0 } else { (view.w * 1.5).max(280.0) } as f32;
        let height = match paint::length(e, "height") {
            Some(Length::Px(height)) if height > 0.0 => Some(height),
            _ => None,
        };
        let picture = self.picture(drawing, view, natural, height, format!("{}-drawing", self.keyed(path)));
        let label = string(e, "label");
        let picture = if label.is_empty() { picture.a11y_hidden() } else { picture.role("image").label(label) };
        let mut frame = row().key(self.keyed(path)).w_full().min_w(0.0).justify_center();
        frame = frame.child(match paint::length(e, "width") {
            Some(width) => paint::wide(el().child(picture.w_full()), Some(width)),
            None => el().grow(1.0).shrink().min_w(0.0).max_w(natural).child(picture.w_full()),
        });
        if rest.is_empty() { frame } else { col().w_full().min_w(0.0).gap(8.0).child(frame).children(rest) }
    }

    fn picture(&self, items: Vec<Item>, view: ViewBox, natural: f32, height: Option<f32>, key: String) -> El {
        let ratio = (view.w / view.h).clamp(0.05, 50.0) as f32;
        // Its own size, which text is laid out at. A drawing not laid out yet takes the width it has
        // room for in a chat, or on a phone.
        let expected = if pointer::coarse() { natural.min(320.0) } else { natural };
        let size = layout_size(&key).filter(|[w, h]| *w > 0.0 && *h > 0.0).unwrap_or([expected, height.unwrap_or(expected / ratio)]);
        let mut layers: Vec<El> = Vec::new();
        let mut marks: Vec<Mark> = Vec::new();
        // Shapes that follow each other share one canvas, and a label between them keeps its turn.
        for item in items {
            match item {
                Item::Mark(mark) => marks.push(mark),
                Item::Label(label) => {
                    if !marks.is_empty() {
                        layers.push(shapes(std::mem::take(&mut marks), view));
                    }
                    layers.push(placed(label, fit(view, size)));
                }
            }
        }
        if !marks.is_empty() {
            layers.push(shapes(marks, view));
        }
        let picture = el().key(key).w_full().clip_rounded(0.0).children(layers.into_iter().enumerate().map(|(n, layer)| layer.key(format!("{n}"))));
        match height {
            Some(height) => picture.h(height),
            None => picture.aspect_ratio(ratio),
        }
    }
}

/// The drawing's units on `[w, h]`: as large as fit, in the middle.
fn fit(view: ViewBox, [w, h]: [f32; 2]) -> Transform {
    let (w, h) = (f64::from(w), f64::from(h));
    let k = (w / view.w).min(h / view.h);
    Transform::new(k, 0.0, 0.0, k, (w - view.w * k) / 2.0 - view.x * k, (h - view.h * k) / 2.0 - view.y * k)
}

/// How many times larger `at` draws.
fn growth(at: &Transform) -> f64 {
    (at.a * at.d - at.b * at.c).abs().sqrt()
}

fn shapes(marks: Vec<Mark>, view: ViewBox) -> El {
    canvas_with(move |size, _| {
        let fit = fit(view, size);
        let mut shape = Shape::new();
        for mark in &marks {
            let at = join(fit, mark.at);
            let outline = path(&mark.outline, &at);
            if let Some(fill) = mark.fill {
                shape = shape.fill_path(&outline, fill);
            }
            if let Some((ink, width)) = mark.stroke {
                let style = StrokeStyle::new().with_cap(LineCap::Round).with_join(LineJoin::Round);
                shape = shape.stroke_path_styled(&outline, (width * growth(&at)) as f32, &style, ink);
            }
        }
        shape
    })
    .absolute(0.0, 0.0)
    .w_full()
    .h_full()
}

/// A label at its place, as large and as far turned as the groups around it say. One that leans
/// or is mirrored stays upright letters.
///
/// The web build at Rune 6e57ad7 was seen to draw quarter turns only: at 30 or 45 degrees the
/// words stay level, still at their place.
fn placed(label: Label, fit: Transform) -> El {
    /// Where the letters stand, from the top of their line, in font sizes.
    const BASELINE: f32 = 0.965;
    const LINE: f32 = 1.2;
    let at = join(fit, label.at);
    let [x, y] = through(&at, label.place);
    let size = (label.size * growth(&at)) as f32;
    let turn = at.b.atan2(at.a) as f32;
    let (anchor, side): (fn(El) -> El, f32) = match label.anchor.as_str() {
        "middle" => (El::justify_center, 0.5),
        "end" => (El::justify_end, 1.0),
        _ => (|point| point, 0.0),
    };
    let mut words = text(label.words).font(sans(size, label.weight, size * LINE)).color(label.ink).single_line();
    if turn.abs() > 1e-3 {
        words = words.origin(side, BASELINE / LINE).rotate(turn);
    }
    // A box with no width at the label's point, which its words leave on one side or both.
    // They keep their own height, which they turn about.
    anchor(row().absolute(x, y - BASELINE * size).w(0.0).h(0.0).items_start().child(words))
}

#[cfg(test)]
#[path = "shapes_tests.rs"]
mod tests;
