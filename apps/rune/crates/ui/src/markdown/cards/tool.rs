//! Draws a tool's components: the published Intelligent UI library's names, in Troupe's look. Its
//! controls change the program's `$state`, and the card draws again from the new values.
//! Spacing counts 4 px steps, as that library's does.

use openui_lang::{Element, Value};
use rune::{Color, El, TextStyle, col, el, row, text};

use super::draw::{Grid, Pen, cell, fence, list, string, words};
use super::fields::choices;
use super::report::is_drawn;
use super::{chart, paint};
use crate::base::diff_stat_counts::tabular;
use crate::base::separator::{Orientation, separator};
use crate::markdown::Hooks;
use crate::markdown::formulas::formula;
use crate::type_::{TEXT_BASE, TEXT_SM, TEXT_SM_MEDIUM, TEXT_SM_SEMIBOLD, TEXT_XS, TITLE, TITLE_2XL, TITLE_3XL, TITLE_LG, TITLE_XL, floored, sans};

/// The widest a grid's `minChildWidth` holds a cell, so one still fits a phone.
const MAX_CELL: f32 = 280.0;

pub(super) fn number(e: &Element, prop: &str) -> Option<f64> {
    match e.props.get(prop) {
        Some(Value::Num(n)) if n.is_finite() => Some(*n),
        _ => None,
    }
}

pub(super) fn on(e: &Element, prop: &str) -> bool {
    matches!(e.props.get(prop), Some(Value::Bool(true)))
}

/// A prop that counts 4 px steps, in px.
pub(super) fn space(e: &Element, prop: &str) -> Option<f32> {
    number(e, prop).map(|n| (n * 4.0).clamp(0.0, 64.0) as f32)
}

pub(super) fn name(value: &Value) -> &str {
    match value {
        Value::Element(e) => &e.name,
        _ => "",
    }
}

/// `values`, with the lists `@Each` left inside them opened up.
pub(super) fn opened(values: &[Value]) -> Vec<&Value> {
    fn open<'e>(values: &'e [Value], depth: usize, out: &mut Vec<&'e Value>) {
        for value in values {
            match value {
                Value::List(inner) if depth < 4 => open(inner, depth + 1, out),
                value => out.push(value),
            }
        }
    }
    let mut out = Vec::new();
    open(values, 0, &mut out);
    out
}

pub(super) fn nodes(e: &Element) -> Vec<&Value> {
    opened(list(e, "children"))
}

/// Whether `value` takes a share of its row rather than its content's width.
fn wide(value: &Value, depth: usize) -> bool {
    match value {
        Value::Element(e) => match e.name.as_str() {
            "Card" | "Grid" | "Chart" | "Table" | "Slider" | "SegmentedControl" | "Input" | "TextArea" | "Select" | "DatePicker" | "RadioGroup" | "Timer" | "Image" | "YouTube"
            | "Flashcard" | "Carousel" | "Code" | "Form" | "Svg" | "HtmlView" => true,
            "Math" => !on(e, "inline"),
            "Col" | "Row" | "Box" if depth < 3 => list(e, "children").iter().any(|v| wide(v, depth + 1)),
            _ => false,
        },
        _ => false,
    }
}

pub(super) fn aligned(e: El, align: &str) -> El {
    match align {
        "start" => e.items_start(),
        "center" => e.items_center(),
        "end" => e.items_end(),
        _ => e.items_stretch(),
    }
}


impl<S: 'static> Pen<'_, S> {
    /// One of a tool's components.
    pub(super) fn tool(&self, e: &Element, path: &str) -> Option<El> {
        let c = &self.t.colors;
        Some(match e.name.as_str() {
            "Card" => {
                let body = self.lines(e, path, 12.0).w_full();
                if string(e, "variant") == "soft" {
                    body.padding(space(e, "padding").unwrap_or(12.0)).radius(8.0).fill(c.muted.alpha(0.4))
                } else {
                    body.padding(space(e, "padding").unwrap_or(16.0)).radius(12.0).fill(c.card).border(1.0, c.border)
                }
            }
            "Col" => self.lines(e, path, 8.0),
            "Row" => self.across(e, path),
            "Grid" => self.cells(e, path),
            "Spacer" => el().grow(1.0).a11y_hidden(),
            "Divider" => separator(self.t, Orientation::Horizontal),
            "Title" => {
                let font = match string(e, "size").as_str() {
                    "sm" => TEXT_SM_SEMIBOLD,
                    "lg" => TITLE_LG,
                    // Large titles are often numbers that change under a slider.
                    "xl" => tabular(TITLE_XL),
                    "2xl" => tabular(TITLE_2XL),
                    "3xl" => tabular(TITLE_3XL),
                    _ => TITLE,
                };
                self.words(string(e, "text"), font, self.ink(e, self.fore())).role("heading")
            }
            "Text" => self.paragraph(e, path),
            "Caption" => self.words(string(e, "text"), TEXT_XS, self.ink(e, self.quiet())),
            "Label" => self.words(string(e, "text"), TEXT_SM_MEDIUM, self.fore()),
            "Badge" => self.badge(e),
            "Box" => self.boxed(e, path),
            "Link" => self.link(e),
            "List" => self.entries(e, path),
            "Quote" => self.quote(e, path),
            "Code" => self.markdown(fence(&string(e, "language"), &string(e, "code")), path),
            "Markdown" => self.markdown(string(e, "text"), path),
            "Icon" => self.icon(e)?,
            "Image" => {
                let ratio = number(e, "aspectRatio").unwrap_or(16.0 / 9.0);
                self.image(&string(e, "src"), string(e, "alt"), Some(ratio), paint::radius(e).unwrap_or(12.0), string(e, "fit") == "contain", path)
            }
            "Popover" => self.popover(e, path),
            "Carousel" => self.carousel(e, path),
            "Flashcard" => self.flashcard(e, path),
            "Celebration" => self.celebration(e, path)?,
            "YouTube" => self.video(e, path)?,
            "Button" => self.button(e),
            "IconButton" => self.icon_button(e)?,
            "Pressable" => self.pressable(e, path),
            "Form" => self.form(e, path),
            "Input" => self.input(e, path, "value"),
            "TextArea" => self.text_area(e, path, "value"),
            "Select" => self.select(e, path, "value", &choices(e, "options")),
            "DatePicker" => self.date(e, path, "value"),
            "Checkbox" => self.checkbox(e, path),
            "RadioGroup" => self.radios(e, path, "value", &string(e, "variant"), &choices(e, "options")),
            "Slider" => self.slider(e, path, "value"),
            "SegmentedControl" => self.segments(e, path),
            "Timer" => self.timer(e, path),
            "HtmlView" => self.page(e, path)?,
            "Math" => formula(self.t, &string(e, "tex"), on(e, "inline"), floored(TEXT_SM), self.fore())?,
            "Svg" => self.drawing(e, path),
            shape if super::shapes::is_shape(shape) => self.drawing(e, path),
            "Chart" => self.within(chart::rows(self.t, &self.keyed(path), e)?),
            "Table" => self.rows_table(e, path)?,
            _ => return None,
        })
    }

    fn words(&self, words: String, font: TextStyle, ink: Color) -> El {
        text(words).font(floored(font)).color(ink).wrap().selectable(true)
    }

    /// The colour a component names, or `default`.
    fn ink(&self, e: &Element, default: Color) -> Color {
        self.text_ink(&string(e, "color")).unwrap_or(default)
    }

    fn badge(&self, e: &Element) -> El {
        let (color, glyph) = (string(e, "color"), super::glyph::glyph(&string(e, "icon"), 12.0));
        let dot = match color.as_str() {
            "" | "neutral" => None,
            name => paint::ink(self.t, name),
        };
        let mark = match glyph {
            Some(glyph) => Some(glyph.color(dot.unwrap_or(self.t.colors.muted_foreground)).a11y_hidden()),
            None => dot.map(|ink| el().size(6.0, 6.0).radius(999.0).fill(ink).a11y_hidden()),
        };
        self.pill(&string(e, "text"), mark)
    }

    /// `Col` and `Card`: children one above the other, controls at their own width.
    pub fn lines(&self, e: &Element, path: &str, default_gap: f32) -> El {
        let align = string(e, "align");
        let children = nodes(e).into_iter().enumerate().filter_map(|(n, v)| {
            let child = self.value(v, &format!("{path}.{n}"))?.key(format!("{n}"));
            Some(if align.is_empty() && Self::hugs(v) { child.self_start() } else { child })
        });
        aligned(col().min_w(0.0).gap(space(e, "gap").unwrap_or(default_gap)).children(children), &align)
    }

    fn across(&self, e: &Element, path: &str) -> El {
        let values = nodes(e);
        let wraps = on(e, "wrap") || values.iter().any(|v| matches!(name(v), "Badge" | "Card")) || values.iter().all(|v| matches!(name(v), "Button" | "IconButton" | "Link" | "Spacer"));
        let children = values.iter().enumerate().filter_map(|(n, v)| {
            if name(v) == "Divider" {
                return Some(separator(self.t, Orientation::Vertical).h(20.0).key(format!("{n}")));
            }
            let child = self.value(v, &format!("{path}.{n}"))?.key(format!("{n}"));
            Some(match name(v) {
                "Spacer" => child,
                // Its words may be longer than the row.
                "Link" | "Popover" => child.shrink().min_w(0.0),
                _ if Self::hugs(v) => child,
                _ if wide(v, 0) => child.grow(1.0).shrink().flex_basis(120.0).min_w(0.0),
                _ => child.shrink().min_w(0.0),
            })
        });
        let mut out = row().min_w(0.0).gap(space(e, "gap").unwrap_or(8.0)).children(children);
        if wraps {
            out = out.flex_wrap();
        }
        let align = string(e, "align");
        out = aligned(out, if align.is_empty() { "center" } else { &align });
        match string(e, "justify").as_str() {
            "center" => out.justify_center(),
            "end" => out.justify_end(),
            "between" => out.justify_between(),
            _ => out,
        }
    }

    /// `Grid`: up to `columns` cells in a line, fewer where one would be under `minChildWidth`.
    fn cells(&self, e: &Element, path: &str) -> El {
        let columns = number(e, "columns").unwrap_or(2.0).round().clamp(1.0, 12.0) as f32;
        let least = number(e, "minChildWidth").map_or(0.0, |w| (w as f32).clamp(0.0, MAX_CELL));
        // Between 1/columns and 1/(columns + 1): that many fit in a line with room for the gaps,
        // one more does not, and growing fills what is left.
        let share = (1.0 / columns + 1.0 / (columns + 1.0)) / 2.0;
        let children = nodes(e).into_iter().enumerate().filter_map(|(n, v)| {
            Some(self.value(v, &format!("{path}.{n}"))?.key(format!("{n}")).grow(1.0).flex_basis_frac(share).min_w(least))
        });
        row().w_full().min_w(0.0).flex_wrap().items_stretch().gap(space(e, "gap").unwrap_or(12.0)).children(children)
    }

    /// `Text`. Markdown in it draws as in the reply around it, at this text's size.
    /// `Table`, written row by row: as the reply's own tables, unless a cell holds a component to
    /// draw. A column of numbers aligns right.
    fn rows_table(&self, e: &Element, path: &str) -> Option<El> {
        let rows: Vec<&[Value]> = list(e, "rows").iter().map(|row| if let Value::List(cells) = row { cells.as_slice() } else { &[] }).collect();
        let numbers = |n: usize| !rows.is_empty() && rows.iter().all(|row| matches!(row.get(n), Some(Value::Num(_))));
        let heads = list(e, "columns").iter().enumerate();
        if !rows.iter().any(|row| row.iter().any(is_drawn)) {
            let columns = heads.map(|(n, label)| (cell(label), numbers(n))).collect();
            return self.table(&Grid { columns, rows: rows.iter().map(|row| row.iter().map(cell).collect()).collect() }, path);
        }
        let heads: Vec<_> = heads.map(|(n, label)| (words(label), numbers(n))).collect();
        (!heads.is_empty()).then(|| self.drawn_table(path, heads, rows.len(), |r, n| rows[r].get(n)))
    }

    fn paragraph(&self, e: &Element, path: &str) -> El {
        let size = match string(e, "size").as_str() {
            "xs" => TEXT_XS,
            "lg" => TEXT_BASE,
            _ => TEXT_SM,
        };
        let size = floored(size);
        let mut font = match string(e, "weight").as_str() {
            "medium" => sans(size.size, 500.0, size.line_height),
            "semibold" => sans(size.size, 600.0, size.line_height),
            _ => size,
        };
        if on(e, "tabularNums") {
            font = tabular(font);
        }
        if let Some(Value::List(parts)) = e.props.get("text") {
            let ink = self.ink(e, self.fore());
            let parts = parts.iter().enumerate().filter_map(|(n, v)| {
                let part = match v {
                    Value::Element(_) => self.value(v, &format!("{path}.{n}"))?,
                    v => self.words(words(v), font, ink),
                };
                Some(part.key(format!("{n}")).shrink())
            });
            return row().min_w(0.0).flex_wrap().items_center().gap(4.0).children(parts);
        }
        let words = string(e, "text");
        let struck = on(e, "lineThrough");
        if !struck && words.contains(['*', '`', '[']) {
            return self.markdown_with(words, path, &Hooks { body_font: Some(font), ..self.hooks.clone() });
        }
        if on(e, "italic") {
            font = font.italic();
        }
        let end = words.len();
        let mut out = self.words(words, font, self.ink(e, if struck { self.quiet() } else { self.fore() }));
        if struck {
            out = out.strike(0, end, None);
        }
        match number(e, "maxLines") {
            Some(lines) if lines >= 1.0 => out.max_lines(lines.min(100.0) as usize),
            _ => out,
        }
    }
}
