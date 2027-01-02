//! The standard library's fields: the ones whose value or words differ from a tool's, on the
//! same controls. A value is what that library keeps: a slider's is a list, boxes are by name.

use openui_lang::{Element, Map, Plan, Step, Value};
use rune::{El, Tx, col, el, icon, row, text};
use theme::icons as i;

use super::draw::{MAX_ROWS, Pen, elements, list, on_line, string, words};
use super::fields::{Range, choices, chosen, date, toggled};
use super::report::{inner, maps, recast, word, word_of};
use super::tool::{number, on, opened};
use super::{CardEdit, CardRun, Slot};
use crate::base::button::{Button, ButtonSize, ButtonVariant};
use crate::base::switch::Switch;
use crate::chat::question_card::check;
use crate::pointer;
use crate::type_::{TEXT_SM, TEXT_XS, floored};

/// The rows of an `EditableTable` that draw; each cell is a control.
const MAX_EDITED: usize = 60;

/// The values picked in a list of them: one word, or several.
fn picked(value: &Value) -> Vec<String> {
    match value {
        Value::List(items) => items.iter().map(words).filter(|w| !w.is_empty()).collect(),
        v => Some(words(v)).filter(|w| !w.is_empty()).into_iter().collect(),
    }
}

/// A cell of an `EditableTable` as its column's type holds it.
fn held(value: Option<&Value>, number: bool) -> Value {
    match value {
        Some(Value::Str(s)) if number => s.trim().parse().ok().filter(|n: &f64| n.is_finite()).map_or(Value::Null, Value::Num),
        Some(v) => v.clone(),
        None => Value::Null,
    }
}

impl<S: 'static> Pen<'_, S> {
    /// `FormControl`: a field under its label, with a hint.
    pub fn control(&self, e: &Element, path: &str) -> Option<El> {
        let input = inner(e, "input")?;
        let named = if string(input, "label").is_empty() { recast(input, &input.name, [("label", word(string(e, "label")))]) } else { input.clone() };
        let hint = Some(string(e, "hint")).filter(|h| !h.is_empty()).map(|h| text(h).font(floored(TEXT_XS)).color(self.quiet()).wrap());
        Some(col().w_full().min_w(0.0).gap(4.0).child(self.element(&named, &format!("{path}.i"))?).children(hint))
    }

    pub fn entry(&self, e: &Element, path: &str) -> El {
        match e.name.as_str() {
            "Input" => self.input(e, path, "value"),
            "TextArea" => self.text_area(e, path, "value"),
            "Select" => self.select(e, path, "value", &choices(e, "items")),
            "RadioGroup" => self.radios(e, path, "value", "", &choices(e, "items")),
            "DatePicker" if string(e, "mode") == "range" => self.dates(e, path),
            "DatePicker" => self.date(e, path, "value"),
            "Slider" => self.numbers(e, path),
            "CheckBoxGroup" => self.ticks(e, path, false),
            "SwitchGroup" => self.ticks(e, path, true),
            _ => self.options(e, path),
        }
    }

    /// A `DatePicker` of two days, `{from, to}`.
    fn dates(&self, e: &Element, path: &str) -> El {
        let field = self.field(e, "value", path);
        let held = match &field.value {
            Value::Map(m) => m.clone(),
            _ => Map::default(),
        };
        let at = |key: &str| date(&word_of(&held, key));
        let ends = [("from", "From", (None, at("to"))), ("to", "To", (at("from"), None))].map(|(key, label, within)| {
            let (enter, before) = (self.enter(&field.slot), held.clone());
            let control = self.day(&format!("{path}.{key}"), label, at(key), within, move |s: &mut S, day: String| {
                let mut value = before.clone();
                value.insert(key.to_owned(), Value::Str(day));
                enter(s, Value::Map(value));
            });
            col().grow(1.0).flex_basis(140.0).min_w(0.0).gap(4.0).child(text(label).font(floored(TEXT_XS)).color(self.quiet())).child(control)
        });
        self.labelled(&field, "", row().w_full().min_w(0.0).flex_wrap().gap(8.0).children(ends))
    }

    /// `Slider`, whose value is a list: one number, or the two ends of a range.
    fn numbers(&self, e: &Element, path: &str) -> El {
        let mut field = self.field(e, "value", path);
        let min = number(e, "min").unwrap_or(0.0);
        let max = number(e, "max").filter(|max| *max > min).unwrap_or(min + 100.0);
        let whole = if string(e, "variant") == "discrete" { 1.0 } else { (max - min) / 100.0 };
        let step = number(e, "step").filter(|step| *step > 0.0).unwrap_or(whole);
        let mut held: Vec<f64> = match &field.value {
            Value::List(items) => items.iter().filter_map(|v| if let Value::Num(n) = v { Some(*n) } else { None }).filter(|n| n.is_finite()).take(2).collect(),
            Value::Num(n) if n.is_finite() => vec![*n],
            _ => Vec::new(),
        };
        if held.is_empty() {
            held.push(min);
        }
        let label = std::mem::take(&mut field.label);
        let label = if label.is_empty() { string(e, "name") } else { label };
        let tracks = held.iter().enumerate().map(|(n, value)| {
            let label = match (held.len(), n) {
                (1, _) => label.clone(),
                (_, 0) => format!("{label}, from"),
                _ => format!("{label}, to"),
            };
            let (enter, all) = (self.enter(&field.slot), held.clone());
            self.track(&format!("{path}.{n}"), &label, *value, Range { min, max, step }, "", move |s: &mut S, at: f64| {
                let mut all = all.clone();
                all[n] = at;
                // One end pushes the other along.
                let other = 1 - n.min(1);
                if let Some(end) = all.get_mut(other).filter(|end| if n == 0 { **end < at } else { **end > at }) {
                    *end = at;
                }
                enter(s, Value::List(all.into_iter().map(Value::Num).collect()));
            })
        });
        let tracks = col().w_full().min_w(0.0).gap(8.0).children(tracks.collect::<Vec<_>>());
        self.labelled(&field, "", tracks)
    }

    /// `CheckBoxGroup` and `SwitchGroup`: a map of each item's name to whether it is on.
    fn ticks(&self, e: &Element, path: &str, switches: bool) -> El {
        let items = elements(e, "items", if switches { "SwitchItem" } else { "CheckBoxItem" });
        let defaults: Map = items.iter().map(|i| (string(i, "name"), Value::Bool(on(i, "defaultChecked")))).collect();
        let field = self.field(&recast(e, &e.name, [("defaultValue", Value::Map(defaults.clone()))]), "value", path);
        let mut held = defaults;
        if let Value::Map(m) = &field.value {
            held.extend(m.iter().map(|(k, v)| (k.clone(), v.clone())));
        }
        let rows = items.iter().enumerate().map(|(n, item)| {
            let name = string(item, "name");
            let ticked = held.get(&name) == Some(&Value::Bool(true));
            let label = Some(string(item, "label")).filter(|l| !l.is_empty()).unwrap_or_else(|| name.clone());
            let (role, mark) = if switches { ("switch", Switch::new(ticked).decorative().build(self.t)) } else { ("checkbox", check(self.t, ticked)) };
            let (enter, before) = (self.enter(&field.slot), held.clone());
            self.option_row(role, format!("{}-{n}", self.keyed(path)), mark, (&label, &string(item, "description")), ticked, false, move |s: &mut S| {
                let mut value = before.clone();
                value.insert(name.clone(), Value::Bool(!ticked));
                enter(s, Value::Map(value));
            })
        });
        let look = Some(string(e, "variant")).filter(|v| !v.is_empty()).unwrap_or_else(|| "clear".to_owned());
        let name = if field.label.is_empty() { string(e, "name") } else { field.label.clone() };
        let group = col().role("group").label(name).w_full().min_w(0.0).gap(6.0).children(rows.collect::<Vec<_>>());
        self.labelled(&field, "", self.framed(group, &look, 12.0))
    }

    /// `Chips` and `OptionCards`: one of several, or any of them.
    fn options(&self, e: &Element, path: &str) -> El {
        let c = &self.t.colors;
        let cards = e.name == "OptionCards";
        let many = string(e, "type") == "multiple";
        let field = self.field(e, "value", path);
        let held = picked(&field.value);
        let items = opened(list(e, "items")).into_iter().filter_map(|v| match v {
            Value::Element(item) if !string(item, "value").is_empty() => Some(&**item),
            _ => None,
        });
        let drawn = items.enumerate().map(|(n, item)| {
            let value = string(item, "value");
            let on_now = held.contains(&value);
            let able = !on(item, "disabled");
            let label = Some(string(item, if cards { "title" } else { "label" })).filter(|l| !l.is_empty()).unwrap_or_else(|| value.clone());
            let touch = pointer::coarse();
            let words = text(label.clone()).font(floored(TEXT_SM)).color(self.fore()).wrap().shrink();
            let body = if cards {
                let top = inner(item, "topContent").map(|top| match top.name.as_str() {
                    "Icon" => self.standard_icon(top, 20.0).color(c.muted_foreground),
                    _ => self.image(&string(top, "src"), string(top, "alt"), Some(16.0 / 9.0), 8.0, false, &format!("{path}.{n}")),
                });
                let under = Some(string(item, "subtitle")).filter(|s| !s.is_empty()).map(|s| text(s).font(floored(TEXT_XS)).color(self.quiet()).wrap());
                // The tick's place is kept, so a pick moves no words.
                let tick = el().size(14.0, 14.0).children(on_now.then(|| icon(&i::CHECK, 14.0).color(self.fore()))).a11y_hidden();
                let head = row().w_full().min_w(0.0).gap(8.0).justify_between().items_start().child(words).child(on_line(tick));
                col().grow(1.0).flex_basis(140.0).min_w(0.0).padding(12.0).gap(6.0).radius(10.0).children(top).child(head).children(under)
            } else {
                let icon = inner(item, "icon").map(|i| self.standard_icon(i, 14.0).color(self.quiet()));
                row().max_w_full().px(12.0).py(if touch { 10.0 } else { 5.0 }).gap(6.0).items_center().radius(if touch { 22.0 } else { 15.0 }).children(icon).child(words)
            };
            let look = if cards { chosen } else { toggled };
            let out = look(self.t, body, on_now).key(format!("{}-{n}", self.keyed(path))).role(if many { "checkbox" } else { "radio" }).label(label).checked(on_now).disabled(!able);
            if !able {
                return out.opacity(0.5);
            }
            let (enter, before) = (self.enter(&field.slot), held.clone());
            out.focusable(true).focus_ring(2.0, 1.0, c.focus_ring).on_press(move |s: &mut S| {
                let mut now: Vec<String> = if many { before.clone() } else { Vec::new() };
                if on_now {
                    now.retain(|v| *v != value);
                } else {
                    now.push(value.clone());
                }
                let value = if many { Value::List(now.into_iter().map(Value::Str).collect()) } else { now.pop().map_or(Value::Null, Value::Str) };
                enter(s, value);
            })
        });
        let name = if field.label.is_empty() { string(e, "name") } else { field.label.clone() };
        let group = row().role(if many { "group" } else { "radiogroup" }).label(name).w_full().min_w(0.0).flex_wrap().items_stretch().gap(if cards { 8.0 } else { 6.0 }).children(drawn.collect::<Vec<_>>());
        self.labelled(&field, "", group)
    }

    /// `EditableTable`: each cell a control, and once one changed, a bar to send the changes or
    /// put them back.
    pub fn editable(&self, e: &Element, path: &str) -> Option<El> {
        let columns = maps(e, "columns");
        if columns.is_empty() {
            return None;
        }
        let c = &self.t.colors;
        let widget = self.widget(e, path);
        // What the reader sent last is what the next change is measured from.
        let sent = Slot::Own(format!("{widget}#sent"));
        let base = self.view.entered(&sent).cloned().unwrap_or_else(|| Value::List(list(e, "data").to_vec()));
        let rows: &[Value] = if let Value::List(rows) = &base { rows } else { &[] };
        if rows.len() > MAX_EDITED {
            self.leave_out();
        }
        let before = self.sending.replace(None);
        let mut changes: Vec<(Slot, Value)> = Vec::new();
        let mut entries: Vec<(String, String)> = Vec::new();
        let mut after = Vec::new();
        let mut cells = Vec::new();
        for (n, at) in rows.iter().enumerate() {
            let Value::Map(at) = at else { continue };
            let id = word_of(at, "id");
            let values = match at.get("values") {
                Some(Value::List(values)) => values.as_slice(),
                _ => &[],
            };
            let mut now = Vec::new();
            let mut line = Vec::new();
            for (m, column) in columns.iter().enumerate() {
                let kind = word_of(column, "type");
                let was = held(values.get(m), kind == "number");
                let place = format!("{widget}#{id}.{m}");
                let slot = Slot::Own(place.clone());
                let value = self.view.entered(&slot).cloned().unwrap_or_else(|| was.clone());
                let head = Some(word_of(column, "header")).filter(|h| !h.is_empty()).unwrap_or_else(|| word_of(column, "key"));
                if value != was {
                    entries.push((format!("{id}, {head}"), format!("{} (was {})", words(&value), words(&was))));
                    changes.push((slot, was.clone()));
                }
                now.push(value);
                if n < MAX_EDITED.min(MAX_ROWS) {
                    let name = match kind.as_str() {
                        "number" | "url" => kind.as_str(),
                        _ => "text",
                    };
                    let options = column.get("options").cloned().unwrap_or(Value::Null);
                    let props = [("value", was), ("type", word(name)), ("placeholder", word(head)), ("options", options)];
                    let field = Element { statement: Some(place), ..recast(&Element { name: String::new(), props: Map::default(), statement: None, partial: false, dynamic: false }, "Input", props) };
                    let path = format!("{path}.{n}.{m}");
                    line.push(match kind.as_str() {
                        "select" => self.select(&field, &path, "value", &choices(&field, "options")),
                        "date-single" => self.date(&field, &path, "value"),
                        _ => self.input(&field, &path, "value"),
                    });
                }
            }
            let mut row = at.clone();
            row.insert("values".to_owned(), Value::List(now));
            after.push(Value::Map(row));
            if !line.is_empty() {
                cells.push(line);
            }
        }
        self.sending.replace(before);
        let heads = columns.iter().map(|column| {
            let wide = if word_of(column, "type") == "number" { 96.0 } else { 140.0 };
            let width = match column.get("width") {
                Some(Value::Num(w)) => (*w as f32).clamp(64.0, 480.0),
                _ => wide,
            };
            (word_of(column, "header"), width, false)
        });
        let sheet = self.sheet(path, heads.collect(), cells);
        if changes.is_empty() {
            return Some(col().w_full().min_w(0.0).child(sheet));
        }
        let count = changes.len();
        let size = if pointer::coarse() { ButtonSize::Touch } else { ButtonSize::Sm };
        let edit = self.edit();
        let reset = Button::new("Reset").variant(ButtonVariant::Ghost).size(size).build(self.t).on_press(move |s: &mut S| {
            for (slot, value) in &changes {
                edit(s, CardEdit::Write { slot: slot.clone(), value: value.clone() });
            }
        });
        let mut save = Button::new("Save changes").size(size).disabled(!self.can_send()).build(self.t);
        if self.can_send() {
            let name = string(e, "name");
            let message = if name.is_empty() { "Save changes".to_owned() } else { format!("Save changes to {name}") };
            let plan = Plan { steps: vec![Step::ToAssistant { message: message.clone(), context: None }] };
            let run = CardRun { card: self.key.to_owned(), program: self.program.to_owned(), plan: Some(plan), label: message, entries, checks: false };
            let (edit, send) = (self.edit(), self.pressing(run));
            save = save.on_press(move |s: &mut S, tx: &mut Tx| {
                edit(s, CardEdit::Write { slot: sent.clone(), value: Value::List(after.clone()) });
                send(s, tx);
            });
        }
        let said = if count == 1 { "1 cell changed".to_owned() } else { format!("{count} cells changed") };
        let bar = row().w_full().min_w(0.0).flex_wrap().gap(8.0).items_center().child(text(said).font(floored(TEXT_XS)).color(c.muted_foreground)).child(el().grow(1.0)).child(reset).child(save);
        Some(col().w_full().min_w(0.0).gap(8.0).child(sheet).child(bar))
    }
}
