//! `ElicitationPrompt`: an agent's form or link request in place of the composer. A form's
//! fields are typed (text, number, whole number, a yes/no, one pick, several picks) and checked
//! on Submit as the web client checks them; Cancel, Decline and Submit (Done for a link) answer
//! through the model's `respondElicitation`. A form shaped as an agent's question batch goes to
//! the stepper in `elicitation_questions`.

use crate::overlay::FieldMenu as _;
use std::collections::{BTreeMap, BTreeSet};

use model::acp::Event;
use model::acp::approvals::PendingElicitation;
use rune::{El, Key, KeyEvent, TextEdit, Tx, col, row, text};
use serde_json::{Map, Value, json};
use theme::Tokens;
use theme::icons as i;

use super::Lenses;
use super::elicitation_questions::{question_shape, stepper};
use super::prompt_card::{INSET, Weight, answer, footer, panel, small};
use super::question_card::{check, submit_words};
use crate::Input;
use crate::base::button::{GHOST_HOVER, GHOST_PRESS};
use crate::overlay::Select;
use crate::overlay::menu::MENU_PICKED;
use crate::type_::{TEXT_BASE_MEDIUM, TEXT_SM, TEXT_TOUCH};

#[path = "plan_review.rs"]
pub mod plan_review;

/// One field of the form (`ElicitationField`).
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub name: String,
    pub kind: String,
    pub required: bool,
    pub title: Option<String>,
    pub description: Option<String>,
    /// `(value, label, description)`.
    pub options: Vec<(String, String, Option<String>)>,
}

impl Field {
    /// The title when not blank, else the name.
    pub fn label(&self) -> &str {
        self.title.as_deref().filter(|t| !t.trim().is_empty()).unwrap_or(&self.name)
    }
}

pub fn fields(p: &PendingElicitation) -> Vec<Field> {
    let s = |o: &model::acp::types::Object, k: &str| o.get(k).and_then(Value::as_str).map(str::to_owned);
    p.fields
        .iter()
        .map(|f| Field {
            name: s(f, "name").unwrap_or_default(),
            kind: s(f, "kind").unwrap_or_else(|| "string".into()),
            required: f.get("required").and_then(Value::as_bool).unwrap_or(false),
            title: s(f, "title"),
            description: s(f, "description").filter(|d| !d.is_empty()),
            options: f
                .get("options")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .map(|o| {
                    let g = |k: &str| o.get(k).and_then(Value::as_str).map(str::to_owned);
                    (g("value").unwrap_or_default(), g("label").unwrap_or_default(), g("description").filter(|d| !d.is_empty()))
                })
                .collect(),
        })
        .collect()
}

/// What the reader entered in an open form.
#[derive(Clone, Debug, Default)]
pub struct Form {
    pub texts: BTreeMap<String, TextEdit>,
    pub flags: BTreeMap<String, bool>,
    pub picks: BTreeMap<String, Vec<String>>,
    /// The field the last Submit stopped at, and why (shown inline on a phone).
    pub error: Option<(String, String)>,
    /// The question batch's step.
    pub step: usize,
    /// Questions passed with Skip, for the step track; an answer given later wins.
    pub skipped: BTreeSet<String>,
    /// The single-choice field whose list is open.
    pub select_open: Option<String>,
    /// The question batch folded to its one-line bar (`minimized`).
    pub minimized: bool,
}

impl PartialEq for Form {
    fn eq(&self, other: &Self) -> bool {
        let texts = |f: &Form| f.texts.iter().map(|(k, v)| (k.clone(), v.text.clone())).collect::<Vec<_>>();
        texts(self) == texts(other)
            && self.flags == other.flags
            && self.picks == other.picks
            && self.error == other.error
            && self.step == other.step
            && self.skipped == other.skipped
            && self.select_open == other.select_open
            && self.minimized == other.minimized
    }
}

impl Form {
    pub fn text(&mut self, field: &str) -> &mut TextEdit {
        self.texts.entry(field.to_owned()).or_insert_with(|| TextEdit::new(""))
    }

    /// One pick for a single-choice field; a toggle for a multi-choice one.
    pub fn pick(&mut self, field: &str, value: &str, multi: bool) {
        let picked = self.picks.entry(field.to_owned()).or_default();
        if !multi {
            *picked = vec![value.to_owned()];
        } else if let Some(at) = picked.iter().position(|v| v == value) {
            picked.remove(at);
        } else {
            picked.push(value.to_owned());
        }
        if self.error.as_ref().is_some_and(|(f, _)| f == field) {
            self.error = None;
        }
    }

    /// The select's pick: `None` is its empty "Select" row, which clears the field.
    pub fn select(&mut self, field: &str, value: Option<&str>) {
        match value {
            Some(v) => self.pick(field, v, false),
            None => {
                self.picks.remove(field);
                if self.error.as_ref().is_some_and(|(f, _)| f == field) {
                    self.error = None;
                }
            }
        }
        self.select_open = None;
    }
}

/// The key of the control a failed Submit focuses for `f`: the select's trigger, a list's first
/// option, else the field itself.
pub fn focus_key(f: &Field) -> String {
    match f.kind.as_str() {
        "enum" => format!("elicitation-field-{}-trigger", f.name),
        "multi-enum" => format!("elicitation-field-{}-0", f.name),
        _ => format!("elicitation-field-{}", f.name),
    }
}

/// Keeps what a number field (`type="number"`) accepts: digits, a sign, a point, an exponent.
pub fn number_chars(raw: &str) -> Option<String> {
    let kept: String = raw.chars().filter(|ch| ch.is_ascii_digit() || matches!(ch, '.' | '-' | '+' | 'e' | 'E')).collect();
    (kept != raw).then_some(kept)
}

/// ArrowUp / ArrowDown on a number field, as the browser steps React's `<input type="number">`:
/// React passes `step={1}` for an integer and no `step` for a number (the default, also 1), and no
/// `min`/`max`, so the step base is 0 and nothing clamps. A value on the grid moves one step; a
/// value off it (`2.5`) snaps to the nearest grid value in the arrow's direction (Down 2, Up 3).
/// An empty field, or text that is not a number yet (`-`, `1e`), steps from 0, as the browser
/// treats an unconvertible value as zero.
pub fn number_step(raw: &str, up: bool) -> Option<String> {
    let n = raw.trim().parse::<f64>().ok().filter(|n| n.is_finite()).unwrap_or(0.0);
    let next = match (n.fract() == 0.0, up) {
        (true, true) => n + 1.0,
        (true, false) => n - 1.0,
        (false, true) => n.ceil(),
        (false, false) => n.floor(),
    };
    Some(if next.fract() == 0.0 && next.abs() < 9.0e15 { format!("{}", next as i64) } else { format!("{next}") })
}

/// `submit('accept')`'s checks: the content to send, or the field that stops it and why. A
/// phone sends an untouched required yes/no as `false` (its switch shows Off).
pub fn validate(fields: &[Field], form: &Form, phone: bool) -> Result<Map<String, Value>, (String, String)> {
    let mut content = Map::new();
    for f in fields {
        let label = f.label();
        let fail = |message: String| Err((f.name.clone(), message));
        match f.kind.as_str() {
            "boolean" => match form.flags.get(&f.name) {
                Some(&v) => {
                    content.insert(f.name.clone(), json!(v));
                }
                None if f.required && phone => {
                    content.insert(f.name.clone(), json!(false));
                }
                None if f.required => return fail(format!("{label} is required.")),
                None => {}
            },
            "number" | "integer" => {
                let raw = form.texts.get(&f.name).map_or("", |e| e.text.as_str());
                if raw.is_empty() {
                    if f.required {
                        return fail(format!("{label} is required."));
                    }
                    continue;
                }
                // `Number(raw)`: blank-padded decimals, no trailing garbage.
                let number = raw.trim().parse::<f64>().ok().filter(|n| n.is_finite());
                match number {
                    Some(n) if f.kind == "number" || n.fract() == 0.0 => {
                        content.insert(f.name.clone(), if n.fract() == 0.0 && n.abs() < 9.0e15 { json!(n as i64) } else { json!(n) });
                    }
                    _ if f.kind == "integer" => return fail(format!("{label} must be a whole number.")),
                    _ => return fail(format!("{label} must be a finite number.")),
                }
            }
            "multi-enum" => {
                let list = form.picks.get(&f.name).cloned().unwrap_or_default();
                if list.is_empty() {
                    if f.required {
                        return fail(format!("{label} is required."));
                    }
                    continue;
                }
                content.insert(f.name.clone(), json!(list));
            }
            "enum" => {
                let pick = form.picks.get(&f.name).and_then(|p| p.first()).cloned().unwrap_or_default();
                if pick.is_empty() {
                    if f.required {
                        return fail(format!("{label} is required."));
                    }
                    continue;
                }
                content.insert(f.name.clone(), json!(pick));
            }
            _ => {
                let words = form.texts.get(&f.name).map_or("", |e| e.text.as_str());
                if words.is_empty() {
                    if f.required {
                        return fail(format!("{label} is required."));
                    }
                    continue;
                }
                content.insert(f.name.clone(), json!(words));
            }
        }
    }
    Ok(content)
}

/// How the card answers beyond the model: a toast for a refused Submit, the link opener.
pub struct Hooks<S> {
    pub toast: fn(&mut S, &str),
    /// Asks the user before the agent's link opens (`requestExternalLinkOpen`): the URL comes
    /// from an untrusted MCP server.
    pub request_link: fn(&mut S, &str),
    pub form: for<'a> fn(&'a mut S, &str) -> &'a mut Form,
}

impl<S> Clone for Hooks<S> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<S> Copy for Hooks<S> {}

/// One option of a pick field, or a yes/no: a check box, its label and what it means.
struct CheckRow<'a> {
    key: String,
    label: String,
    description: Option<&'a str>,
    on: bool,
    phone: bool,
}

/// The picked row of a list takes the picked fill; a lone yes/no (`boxed` off) is only its check.
fn check_row<S: 'static>(t: &Tokens, o: CheckRow, boxed: bool, press: impl Fn(&mut S) + 'static) -> El {
    let CheckRow { key, label, description, on, phone } = o;
    let c = &t.colors;
    let body = if phone { TEXT_TOUCH } else { TEXT_SM };
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .child(text(label.clone()).font(body).color(c.foreground).wrap_anywhere())
        .children(description.map(|d| text(d.to_owned()).font(small(phone)).color(if on { c.foreground } else { c.muted_foreground }).wrap_anywhere()));
    let mark = row().h(if phone { 24.0 } else { 20.0 }).items_center().child(check(t, on));
    let r = row()
        .key(key)
        .role("checkbox")
        .label(label)
        .checked(on)
        .w_full()
        .gap(10.0)
        .items_start()
        .radius(8.0)
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .child(mark)
        .child(words)
        .on_press(press);
    let r = if phone { r.min_h(44.0).py(10.0) } else { r.py(if boxed { 8.0 } else { 4.0 }) };
    match (boxed, on) {
        (false, _) => r,
        (true, true) => r.px(10.0).fill(c.foreground.alpha(MENU_PICKED)),
        (true, false) => r.px(10.0).hover(c.foreground.alpha(GHOST_HOVER)).press(c.foreground.alpha(GHOST_PRESS)),
    }
}

/// The prompt for `p`, with what the reader entered in `form`. An open select's list goes in
/// `layer`.
#[allow(clippy::too_many_arguments)]
pub fn prompt<S: 'static>(t: &'static Tokens, p: &PendingElicitation, form: &Form, phone: bool, lenses: Lenses<S>, hooks: Hooks<S>, layer: &mut Vec<El>, asker: Option<&str>) -> El {
    let c = &t.colors;
    let id = p.request_id.clone();
    let mode = p.mode.as_str().unwrap_or("form").to_owned();
    let message = p.message.as_str().unwrap_or_default().to_owned();
    let fields = fields(p);
    if mode == "form"
        && let Some(field) = plan_review::reserved(&fields)
    {
        return plan_review::card(t, &id, &message, field, form, phone, lenses, hooks);
    }
    if mode == "form"
        && let Some(shape) = question_shape(&fields)
    {
        // The wire message often repeats a question's description (Devin sends the first
        // question as the message): no duplicate line then.
        let note = fields.iter().all(|f| f.description.as_deref() != Some(message.as_str())).then(|| message.clone()).filter(|m| !m.is_empty());
        let note = super::opencode_asks::note(&fields, note);
        // OpenCode's forms say per question whether typing is allowed.
        let other = p.allow_other == Some(true) && !super::opencode_asks::shaped(&fields);
        return stepper(t, &id, shape, note, other, form, phone, lenses, hooks, asker);
    }
    let caption = |words: String| text(words).font(small(phone)).color(c.muted_foreground).wrap();
    let head = col()
        .w_full()
        .gap(4.0)
        .px(INSET)
        .pt(14.0)
        .pb(10.0)
        .child(caption(asker.map_or_else(|| "Request from the agent".to_owned(), |name| format!("{name} asks"))))
        .child(text(message.clone()).font(TEXT_BASE_MEDIUM).color(c.foreground).wrap());
    let mut body = col().w_full().px(INSET).pb(14.0).gap(14.0);
    if mode == "url"
        && let Some(url) = p.url.clone()
    {
        let open = answer(t, "Open link", Weight::Secondary, phone).icon(&i::EXTERNAL_LINK).build(t);
        body = body.child(row().child(open.key(format!("elicitation-open-{id}")).on_press(move |s: &mut S| (hooks.request_link)(s, &url))));
    }
    if mode == "form" {
        for f in &fields {
            let caption = {
                let label = text(f.label().to_owned()).font(if phone { TEXT_TOUCH } else { TEXT_SM }).color(c.foreground).wrap();
                col().w_full().child(label).children(f.description.clone().map(caption))
            };
            let (rid, name) = (id.clone(), f.name.clone());
            let control = match f.kind.as_str() {
                "boolean" => {
                    let on = form.flags.get(&f.name).copied().unwrap_or(false);
                    check_row(t, CheckRow { key: format!("elicitation-field-{name}"), label: "Yes".into(), description: None, on, phone }, false, move |s: &mut S| {
                        let form = (hooks.form)(s, &rid);
                        form.flags.insert(name.clone(), !on);
                        form.error = None;
                    })
                }
                "enum" => {
                    // "Select" is the empty trigger's placeholder, never a row to check. An
                    // optional field leads its list with "None", so it can go back to empty.
                    let values: Vec<String> = f.options.iter().map(|(v, _, _)| v.clone()).collect();
                    let lead = usize::from(!f.required);
                    let labels: Vec<String> = (!f.required)
                        .then(|| "None".to_owned())
                        .into_iter()
                        .chain(f.options.iter().map(|(_, l, d)| match d {
                            Some(d) => format!("{l} \u{2014} {d}"),
                            None => l.clone(),
                        }))
                        .collect();
                    let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
                    let at = form.picks.get(&f.name).and_then(|p| p.first()).and_then(|v| values.iter().position(|x| x == v)).map(|n| n + lead);
                    let at = at.or((lead == 1).then_some(0));
                    let (oid, oname, pid, pname, cid) = (rid.clone(), name.clone(), rid.clone(), name.clone(), rid.clone());
                    Select::new(format!("elicitation-field-{name}"), &refs)
                        .value(at)
                        .placeholder("Select")
                        .label(f.label().to_owned())
                        .touch(phone)
                        .wrap_options(true)
                        .open(form.select_open.as_deref() == Some(f.name.as_str()))
                        .on_open(move |s: &mut S| (hooks.form)(s, &oid).select_open = Some(oname.clone()))
                        .on_pick(move |s: &mut S, n: usize| {
                            let value = n.checked_sub(lead).and_then(|n| values.get(n)).cloned();
                            (hooks.form)(s, &pid).select(&pname, value.as_deref());
                        })
                        .on_close(move |s: &mut S| (hooks.form)(s, &cid).select_open = None)
                        .build(t, layer)
                        // `w-full`, as the web client's select.
                        .w_full()
                }
                "multi-enum" => {
                    let picked = form.picks.get(&f.name).cloned().unwrap_or_default();
                    col().w_full().gap(6.0).role("group").label(f.label().to_owned()).children(f.options.iter().enumerate().map(|(n, (value, label, description))| {
                        let (rid, name, value) = (rid.clone(), name.clone(), value.clone());
                        let on = picked.contains(&value);
                        check_row(t, CheckRow { key: format!("elicitation-field-{name}-{n}"), label: label.clone(), description: description.as_deref(), on, phone }, true, move |s: &mut S| {
                            (hooks.form)(s, &rid).pick(&name, &value, true)
                        })
                    }))
                }
                _ => {
                    let empty = TextEdit::new("");
                    let edit = form.texts.get(&f.name).unwrap_or(&empty);
                    let invalid = phone && form.error.as_ref().is_some_and(|(e, _)| e == &f.name);
                    let input = Input::new(edit)
                        .coarse(phone)
                        .invalid(invalid)
                        .label(f.label().to_owned())
                        .build(t)
                        .key(format!("elicitation-field-{name}"));
                    if matches!(f.kind.as_str(), "number" | "integer") {
                        number_input(input, &rid, &name, hooks)
                    } else {
                        input.on_edit_menu(move |s: &mut S| (hooks.form)(s, &rid).text(&name))
                    }
                }
            };
            let mut block = col().w_full().gap(6.0).child(caption).child(control);
            if let Some((_, why)) = form.error.as_ref().filter(|(e, _)| phone && e == &f.name) {
                block = block.child(text(why.clone()).key(format!("elicitation-error-{}", f.name)).font(small(phone)).color(c.destructive).role("alert"));
            }
            body = body.child(block);
        }
    }
    let respond = |action: &'static str| {
        let (id, fields) = (id.clone(), fields.clone());
        let form_mode = mode == "form";
        move |s: &mut S, tx: &mut Tx| {
            let content = if action == "accept" && form_mode {
                let checked = validate(&fields, (hooks.form)(s, &id), phone);
                match checked {
                    Ok(content) => Some(Value::Object(content)),
                    // `fail`: the toast, and on a phone the inline message and focus on the field.
                    Err((field, why)) => {
                        (hooks.toast)(s, &why);
                        if phone {
                            if let Some(f) = fields.iter().find(|f| f.name == field) {
                                tx.focus(focus_key(f), true);
                            }
                            (hooks.form)(s, &id).error = Some((field, why));
                        }
                        return;
                    }
                }
            } else if action == "accept" {
                Some(Value::Object(Map::new()))
            } else {
                None
            };
            (lenses.step)(s, Event::RespondElicitation(id.clone(), action.to_owned(), content));
        }
    };
    let button = |label: &str, action: &'static str, weight: Weight| answer(t, label, weight, phone).build(t).key(format!("elicitation-{action}-{id}")).on_press(respond(action));
    // Three answers, three weights: Cancel (dismiss, the agent may ask again) is quiet on its own
    // at the start, its words on the card's text edge; Decline (a refusal) stands beside the
    // primary answer.
    let send = button(if mode == "url" { "Done" } else { submit_words(asker) }, "accept", Weight::Primary);
    let foot = if super::opencode_asks::stops(&fields) {
        footer(t, phone, Vec::new(), vec![button(super::opencode_asks::DISMISS, "cancel", Weight::Refuse), send])
    } else {
        let cancel = button("Cancel", "cancel", Weight::Quiet).ml(if phone { -16.0 } else { -12.0 });
        footer(t, phone, vec![cancel], vec![button("Decline", "decline", Weight::Refuse), send])
    };
    let card = col().key(format!("elicitation-{}", p.request_id)).role("dialog").label(message).w_full().child(head).child(body).child(foot);
    panel(t, card)
}

/// A number field (`type="number"`, `step` 1): it keeps only what a number can hold, and
/// ArrowUp / ArrowDown step its value.
fn number_input<S: 'static>(input: El, rid: &str, name: &str, hooks: Hooks<S>) -> El {
    let (edit_id, edit_name) = (rid.to_owned(), name.to_owned());
    let (change_id, change_name) = (rid.to_owned(), name.to_owned());
    let (key_id, key_name) = (rid.to_owned(), name.to_owned());
    input
        .role("spinbutton")
        .on_edit_menu(move |s: &mut S| (hooks.form)(s, &edit_id).text(&edit_name))
        .on_input_change(move |s: &mut S, _tx: &mut Tx| {
            let edit = (hooks.form)(s, &change_id).text(&change_name);
            if let Some(kept) = number_chars(&edit.text) {
                edit.replace_text(kept);
            }
        })
        .on_input_key(move |s: &mut S, key: &KeyEvent, _tx: &mut Tx| {
            let up = match key.key {
                Key::Up => true,
                Key::Down => false,
                _ => return false,
            };
            let form = (hooks.form)(s, &key_id);
            let edit = form.text(&key_name);
            if let Some(next) = number_step(&edit.text, up) {
                edit.replace_text(next);
                form.error = None;
            }
            true
        })
}
