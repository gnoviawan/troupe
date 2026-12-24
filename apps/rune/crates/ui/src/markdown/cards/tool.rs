//! Draws a tool's components: the published Intelligent UI library's names, in Troupe's look. Its
//! controls change the program's `$state`, and the card draws again from the new values.
//! Spacing counts 4 px steps, as that library's does.

use openui_lang::{Element, Map, Plan, Step, Value};
use rune::{Color, El, TextStyle, col, el, row, text};
use rune_kit::{ControlSize, Slider};

use super::draw::{Grid, Pen, cell, list, string, tone, words};
use super::{CardEdit, chart, functions};
use crate::base::button::{Button, ButtonSize, ButtonVariant};
use crate::base::diff_stat_counts::tabular;
use crate::base::separator::{Orientation, separator};
use crate::markdown::Hooks;
use crate::settings::tone_look;
use crate::type_::{TEXT_BASE, TEXT_SM, TEXT_SM_MEDIUM, TEXT_SM_SEMIBOLD, TEXT_TOUCH_MEDIUM, TEXT_XS, TITLE, TITLE_LG, sans};
use crate::{Segmented, pointer};

/// The widest a grid's `minChildWidth` holds a cell, so one still fits a phone.
const MAX_CELL: f32 = 280.0;

fn number(e: &Element, prop: &str) -> Option<f64> {
    match e.props.get(prop) {
        Some(Value::Num(n)) if n.is_finite() => Some(*n),
        _ => None,
    }
}

fn on(e: &Element, prop: &str) -> bool {
    matches!(e.props.get(prop), Some(Value::Bool(true)))
}

/// A prop that counts 4 px steps, in px.
fn space(e: &Element, prop: &str) -> Option<f32> {
    number(e, prop).map(|n| (n * 4.0).clamp(0.0, 64.0) as f32)
}

fn name(value: &Value) -> &str {
    match value {
        Value::Element(e) => &e.name,
        _ => "",
    }
}

/// A container's children, with the lists `@Each` left inside them opened up.
fn nodes(e: &Element) -> Vec<&Value> {
    fn open<'e>(values: &'e [Value], depth: usize, out: &mut Vec<&'e Value>) {
        for value in values {
            match value {
                Value::List(inner) if depth < 4 => open(inner, depth + 1, out),
                value => out.push(value),
            }
        }
    }
    let mut out = Vec::new();
    open(list(e, "children"), 0, &mut out);
    out
}

/// Whether `value` takes a share of its row rather than its content's width.
fn wide(value: &Value, depth: usize) -> bool {
    match value {
        Value::Element(e) => match e.name.as_str() {
            "Card" | "Grid" | "Chart" | "Table" | "Slider" | "SegmentedControl" => true,
            "Col" | "Row" if depth < 3 => list(e, "children").iter().any(|v| wide(v, depth + 1)),
            _ => false,
        },
        _ => false,
    }
}

fn aligned(e: El, align: &str) -> El {
    match align {
        "start" => e.items_start(),
        "center" => e.items_center(),
        "end" => e.items_end(),
        _ => e.items_stretch(),
    }
}

/// Whether every step only changes the card's own state, which is all a button may do here.
fn runnable(plan: &Plan) -> bool {
    !plan.steps.is_empty() && plan.steps.iter().all(|step| matches!(step, Step::Set { .. } | Step::Reset { .. }))
}

/// A `Table`, written row by row. A column of numbers aligns right.
fn by_row(e: &Element) -> Grid {
    let rows: Vec<&[Value]> = list(e, "rows")
        .iter()
        .map(|row| match row {
            Value::List(cells) => cells.as_slice(),
            _ => &[],
        })
        .collect();
    let numbers = |n: usize| !rows.is_empty() && rows.iter().all(|row| matches!(row.get(n), Some(Value::Num(_))));
    Grid {
        columns: list(e, "columns").iter().enumerate().map(|(n, label)| (cell(label), numbers(n))).collect(),
        rows: rows.iter().map(|row| row.iter().map(cell).collect()).collect(),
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
                    "xl" => tabular(sans(20.0, 600.0, 28.0)),
                    "2xl" => tabular(sans(28.0, 600.0, 36.0)),
                    "3xl" => tabular(sans(36.0, 600.0, 44.0)),
                    _ => TITLE,
                };
                self.words(string(e, "text"), font, self.ink(e, c.foreground)).role("heading")
            }
            "Text" => self.paragraph(e, path),
            "Caption" => self.words(string(e, "text"), TEXT_XS, self.ink(e, c.muted_foreground)),
            "Badge" => self.tag(&string(e, "text"), &string(e, "color")),
            "Button" => self.button(e, path),
            "Slider" => self.slider(e, path),
            "SegmentedControl" => self.choices(e, path),
            "Chart" => self.within(chart::rows(self.t, &self.keyed(path), e)?),
            "Table" => self.table(&by_row(e), path)?,
            _ => return None,
        })
    }

    fn words(&self, words: String, font: TextStyle, ink: Color) -> El {
        text(words).font(font).color(ink).wrap().selectable(true)
    }

    /// The colour a component names, or `default` for one Troupe has no token for.
    fn ink(&self, e: &Element, default: Color) -> Color {
        let c = &self.t.colors;
        match string(e, "color").as_str() {
            "ink" => c.foreground,
            "muted" | "faint" => c.muted_foreground,
            "info" => c.primary,
            named @ ("success" | "warning" | "danger") => tone_look(self.t, tone(named)).1,
            _ => default,
        }
    }

    /// `Col` and `Card`: children one above the other, controls at their own width.
    fn lines(&self, e: &Element, path: &str, default_gap: f32) -> El {
        let align = string(e, "align");
        let children = nodes(e).into_iter().enumerate().filter_map(|(n, v)| {
            let child = self.value(v, &format!("{path}.{n}"))?.key(format!("{n}"));
            let own = match v {
                Value::Element(e) => e.name == "Badge" || (e.name == "Button" && !on(e, "block")),
                _ => false,
            };
            Some(if align.is_empty() && own { child.self_start() } else { child })
        });
        aligned(col().min_w(0.0).gap(space(e, "gap").unwrap_or(default_gap)).children(children), &align)
    }

    fn across(&self, e: &Element, path: &str) -> El {
        let values = nodes(e);
        let wraps = on(e, "wrap") || values.iter().any(|v| matches!(name(v), "Badge" | "Card")) || values.iter().all(|v| matches!(name(v), "Button" | "Spacer"));
        let children = values.iter().enumerate().filter_map(|(n, v)| {
            if name(v) == "Divider" {
                return Some(separator(self.t, Orientation::Vertical).h(20.0).key(format!("{n}")));
            }
            let child = self.value(v, &format!("{path}.{n}"))?.key(format!("{n}"));
            Some(match name(v) {
                "Button" | "Badge" | "Spacer" => child,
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
    fn paragraph(&self, e: &Element, path: &str) -> El {
        if let Some(Value::List(parts)) = e.props.get("text") {
            let parts = parts.iter().enumerate().filter_map(|(n, v)| Some(self.value(v, &format!("{path}.{n}"))?.key(format!("{n}")).shrink()));
            return row().min_w(0.0).flex_wrap().items_center().gap(4.0).children(parts);
        }
        let size = match string(e, "size").as_str() {
            "xs" => TEXT_XS,
            "lg" => TEXT_BASE,
            _ => TEXT_SM,
        };
        let mut font = match string(e, "weight").as_str() {
            "medium" => sans(size.size, 500.0, size.line_height),
            "semibold" => sans(size.size, 600.0, size.line_height),
            _ => size,
        };
        if on(e, "tabularNums") {
            font = tabular(font);
        }
        let words = string(e, "text");
        if words.contains(['*', '`', '[']) {
            return self.markdown_with(words, path, &Hooks { body_font: Some(font), ..self.hooks.clone() });
        }
        self.words(words, font, self.ink(e, self.t.colors.foreground))
    }

    /// A button runs `@Set` and `@Reset`. One with nothing else it could do here is disabled.
    fn button(&self, e: &Element, path: &str) -> El {
        let variant = match (string(e, "color").as_str(), string(e, "variant").as_str()) {
            (_, "outline") => ButtonVariant::Outline,
            (_, "soft") => ButtonVariant::Secondary,
            (_, "ghost") => ButtonVariant::Ghost,
            ("danger", _) => ButtonVariant::Destructive,
            _ => ButtonVariant::Default,
        };
        let size = match string(e, "size").as_str() {
            _ if pointer::coarse() => ButtonSize::Touch,
            "sm" => ButtonSize::Xs,
            "lg" => ButtonSize::Default,
            _ => ButtonSize::Sm,
        };
        let plan = match e.props.get("action") {
            Some(Value::Plan(plan)) if runnable(plan) && !on(e, "disabled") => Some(plan.clone()),
            _ => None,
        };
        let button = Button::new(string(e, "label")).variant(variant).size(size).disabled(plan.is_none()).build(self.t).key(self.keyed(path));
        let Some(plan) = plan else { return button };
        let (edit, card, program) = (self.cards.edit.clone(), self.key.to_owned(), self.program.to_owned());
        button.on_press(move |s: &mut S| edit(s, &card, CardEdit::Run { program: program.clone(), plan: plan.clone() }))
    }

    /// A control's `value`: the `$name` it is bound to, and what that holds now.
    fn bound(&self, e: &Element) -> (Option<String>, Value) {
        match e.props.get("value") {
            Some(Value::Bind(name)) => (Some(name.clone()), self.page.runtime.store().get(name).cloned().unwrap_or(Value::Null)),
            value => (None, value.cloned().unwrap_or(Value::Null)),
        }
    }

    /// Its label and value, over the track. One not bound to a `$name` has nothing to change.
    fn slider(&self, e: &Element, path: &str) -> El {
        let c = &self.t.colors;
        let (name, value) = self.bound(e);
        let min = number(e, "min").unwrap_or(0.0);
        let max = number(e, "max").filter(|max| *max > min).unwrap_or(min + 100.0);
        let step = number(e, "step").filter(|step| *step > 0.0).unwrap_or(1.0);
        let value = match value {
            Value::Num(n) if n.is_finite() => n,
            _ => min,
        };
        let (label, unit) = (string(e, "label"), string(e, "unit"));
        let shown = functions::format(value, "number", None, None).unwrap_or_default();
        let readout = if unit.starts_with(['$', '€', '£', '¥', '₹']) { format!("{unit}{shown}") } else { format!("{shown}{unit}") };
        let mut track = Slider::new(self.keyed(path), value.clamp(min, max) as f32)
            .range(min as f32..=max as f32)
            .step(step as f32)
            .label(if label.is_empty() { "Value".to_owned() } else { label.clone() })
            .hide_label()
            .value_text(readout.clone())
            .fill()
            .control_size(if pointer::coarse() { ControlSize::ExtraLarge } else { ControlSize::Small })
            .disabled(name.is_none());
        if let Some(name) = name {
            let (edit, card) = (self.cards.edit.clone(), self.key.to_owned());
            track = track.on_change(move |s: &mut S, at: f32, _| {
                // The track counts in f32: the step it is on gives the number as written.
                let steps = ((f64::from(at) - min) / step).round();
                let value = functions::clean(min + steps * step).clamp(min, max);
                edit(s, &card, CardEdit::Write { name: name.clone(), value: Value::Num(value) });
            });
        }
        let head = row()
            .min_w(0.0)
            .gap(12.0)
            .justify_between()
            .child(text(label).font(TEXT_SM).color(c.foreground).wrap().shrink())
            .child(text(readout).font(tabular(TEXT_SM_MEDIUM)).color(c.foreground).single_line().a11y_hidden());
        col().min_w(0.0).gap(4.0).child(head).child(track.build(theme::kit(&self.t.family, self.t.dark)))
    }

    fn choices(&self, e: &Element, path: &str) -> El {
        let (name, value) = self.bound(e);
        let field = |option: &Map, key: &str| option.get(key).map(words).unwrap_or_default();
        let options: Vec<(String, String)> = list(e, "options")
            .iter()
            .map(|option| match option {
                Value::Map(option) => (field(option, "value"), field(option, "label")),
                option => (words(option), words(option)),
            })
            .collect();
        let labels: Vec<&str> = options.iter().map(|(_, label)| label.as_str()).collect();
        let enabled = vec![name.is_some(); options.len()];
        let picked = words(&value);
        let active = options.iter().position(|(value, _)| *value == picked).unwrap_or(usize::MAX);
        let mut strip = Segmented::new("Options", &labels, active).options(&enabled);
        if pointer::coarse() {
            strip = strip.touch(TEXT_TOUCH_MEDIUM);
        }
        let (edit, card) = (self.cards.edit.clone(), self.key.to_owned());
        let values: Vec<String> = options.iter().map(|(value, _)| value.clone()).collect();
        strip.build(self.t, &self.keyed(path), false, move |s: &mut S, n: usize| {
            if let Some(name) = &name {
                edit(s, &card, CardEdit::Write { name: name.clone(), value: Value::Str(values[n].clone()) });
            }
        })
    }
}
