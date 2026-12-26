//! Controls the reader enters something in, and the forms that send what they hold. Each keeps
//! its value in the `$name` it is bound to, or on its own.

use std::cell::RefCell;
use std::rc::Rc;

use openui_lang::{Element, Map, Value, rules};
use rune::{El, Key, KeyEvent, TextEdit, Tx, col, el, row, text};
use rune_kit::{ControlSize, Slider};

use super::buttons::{Sending, press};
use super::draw::{Pen, list, on_line, string, washed, words};
use super::functions;
use super::tool::{number, on};
use super::{CardEdit, Slot, Typed};
use crate::Segmented;
use crate::base::diff_stat_counts::tabular;
use crate::base::input::Input;
use crate::base::label::label_for;
use crate::base::textarea::Textarea;
use crate::chat::question_card::check;
use crate::overlay::FieldMenu as _;
use crate::overlay::datetime::{DateTimeField, Minute};
use crate::overlay::select::Select;
use crate::pointer;
use crate::type_::{TEXT_SM, TEXT_SM_MEDIUM, TEXT_TOUCH_MEDIUM, TEXT_XS, TITLE_2XL, floored};

/// One control as the card draws it.
pub(super) struct Field {
    pub slot: Slot,
    pub value: Value,
    pub label: String,
    /// Why its value does not do, once its form was sent with it.
    pub problem: Option<String>,
}

/// One choice of a list.
pub(super) struct Choice {
    pub value: String,
    pub label: String,
    pub description: String,
}

/// The choices in a list prop: bare words, or a value with its label.
pub(super) fn choices(e: &Element, prop: &str) -> Vec<Choice> {
    fn read(m: &Map) -> Choice {
        let word = |key: &str| m.get(key).map(words).unwrap_or_default();
        let (value, label) = (word("value"), word("label"));
        let either = |a: &str, b: &str| if a.is_empty() { b.to_owned() } else { a.to_owned() };
        Choice { value: either(&value, &label), label: either(&label, &value), description: word("description") }
    }
    fn add(value: &Value, out: &mut Vec<Choice>) {
        match value {
            Value::List(inner) => inner.iter().for_each(|v| add(v, out)),
            Value::Map(m) => out.push(read(m)),
            Value::Element(item) => out.push(read(&item.props)),
            Value::Null => {}
            v => out.push(Choice { value: words(v), label: words(v), description: String::new() }),
        }
    }
    let mut out = Vec::new();
    list(e, prop).iter().for_each(|v| add(v, &mut out));
    out
}

/// `2026-12-24`, or None for anything else.
pub(super) fn date(value: &str) -> Option<Minute> {
    let mut parts = value.trim().splitn(3, '-').map(str::parse::<i64>);
    let (year, month, day) = (parts.next()?.ok()?, parts.next()?.ok()?, parts.next()?.ok()?);
    let (month, day) = (u8::try_from(month).ok()?, u8::try_from(day).ok()?);
    let whole = (1..=9999).contains(&year) && (1..=12).contains(&month) && (1..=crate::overlay::datetime::month_length(year, month)).contains(&day);
    whole.then_some(Minute { year, month, day, hour: 0, minute: 0 })
}

fn day_of(at: Minute) -> String {
    format!("{:04}-{:02}-{:02}", at.year, at.month, at.day)
}

/// `90` as `1:30`, and `3700` as `1:01:40`.
pub(super) fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0).round() as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

/// What `value` says in the message a form sends.
fn said(value: &Value) -> String {
    match value {
        Value::Bool(true) => "yes".to_owned(),
        Value::Bool(false) => "no".to_owned(),
        Value::List(items) => items.iter().map(said).collect::<Vec<_>>().join(", "),
        Value::Map(m) if m.contains_key("from") || m.contains_key("to") => {
            let end = |key: &str| m.get(key).map(words).filter(|w| !w.is_empty()).unwrap_or_else(|| "open".to_owned());
            format!("{} to {}", end("from"), end("to"))
        }
        // Boxes by name: the ticked ones.
        Value::Map(m) => m.iter().filter(|(_, v)| **v == Value::Bool(true)).map(|(k, _)| k.as_str()).collect::<Vec<_>>().join(", "),
        v => words(v),
    }
}

/// How a card that can be picked looks. Its own mark says it is picked; the fill and the edge
/// only help.
pub(super) fn chosen(t: &theme::Tokens, e: El, picked: bool) -> El {
    let c = &t.colors;
    if picked { e.border(1.0, c.foreground.alpha(0.12)).fill(c.foreground.alpha(0.03)) } else { washed(t, e.border(1.0, c.border)) }
}

/// The same for a pill, which has no mark.
pub(super) fn toggled(t: &theme::Tokens, e: El, picked: bool) -> El {
    let c = &t.colors;
    let e = e.border(1.0, c.border);
    if picked { e.fill(c.foreground.alpha(0.1)) } else { washed(t, e) }
}

/// The ends of a slider and its step.
#[derive(Clone, Copy)]
pub(super) struct Range {
    pub min: f64,
    pub max: f64,
    pub step: f64,
}

impl<S: 'static> Pen<'_, S> {
    /// The control `e` drew at `path`: where its value is, and what that is now. Inside a form
    /// it also leaves that value for the form's buttons.
    pub fn field(&self, e: &Element, prop: &str, path: &str) -> Field {
        let (slot, start) = match e.props.get(prop) {
            Some(Value::Bind(name)) => (Slot::State(name.clone()), Value::Null),
            value => (Slot::Own(self.widget(e, path)), value.cloned().unwrap_or(Value::Null)),
        };
        let value = match &slot {
            Slot::State(name) => self.page.runtime.store().get(name).cloned().unwrap_or(Value::Null),
            Slot::Own(_) => self.view.entered(&slot).cloned().unwrap_or(start),
        };
        let default = || e.props.get("defaultValue").cloned().filter(|_| self.view.entered(&slot).is_none());
        let value = if value.is_null() { default().unwrap_or(Value::Null) } else { value };
        let label = string(e, "label");
        let mut field = Field { slot, value, label, problem: None };
        if let Some(sending) = self.sending.borrow().as_ref() {
            let mut form = sending.borrow_mut();
            let asked = e.props.get("rules").map(rules::parse).unwrap_or_default();
            // An unticked box is a `false`, which for `required` is still empty.
            let held = if field.value == Value::Bool(false) { &Value::Null } else { &field.value };
            let problem = rules::check(held, &asked);
            form.wrong |= problem.is_some();
            // A secret goes to nobody: a message stays in the chat for good.
            let secret = string(e, "type") == "password";
            let shown = Some(said(&field.value)).map(|s| if secret && !s.is_empty() { "(entered, not sent)".to_owned() } else { s }).unwrap_or_default();
            if !shown.is_empty() {
                let given = string(e, "name");
                let name = match &field.slot {
                    _ if !field.label.is_empty() => field.label.clone(),
                    _ if !given.is_empty() => given,
                    Slot::State(name) | Slot::Own(name) => name.trim_start_matches('$').to_owned(),
                };
                form.entries.push((name, shown));
            }
            if self.view.tried(&form.form) {
                field.problem = problem;
            }
        }
        field
    }

    /// Enters `value` in `slot`.
    pub fn enter(&self, slot: &Slot) -> impl Fn(&mut S, Value) + Clone + 'static + use<S> {
        let (edit, slot) = (self.edit(), slot.clone());
        move |s: &mut S, value: Value| edit(s, CardEdit::Write { slot: slot.clone(), value })
    }

    /// A control under its label, over what is wrong with it.
    pub fn labelled(&self, field: &Field, key: &str, control: El) -> El {
        let mut out = col().w_full().min_w(0.0).gap(6.0);
        if !field.label.is_empty() {
            let name = label_for(self.t, field.label.clone(), false, key.to_owned()).color(self.fore()).wrap();
            out = out.child(if pointer::coarse() { name.font(TEXT_TOUCH_MEDIUM) } else { name });
        }
        out = out.child(control);
        if let Some(why) = &field.problem {
            out = out.child(text(why.clone()).font(floored(TEXT_XS)).color(self.t.colors.destructive).wrap().role("alert"));
        }
        out
    }

    /// `Form`: its fields go with what its buttons send, once every rule passes.
    pub fn form(&self, e: &Element, path: &str) -> El {
        let form = self.widget(e, path);
        let sending = Rc::new(RefCell::new(Sending { form, ..Sending::default() }));
        let before = self.sending.replace(Some(sending));
        let body = self.lines(e, path, 16.0);
        self.sending.replace(before);
        body.role("form").w_full()
    }

    pub fn input(&self, e: &Element, path: &str, prop: &str) -> El {
        let field = self.field(e, prop, path);
        let typed = if string(e, "type") == "number" { Typed::Number } else { Typed::Text };
        let key = self.keyed(path);
        let fresh;
        let edit = match self.view.typing(&field.slot, &field.value) {
            Some(edit) => edit,
            None => {
                fresh = TextEdit::new(&words(&field.value));
                &fresh
            }
        };
        let name = if field.label.is_empty() { string(e, "placeholder") } else { field.label.clone() };
        let input = Input::new(edit).placeholder(string(e, "placeholder")).label(name).invalid(field.problem.is_some()).build(self.t).key(key.clone());
        let input = if typed == Typed::Number { input.role("spinbutton") } else { input };
        let input = if string(e, "type") == "password" { input.secure() } else { input };
        // Return sends the form when it has the one filled button to do it.
        let (cards, card, form) = (self.cards.clone(), self.key.to_owned(), self.sending.borrow().clone());
        let input = self.typed(input, &field, typed).on_input_key(move |s: &mut S, key: &KeyEvent, tx: &mut Tx| {
            let Some(form) = form.as_deref().filter(|_| key.key == Key::Enter) else { return false };
            let run = match form.borrow().primary.as_slice() {
                [only] => only.clone(),
                _ => return false,
            };
            press(s, tx, &cards, &card, run, Some(form));
            true
        });
        self.labelled(&field, &key, input)
    }

    /// Connects a text field to its place in the card.
    fn typed(&self, input: El, field: &Field, typed: Typed) -> El {
        let (card, key, slot, start) = (self.cards.card.clone(), self.key.to_owned(), field.slot.clone(), field.value.clone());
        let (card2, key2, slot2) = (card.clone(), key.clone(), slot.clone());
        input
            .on_edit_menu(rune::edit_access(move |s: &mut S| card(s, &key).text(&slot, &start)))
            .on_input_change(move |s: &mut S, _tx: &mut Tx| {
                card2(s, &key2).typed(&slot2, typed);
            })
    }

    pub fn text_area(&self, e: &Element, path: &str, prop: &str) -> El {
        let field = self.field(e, prop, path);
        let key = self.keyed(path);
        let fresh;
        let edit = match self.view.typing(&field.slot, &field.value) {
            Some(edit) => edit,
            None => {
                fresh = TextEdit::new(&words(&field.value));
                &fresh
            }
        };
        let rows = number(e, "rows").unwrap_or(3.0).clamp(2.0, 20.0) as u32;
        let name = if field.label.is_empty() { string(e, "placeholder") } else { field.label.clone() };
        let area = Textarea::new(edit).placeholder(string(e, "placeholder")).label(name).rows(rows).build(self.t).key(key.clone());
        let area = self.typed(area, &field, Typed::Text);
        self.labelled(&field, &key, area)
    }

    pub fn select(&self, e: &Element, path: &str, prop: &str, options: &[Choice]) -> El {
        let field = self.field(e, prop, path);
        let key = self.keyed(path);
        let labels: Vec<&str> = options.iter().map(|o| o.label.as_str()).collect();
        let held = words(&field.value);
        let values: Vec<String> = options.iter().map(|o| o.value.clone()).collect();
        let (enter, close) = (self.enter(&field.slot), self.float(path, false));
        let hint = Some(string(e, "placeholder")).filter(|p| !p.is_empty()).unwrap_or_else(|| "Select".to_owned());
        let select = Select::new(key.clone(), &labels)
            .value(options.iter().position(|o| o.value == held && !held.is_empty()))
            .label(if field.label.is_empty() { hint.clone() } else { field.label.clone() })
            .placeholder(hint)
            .touch(pointer::coarse())
            .wrap_options(true)
            .open(self.floats(path))
            .on_open(self.float(path, !self.floats(path)))
            .on_pick({
                let close = close.clone();
                move |s: &mut S, n: usize| {
                    enter(s, Value::Str(values[n].clone()));
                    close(s);
                }
            })
            .on_close(close);
        let control = self.with_layer(|layer| select.build(self.t, layer)).w_full();
        self.labelled(&field, &format!("{key}-trigger"), control)
    }

    pub fn date(&self, e: &Element, path: &str, prop: &str) -> El {
        let field = self.field(e, prop, path);
        let bound = |prop: &str| date(&string(e, prop));
        let enter = self.enter(&field.slot);
        let label = if field.label.is_empty() { "Date" } else { &field.label };
        let control = self.day(path, label, date(&words(&field.value)), (bound("min"), bound("max")), move |s: &mut S, day: String| enter(s, Value::Str(day)));
        self.labelled(&field, &self.keyed(path), control)
    }

    /// One day, picked from a calendar.
    pub fn day(&self, path: &str, label: &str, held: Option<Minute>, (min, max): (Option<Minute>, Option<Minute>), enter: impl Fn(&mut S, String) + Clone + 'static) -> El {
        let today = || date(&functions::today()).unwrap_or(Minute { year: 2026, month: 1, day: 1, hour: 0, minute: 0 });
        let picker = DateTimeField::new(self.keyed(path))
            .value(held.or(min).unwrap_or_else(today))
            .label(label.to_owned())
            .touch(pointer::coarse())
            .date_only(held.is_some(), min, max)
            .open(self.floats(path))
            .on_open(self.float(path, !self.floats(path)))
            .on_change(move |s: &mut S, at: Minute| enter(s, day_of(at)))
            .on_close(self.float(path, false));
        self.with_layer(|layer| picker.build(self.t, layer))
    }

    /// A tick box or a radio with its words, all one press.
    pub fn option_row(&self, role: &'static str, key: String, mark: El, choice: (&str, &str), picked: bool, struck: bool, press: impl Fn(&mut S) + 'static) -> El {
        let c = &self.t.colors;
        let (label, description) = choice;
        let touch = pointer::coarse();
        let font = floored(TEXT_SM);
        let mut words = text(label.to_owned()).font(font).color(if struck { self.quiet() } else { self.fore() }).wrap();
        if struck {
            words = words.strike(0, label.len(), None);
        }
        let mut body = col().grow(1.0).min_w(0.0).child(words);
        if !description.is_empty() {
            body = body.child(text(description.to_owned()).font(floored(TEXT_XS)).color(self.quiet()).wrap());
        }
        row()
            .key(key)
            .role(role)
            .label(label.to_owned())
            .checked(picked)
            .min_w(0.0)
            .gap(10.0)
            .items_start()
            .radius(6.0)
            .py(if touch { 10.0 } else { 3.0 })
            .focusable(true)
            .focus_ring(2.0, 1.0, c.focus_ring)
            .child(on_line(mark))
            .child(body)
            .on_press(press)
    }

    pub fn checkbox(&self, e: &Element, path: &str) -> El {
        let mut field = self.field(e, "checked", path);
        let ticked = field.value == Value::Bool(true);
        let label = std::mem::take(&mut field.label);
        let enter = self.enter(&field.slot);
        let row = self.option_row("checkbox", self.keyed(path), check(self.t, ticked), (&label, ""), ticked, ticked && on(e, "lineThrough"), move |s: &mut S| enter(s, Value::Bool(!ticked)));
        self.labelled(&field, "", row)
    }

    pub fn dot(&self, picked: bool) -> El {
        let c = &self.t.colors;
        let ring = row().size(16.0, 16.0).center().radius(999.0).a11y_hidden();
        if picked { ring.fill(c.primary_fill).child(el().size(6.0, 6.0).radius(999.0).fill(c.primary_foreground)) } else { ring.border(1.5, c.field_border) }
    }

    pub fn radios(&self, e: &Element, path: &str, prop: &str, look: &str, options: &[Choice]) -> El {
        let c = &self.t.colors;
        let field = self.field(e, prop, path);
        let held = words(&field.value);
        let key = self.keyed(path);
        let rows = options.iter().enumerate().map(|(n, o)| {
            let picked = o.value == held;
            let (enter, value) = (self.enter(&field.slot), o.value.clone());
            let pick = move |s: &mut S| enter(s, Value::Str(value.clone()));
            let key = format!("{key}-{n}");
            if look == "pills" {
                let words = text(o.label.clone()).font(floored(TEXT_SM)).color(c.foreground).wrap();
                let pill = row().key(key).role("radio").label(o.label.clone()).checked(picked).px(12.0).py(if pointer::coarse() { 10.0 } else { 5.0 }).radius(999.0).focusable(true).focus_ring(2.0, 1.0, c.focus_ring);
                return toggled(self.t, pill, picked).child(words).on_press(pick);
            }
            let row = self.option_row("radio", key, self.dot(picked), (&o.label, &o.description), picked, false, pick);
            if look != "cards" {
                return row;
            }
            chosen(self.t, row.px(12.0).py(10.0).radius(10.0).grow(1.0).flex_basis(200.0), picked)
        });
        let group = match look {
            "pills" => row().flex_wrap().gap(6.0),
            "cards" => row().flex_wrap().items_stretch().gap(8.0),
            _ => col().gap(6.0),
        };
        let name = if field.label.is_empty() { "Options".to_owned() } else { field.label.clone() };
        let group = group.role("radiogroup").label(name).directional_focus().w_full().min_w(0.0).children(rows);
        self.labelled(&field, "", group)
    }

    /// Its label and value, over the track.
    pub fn slider(&self, e: &Element, path: &str, prop: &str) -> El {
        let field = self.field(e, prop, path);
        let min = number(e, "min").unwrap_or(0.0);
        let max = number(e, "max").filter(|max| *max > min).unwrap_or(min + 100.0);
        let step = number(e, "step").filter(|step| *step > 0.0).unwrap_or(1.0);
        let value = match field.value {
            Value::Num(n) if n.is_finite() => n,
            _ => min,
        };
        let enter = self.enter(&field.slot);
        let mut out = self.track(path, &field.label, value, Range { min, max, step }, &string(e, "unit"), move |s: &mut S, n: f64| enter(s, Value::Num(n)));
        let marks: Vec<(f64, String)> = list(e, "marks")
            .iter()
            .filter_map(|mark| match mark {
                Value::Map(m) => match m.get("value") {
                    Some(Value::Num(at)) if (min..=max).contains(at) => Some((*at, m.get("label").map(words).unwrap_or_default())),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        if !marks.is_empty() {
            out = out.child(self.marks(&marks, min, max));
        }
        out
    }

    /// A label with the value beside it, over the track that changes it.
    pub fn track(&self, path: &str, label: &str, value: f64, Range { min, max, step }: Range, unit: &str, enter: impl Fn(&mut S, f64) + 'static) -> El {
        let written = |n: f64| {
            let shown = functions::format(n, "number", None, None).unwrap_or_default();
            if unit.starts_with(['$', '€', '£', '¥', '₹']) { format!("{unit}{shown}") } else { format!("{shown}{unit}") }
        };
        let track = Slider::new(self.keyed(path), value.clamp(min, max) as f32)
            .range(min as f32..=max as f32)
            .step(step as f32)
            .label(if label.is_empty() { "Value" } else { label }.to_owned())
            .hide_label()
            .value_text(written(value))
            .fill()
            .control_size(if pointer::coarse() { ControlSize::ExtraLarge } else { ControlSize::Small })
            .on_change(move |s: &mut S, at: f32, _| {
                // The track counts in f32: the step it is on gives the number as written.
                let steps = ((f64::from(at) - min) / step).round();
                enter(s, functions::clean(min + steps * step).clamp(min, max));
            });
        let head = row()
            .min_w(0.0)
            .gap(12.0)
            .justify_between()
            .child(text(label.to_owned()).font(floored(TEXT_SM)).color(self.fore()).wrap().shrink())
            .child(text(written(value)).font(tabular(floored(TEXT_SM_MEDIUM))).color(self.fore()).single_line().a11y_hidden());
        col().min_w(0.0).gap(4.0).child(head).child(track.build(theme::kit(&self.t.family, self.t.dark)))
    }

    /// The words under a slider's track, each centred on its value and the ends kept inside.
    fn marks(&self, marks: &[(f64, String)], min: f64, max: f64) -> El {
        let at = |n: f64| ((n - min) / (max - min)) as f32;
        let mut line = row().w_full().min_w(0.0);
        for (n, (value, label)) in marks.iter().enumerate() {
            // Each label owns the track from halfway to the one before to halfway to the next.
            let from = if n == 0 { 0.0 } else { (at(marks[n - 1].0) + at(*value)) / 2.0 };
            let to = marks.get(n + 1).map_or(1.0, |next| (at(*value) + at(next.0)) / 2.0);
            let place = at(*value);
            let words = text(label.clone()).font(floored(TEXT_XS)).color(self.quiet()).wrap();
            let cell = row().w_frac((to - from).max(0.0)).min_w(0.0).child(words);
            line = line.child(if place <= from + 0.01 { cell } else if place >= to - 0.01 { cell.justify_end() } else { cell.justify_center() });
        }
        line
    }

    pub fn segments(&self, e: &Element, path: &str) -> El {
        let field = self.field(e, "value", path);
        let options = choices(e, "options");
        let labels: Vec<&str> = options.iter().map(|o| o.label.as_str()).collect();
        let held = words(&field.value);
        let active = options.iter().position(|o| o.value == held).unwrap_or(usize::MAX);
        let mut strip = Segmented::new("Options", &labels, active);
        if pointer::coarse() {
            strip = strip.touch(TEXT_TOUCH_MEDIUM);
        }
        let enter = self.enter(&field.slot);
        let values: Vec<String> = options.iter().map(|o| o.value.clone()).collect();
        strip.build(self.t, &self.keyed(path), on(e, "block"), move |s: &mut S, n: usize| enter(s, Value::Str(values[n].clone())))
    }

    /// `Timer`: counts the seconds in its `$name` down to nothing.
    pub fn timer(&self, e: &Element, path: &str) -> El {
        let c = &self.t.colors;
        let field = self.field(e, "seconds", path);
        let left = match field.value {
            Value::Num(n) if n.is_finite() => n.max(0.0),
            _ => 0.0,
        };
        let full = match &field.slot {
            Slot::State(name) => match self.page.runtime.parsed().state.get(name) {
                Some(Value::Num(n)) => *n,
                _ => left,
            },
            Slot::Own(_) => match e.props.get("seconds") {
                Some(Value::Num(n)) => *n,
                _ => left,
            },
        };
        let runs = self.view.counts(&field.slot);
        let small = |name: &str, key: &str, glyph: &str, able: bool| {
            let side = if pointer::coarse() { 44.0 } else { 32.0 };
            let out = row().key(format!("{}-{key}", self.keyed(path))).role("button").label(name.to_owned()).size(side, side).center().radius(999.0).disabled(!able);
            let out = out.children(super::glyph::glyph(glyph, 16.0).map(|g| g.color(c.foreground).a11y_hidden())).border(1.0, c.border);
            if able { washed(self.t, out).focusable(true).focus_ring(2.0, 2.0, c.focus_ring) } else { out.opacity(0.5) }
        };
        let mut start = small(if runs { "Pause" } else { "Start" }, "run", if runs { "pause" } else { "play" }, left > 0.0);
        if left > 0.0 {
            let (edit, slot) = (self.edit(), field.slot.clone());
            start = start.on_press(move |s: &mut S| edit(s, CardEdit::Count { slot: slot.clone(), from: (!runs).then_some(left) }));
        }
        let mut reset = small("Reset", "reset", "rotate-ccw", left != full);
        if left != full {
            let (edit, enter, slot) = (self.edit(), self.enter(&field.slot), field.slot.clone());
            reset = reset.on_press(move |s: &mut S| {
                edit(s, CardEdit::Count { slot: slot.clone(), from: None });
                enter(s, Value::Num(full));
            });
        }
        let face = text(clock(left)).font(tabular(TITLE_2XL)).color(self.fore()).single_line().role("timer").grow(1.0);
        let mut out = col().w_full().min_w(0.0).gap(2.0);
        if !field.label.is_empty() {
            out = out.child(text(field.label.clone()).font(floored(TEXT_XS)).color(self.quiet()).wrap());
        }
        out.child(row().w_full().gap(8.0).items_center().child(face).child(start).child(reset))
    }
}

#[cfg(test)]
#[path = "fields_tests.rs"]
mod tests;
