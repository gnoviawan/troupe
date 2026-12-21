//! `ElicitationQuestions` (GH-935) on `QuestionStepper`'s chrome: a form whose fields are all
//! titled `enum` / `multi-enum` questions, each optionally followed by its `<name>_custom`
//! free-text field, is an agent's question batch. It shows one question at a time with the step
//! track and `‹ i / N ›` pager, numbered rows, an Other row, Skip, and Next / Submit. A single
//! pick moves on to the next question; Skip leaves the question unanswered.

use crate::overlay::FieldMenu as _;
use std::collections::BTreeMap;

use model::acp::Event;
use rune::{El, Key, KeyEvent, Tx, col, el, icon, row, text};
use serde_json::{Map, Value, json};
use theme::Tokens;
use theme::icons as i;

use super::Lenses;
use super::approvals::{minimized_bar, option_label, resume_button, row_key, window_button};
use super::elicitation::{Field, Form, Hooks};
use crate::paint::shadows;
use crate::type_::{MICRO, mono, sans};
use crate::{Button, ButtonSize, ButtonVariant, kbd};

const CUSTOM_SUFFIX: &str = "_custom";

/// `QuestionShape`: the question fields in the agent's order, and each question's free-text
/// companion field by question name.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub questions: Vec<Field>,
    pub custom_for: BTreeMap<String, String>,
}

fn is_titled_question(f: &Field) -> bool {
    matches!(f.kind.as_str(), "enum" | "multi-enum") && f.title.as_deref().is_some_and(|t| !t.trim().is_empty())
}

/// `questionShape`: the form split into questions and their optional `<question>_custom` string
/// fields, or `None` when any other field is present (the generic form draws it).
pub fn question_shape(fields: &[Field]) -> Option<Shape> {
    let names: Vec<&str> = fields.iter().filter(|f| is_titled_question(f)).map(|f| f.name.as_str()).collect();
    let mut shape = Shape { questions: Vec::new(), custom_for: BTreeMap::new() };
    for f in fields {
        if is_titled_question(f) {
            shape.questions.push(f.clone());
            continue;
        }
        let owner = f.name.strip_suffix(CUSTOM_SUFFIX).filter(|o| !o.is_empty());
        match owner {
            Some(owner) if f.kind == "string" && !f.required && names.contains(&owner) => {
                shape.custom_for.insert(owner.to_owned(), f.name.clone());
            }
            _ => return None,
        }
    }
    (!shape.questions.is_empty()).then_some(shape)
}

/// `QuestionStepState`: a step on the progress track.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Answered,
    Skipped,
    Pending,
}

impl Form {
    /// The trimmed Other text of question `name`, `""` when unused.
    pub fn other_of(&self, name: &str) -> &str {
        self.texts.get(name).map_or("", |e| e.text.trim())
    }

    fn picks_of(&self, name: &str) -> &[String] {
        self.picks.get(name).map_or(&[], Vec::as_slice)
    }

    pub fn has_answer(&self, q: &Field) -> bool {
        !self.other_of(&q.name).is_empty() || !self.picks_of(&q.name).is_empty()
    }

    /// `selectOption`: a multi-choice question toggles; a single one picks, or clears when the
    /// pick is pressed again. A new single pick drops the Other text and moves to the next step.
    pub fn question_pick(&mut self, q: &Field, value: &str, total: usize) {
        if q.kind == "multi-enum" {
            self.pick(&q.name, value, true);
            return;
        }
        if self.picks_of(&q.name).first().is_some_and(|v| v == value) {
            self.picks.remove(&q.name);
            return;
        }
        self.picks.insert(q.name.clone(), vec![value.to_owned()]);
        if let Some(edit) = self.texts.get_mut(&q.name) {
            edit.clear();
        }
        if self.step + 1 < total {
            self.step += 1;
        }
    }

    /// `changeOther`: Other text that isn't blank replaces a single-choice pick.
    pub fn question_other_changed(&mut self, q: &Field) {
        if q.kind == "enum" && !self.other_of(&q.name).is_empty() {
            self.picks.remove(&q.name);
        }
    }

    /// `skip`: marks the step skipped. On the last step returns the answers to send (without this
    /// question); otherwise clears its answer and moves on.
    pub fn question_skip(&mut self, shape: &Shape) -> Option<Map<String, Value>> {
        let total = shape.questions.len();
        let q = shape.questions.get(self.step.min(total.saturating_sub(1)))?;
        self.skipped.insert(q.name.clone());
        if self.step + 1 >= total {
            return Some(answers(shape, self, Some(&q.name)));
        }
        self.picks.remove(&q.name);
        if let Some(edit) = self.texts.get_mut(&q.name) {
            edit.clear();
        }
        self.step += 1;
        None
    }

    /// `primary`: Next, or on the last step the answers to send. Nothing until the step has an
    /// answer (Skip is the way past it).
    pub fn question_primary(&mut self, shape: &Shape) -> Option<Map<String, Value>> {
        let total = shape.questions.len();
        let q = shape.questions.get(self.step.min(total.saturating_sub(1)))?;
        if !self.has_answer(q) {
            return None;
        }
        if self.step + 1 >= total {
            return Some(answers(shape, self, None));
        }
        self.step += 1;
        None
    }
}

/// `buildAnswers`: only answered questions, by field name. A question with a `_custom` companion
/// sends its pick and its text apart; otherwise Other text is the single answer, or joins a
/// multi-choice list.
pub fn answers(shape: &Shape, form: &Form, skip: Option<&str>) -> Map<String, Value> {
    let mut out = Map::new();
    for q in &shape.questions {
        if skip == Some(q.name.as_str()) {
            continue;
        }
        let other = form.other_of(&q.name);
        let picks = form.picks_of(&q.name);
        let multi = q.kind == "multi-enum";
        if let Some(custom) = shape.custom_for.get(&q.name) {
            if !other.is_empty() {
                out.insert(custom.clone(), json!(other));
            }
            if multi && !picks.is_empty() {
                out.insert(q.name.clone(), json!(picks));
            } else if let Some(p) = picks.first().filter(|_| !multi) {
                out.insert(q.name.clone(), json!(p));
            }
            continue;
        }
        if multi {
            let mut values = picks.to_vec();
            if !other.is_empty() && !values.iter().any(|v| v == other) {
                values.push(other.to_owned());
            }
            if !values.is_empty() {
                out.insert(q.name.clone(), json!(values));
            }
        } else if !other.is_empty() {
            out.insert(q.name.clone(), json!(other));
        } else if let Some(p) = picks.first() {
            out.insert(q.name.clone(), json!(p));
        }
    }
    out
}

pub fn steps(shape: &Shape, form: &Form) -> Vec<Step> {
    shape
        .questions
        .iter()
        .map(|q| if form.has_answer(q) { Step::Answered } else if form.skipped.contains(&q.name) { Step::Skipped } else { Step::Pending })
        .collect()
}

/// `submitLabel`: "Submit N answers" once a batch of two or more has answers.
pub fn submit_label(steps: &[Step]) -> String {
    let answered = steps.iter().filter(|s| **s == Step::Answered).count();
    if steps.len() < 2 || answered == 0 {
        return "Submit".into();
    }
    format!("Submit {answered} {}", if answered == 1 { "answer" } else { "answers" })
}

/// Whether question `q` takes Other text: the request allows it, or the agent sent a companion.
fn allows_other(shape: &Shape, allow_other: bool, q: &Field) -> bool {
    allow_other || shape.custom_for.contains_key(&q.name)
}

/// A question card takes focus as it first appears, on its first row (`first`), so the key
/// hints its footer shows (arrows, digits, Escape) work at once. Its composer just left, and
/// Rune handed that focus to a neighbour in the chat's pane, so it takes focus when nothing has
/// it or it is inside the chat ([`Lenses::chat_scope`] of `session`), never from the rail, a
/// side panel or another pane (a terminal, a field the user types in). Once per mount, not
/// per frame, and not when focus is already in the card (`card_key`): Resume remounts it and
/// hands focus to Minimize itself.
pub(super) fn focus_on_appear<S: 'static>(card: El, card_key: String, session: impl Fn(&S) -> Option<String> + 'static, first: String, lenses: Lenses<S>) -> El {
    card.on_mount(move |s: &mut S, tx: &mut Tx| {
        if tx.focus_within(&card_key) {
            return;
        }
        let scope = session(s).and_then(|session| (lenses.chat_scope)(s, &session));
        let inside = tx.focused().is_none() || scope.is_some_and(|scope| tx.focus_within(&scope));
        if !inside {
            log::debug!("[chat] question card leaves focus on {:?}", tx.focused());
            return;
        }
        tx.focus(first.clone(), false);
    })
}

pub(super) fn option_key(name: &str, n: usize) -> String {
    format!("elicitation-option-{name}-{n}")
}

pub(super) fn other_key(name: &str) -> String {
    format!("elicitation-other-{name}")
}

/// The keys `QuestionStepper` reads while focus is inside it: Escape cancels; Enter runs Next /
/// Submit (a focused button keeps its own Enter); Up / Down move between rows (from Other only Up
/// leaves); outside Other, Left / Right page, 1-9 pick and the digit after the last option
/// focuses Other.
fn on_key<S: 'static>(s: &mut S, key: &KeyEvent, tx: &mut Tx, cx: &Ctx<S>) -> bool {
    if key.mods != rune::Mods::default() {
        return false;
    }
    if matches!(key.key, Key::Escape) {
        log::info!("[chat] elicitation cancelled");
        (cx.lenses.step)(s, Event::RespondElicitation(cx.id.clone(), "cancel".into(), None));
        return true;
    }
    if (cx.hooks.form)(s, &cx.id).minimized {
        return false;
    }
    let total = cx.shape.questions.len();
    let step = (cx.hooks.form)(s, &cx.id).step.min(total.saturating_sub(1));
    let Some(q) = cx.shape.questions.get(step) else { return false };
    let other = allows_other(&cx.shape, cx.allow_other, q);
    let focused = tx.focused().unwrap_or_default().to_owned();
    let in_field = focused == other_key(&q.name);
    let mut rows: Vec<String> = (0..q.options.len()).map(|n| option_key(&q.name, n)).collect();
    if other {
        rows.push(other_key(&q.name));
    }
    match &key.key {
        Key::Enter => {
            if focused.starts_with("elicitation-option-") || focused.starts_with("elicitation-q-") {
                return false;
            }
            cx.primary(s);
        }
        Key::Up | Key::Down => {
            let down = matches!(key.key, Key::Down);
            if (in_field && down) || rows.is_empty() {
                return false;
            }
            let at = rows.iter().position(|r| *r == focused);
            let next = match at {
                None if down => 0,
                None => rows.len() - 1,
                Some(at) if down => (at + 1).min(rows.len() - 1),
                Some(at) => at.saturating_sub(1),
            };
            tx.focus(rows[next].clone(), true);
        }
        _ if in_field => return false,
        Key::Right if step + 1 < total => (cx.hooks.form)(s, &cx.id).step = step + 1,
        Key::Left if step > 0 => (cx.hooks.form)(s, &cx.id).step = step - 1,
        Key::Text(digit) => {
            let Some(n) = digit.parse::<usize>().ok().filter(|n| (1..=9).contains(n)) else { return false };
            if let Some((value, _, _)) = q.options.get(n - 1) {
                (cx.hooks.form)(s, &cx.id).question_pick(q, value, total);
            } else if other && n == q.options.len() + 1 {
                tx.focus(other_key(&q.name), true);
            } else {
                return false;
            }
        }
        _ => return false,
    }
    true
}

/// What the stepper's handlers share.
struct Ctx<S> {
    id: String,
    shape: Shape,
    allow_other: bool,
    lenses: Lenses<S>,
    hooks: Hooks<S>,
}

impl<S> Clone for Ctx<S> {
    fn clone(&self) -> Self {
        Ctx { id: self.id.clone(), shape: self.shape.clone(), allow_other: self.allow_other, lenses: self.lenses, hooks: self.hooks }
    }
}

impl<S: 'static> Ctx<S> {
    fn send(&self, s: &mut S, content: Map<String, Value>) {
        log::info!("[chat] elicitation answered ({} answers)", content.len());
        (self.lenses.step)(s, Event::RespondElicitation(self.id.clone(), "accept".into(), Some(Value::Object(content))));
    }
    fn primary(&self, s: &mut S) {
        if let Some(content) = (self.hooks.form)(s, &self.id).question_primary(&self.shape) {
            self.send(s, content);
        }
    }
    fn skip(&self, s: &mut S) {
        if let Some(content) = (self.hooks.form)(s, &self.id).question_skip(&self.shape) {
            self.send(s, content);
        }
    }
}

fn ghost_icon(t: &Tokens, glyph: &'static rune::Icon, label: &str, key: String, phone: bool, disabled: bool) -> El {
    // On a phone the 44 pt square itself (`pointer-coarse:size-11`), not a 24 px drawing in a box.
    Button::icon_only(glyph, label, if phone { ButtonSize::Touch } else { ButtonSize::IconXs }).variant(ButtonVariant::Ghost).ink(t.colors.muted_foreground).disabled(disabled).build(t).key(key)
}

/// The question batch of request `id`, at the step `form` holds.
#[allow(clippy::too_many_arguments)]
pub fn stepper<S: 'static>(t: &'static Tokens, id: &str, shape: Shape, note: Option<String>, allow_other: bool, form: &Form, phone: bool, lenses: Lenses<S>, hooks: Hooks<S>) -> El {
    let c = &t.colors;
    let total = shape.questions.len();
    let index = form.step.min(total - 1);
    let q = shape.questions[index].clone();
    let multi = q.kind == "multi-enum";
    let title = q.label().to_owned();
    let heading = q.description.clone().filter(|d| !d.trim().is_empty()).unwrap_or_else(|| title.clone());
    let other_ok = allows_other(&shape, allow_other, &q);
    let typed = other_ok && !form.other_of(&q.name).is_empty();
    let picked = form.picks_of(&q.name).to_vec();
    let track = steps(&shape, form);
    let cx = Ctx { id: id.to_owned(), shape, allow_other, lenses, hooks };

    let track_el = |w_now: f32| {
        row().gap(3.0).items_center().a11y_hidden().children(track.iter().enumerate().map(|(n, state)| {
            let (w, ink) = match state {
                _ if n == index => (w_now, c.primary),
                Step::Answered => (14.0, c.muted_foreground),
                Step::Skipped => (14.0, c.muted_foreground.alpha(0.2)),
                Step::Pending => (14.0, c.border),
            };
            el().w(w).h(3.0).radius(9999.0).fill(ink)
        }))
    };
    let title_el = || {
        row()
            .gap(8.0)
            .items_center()
            .child(icon(&i::MESSAGE_QUESTION, 14.0).color(c.muted_foreground))
            .child(text(if total > 1 { "Agent questions" } else { "Agent question" }).font(sans(12.0, 500.0, 16.0)).color(c.muted_foreground))
    };
    if form.minimized {
        let (h, rid) = (cx.hooks, cx.id.clone());
        let resume = resume_button(t, "elicitation-q-resume".into(), phone).on_press(move |s: &mut S, tx: &mut Tx| {
            log::info!("[chat] elicitation questions restored");
            (h.form)(s, &rid).minimized = false;
            tx.focus("elicitation-q-minimize".to_owned(), true);
        });
        let progress = (total > 1).then(|| track_el(22.0));
        let count = (total > 1).then(|| format!("{} / {total}", index + 1));
        let keys = cx.clone();
        let card = col()
            .key(format!("elicitation-{id}"))
            .role("dialog")
            .label(heading.clone())
            .w_full()
            .on_key(move |s: &mut S, key: &KeyEvent, tx: &mut Tx| on_key(s, key, tx, &keys))
            .child(minimized_bar(t, title_el(), progress, &heading, count, resume, phone));
        return shadows(card.radius(16.0).border(1.0, c.border.alpha(0.6)).fill(c.card), &t.shadows.prompt_panel_shadow);
    }
    let mut header = row()
        .w_full()
        .gap(10.0)
        .pl(16.0)
        .pr(8.0)
        .pt(10.0)
        .pb(8.0)
        .items_center()
        .border_sides([0.0, 0.0, 1.0, 0.0], c.border.alpha(0.5))
        .child(title_el());
    if total > 1 {
        header = header.child(track_el(22.0));
    }
    header = header.child(el().grow(1.0));
    if total > 1 {
        let go = |to: usize, glyph, label: &str, key: &str, off: bool| {
            let h = cx.hooks;
            let rid = cx.id.clone();
            ghost_icon(t, glyph, label, format!("elicitation-q-{key}"), phone, off).on_press(move |s: &mut S| (h.form)(s, &rid).step = to)
        };
        header = header.child(
            row()
                .gap(2.0)
                .items_center()
                .child(go(index.saturating_sub(1), &i::CHEVRON_LEFT, "Previous question", "prev", index == 0))
                .child(
                    row()
                        .min_w(36.0)
                        .justify_center()
                        .label(format!("Question {} of {total}", index + 1))
                        .child(text(format!("{} / {total}", index + 1)).font(mono(MICRO, 400.0, 16.0)).color(c.muted_foreground)),
                )
                .child(go((index + 1).min(total - 1), &i::CHEVRON_RIGHT, "Next question", "next", index + 1 >= total)),
        );
    }
    let cancel = {
        let cx = cx.clone();
        ghost_icon(t, &i::X, "Cancel", "elicitation-q-cancel".into(), phone, false).on_press(move |s: &mut S| {
            (cx.lenses.step)(s, Event::RespondElicitation(cx.id.clone(), "cancel".into(), None));
        })
    };
    let minimize = {
        let (h, rid) = (cx.hooks, cx.id.clone());
        window_button(t, &i::MINUS, "Minimize questions", "elicitation-q-minimize".into(), phone).on_press(move |s: &mut S, tx: &mut Tx| {
            log::info!("[chat] elicitation questions minimised");
            (h.form)(s, &rid).minimized = true;
            tx.focus("elicitation-q-resume".to_owned(), true);
        })
    };
    header = header.child(el().w(1.0).h(14.0).mx(4.0).fill(c.border)).child(minimize).child(cancel);

    let mut prompt = col().w_full().gap(6.0).px(if phone { 16.0 } else { 20.0 }).pt(if phone { 12.0 } else { 14.0 }).pb(6.0);
    if title != heading {
        prompt = prompt.child(text(title.clone()).font(sans(12.0, 500.0, 16.0)).color(c.muted_foreground).wrap().a11y_hidden());
    }
    prompt = prompt.child(text(heading.clone()).key("elicitation-q-heading").font(sans(16.0, 600.0, 22.0)).color(c.foreground).wrap());
    if let Some(note) = note {
        prompt = prompt.child(text(note).font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground).wrap());
    }
    if multi {
        prompt = prompt.child(text("Select all that apply.").font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground));
    }

    let mut rows: Vec<El> = q
        .options
        .iter()
        .enumerate()
        .map(|(n, (value, label, description))| {
            let on = picked.contains(value);
            let (words, recommended) = option_label(label);
            let ink = if !multi && typed && !on { c.muted_foreground } else { c.foreground };
            let mut line = row().min_h(20.0).gap(8.0).items_center().child(text(words.to_owned()).font(sans(14.0, 500.0, 20.0)).color(ink).wrap());
            if recommended {
                line = line.child(
                    row()
                        .h(18.0)
                        .px(6.0)
                        .gap(4.0)
                        .items_center()
                        .radius(9999.0)
                        .fill(c.primary.alpha(0.12))
                        .child(icon(&i::SPARKLES, 10.0).color(c.primary))
                        .child(text("Recommended").font(sans(MICRO, 500.0, 16.0)).color(c.primary)),
                );
            }
            let mut body = col().grow(1.0).min_w(0.0).child(line);
            if let Some(d) = description {
                body = body.child(text(d.clone()).font(sans(12.0, 400.0, 18.0)).color(c.muted_foreground).wrap().mt(2.0));
            }
            let mark = row().size(16.0, 16.0).center().radius(if multi { 5.0 } else { 8.0 }).border(1.5, if on { c.primary_fill } else { c.foreground.alpha(0.15) });
            let mark = if on { mark.fill(c.primary_fill).child(icon(&i::CHECK, 10.0).color(c.primary_foreground)) } else { mark };
            let (h, rid, field, value) = (cx.hooks, cx.id.clone(), q.clone(), value.clone());
            let r = row()
                .key(option_key(&q.name, n))
                .role("button")
                .label(label.clone())
                .checked(on)
                .w_full()
                .min_h(if phone { 44.0 } else { 36.0 })
                .gap(12.0)
                .py(8.0)
                .pl(10.0)
                .pr(12.0)
                .items_start()
                .radius(8.0)
                .focusable(true)
                .child(row().h(20.0).items_center().child(row_key(t, n + 1, on)))
                .child(body)
                .child(row().h(20.0).items_center().child(mark))
                .on_press(move |s: &mut S| (h.form)(s, &rid).question_pick(&field, &value, total));
            if on { r.fill(c.primary.alpha(0.07)).border(1.0, c.primary.alpha(0.3)) } else { r.hover(c.foreground.alpha(crate::base::button::GHOST_HOVER)).press(c.foreground.alpha(crate::base::button::GHOST_PRESS)) }
        })
        .collect();
    if other_ok {
        let empty = rune::TextEdit::new("");
        let edit = form.texts.get(&q.name).unwrap_or(&empty);
        let (h, rid, name) = (cx.hooks, cx.id.clone(), q.name.clone());
        let (rid2, field) = (cx.id.clone(), q.clone());
        let submit = cx.clone();
        let last_option = q.options.len().checked_sub(1).map(|n| option_key(&q.name, n));
        let input = rune::text_input(edit, sans(if phone { 16.0 } else { 14.0 }, 400.0, 20.0))
            .key(other_key(&q.name))
            .label(format!("Other answer for {title}"))
            .placeholder("Something else? Type your own answer", c.muted_foreground.alpha(0.7))
            .color(c.foreground)
            .single_line()
            .align_y(rune::Align::Center)
            .grow(1.0)
            .min_w(0.0)
            .on_edit_menu(move |s: &mut S| (h.form)(s, &rid).text(&name))
            .on_input_change(move |s: &mut S, _tx: &mut Tx| (h.form)(s, &rid2).question_other_changed(&field))
            .on_submit(move |s: &mut S, _tx: &mut Tx| submit.primary(s))
            // A field keeps its arrows: Up back to the last option is the stepper's (`moveRow`).
            .on_input_key(move |_s: &mut S, key: &KeyEvent, tx: &mut Tx| {
                let Some(last) = last_option.clone().filter(|_| matches!(key.key, Key::Up) && key.mods == rune::Mods::default()) else { return false };
                tx.focus(last, true);
                true
            });
        rows.push(
            row()
                .w_full()
                .min_h(if phone { 44.0 } else { 36.0 })
                .gap(12.0)
                .py(8.0)
                .pl(10.0)
                .pr(12.0)
                .items_center()
                .radius(8.0)
                .child(row_key(t, q.options.len() + 1, false))
                .child(icon(&i::EDIT, 13.0).color(c.muted_foreground.alpha(if typed { 1.0 } else { 0.7 })))
                .child(input),
        );
    }
    let can_answer = !rows.is_empty();
    let body = if can_answer {
        col().w_full().max_h(380.0).scroll(rune::ScrollSpec { stick_bottom: false }).child(prompt).child(col().w_full().gap(2.0).px(8.0).py(6.0).children(rows))
    } else {
        col().w_full().child(prompt).child(text("The agent provided no options.").font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground).px(20.0).pb(12.0))
    };

    let mut footer = row().w_full().gap(8.0).py(10.0).pl(if phone { 12.0 } else { 20.0 }).pr(10.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], c.border);
    if can_answer && !phone {
        let count = q.options.len() + usize::from(other_ok);
        let picks = if count > 1 { format!("1–{count}") } else { "1".to_owned() };
        let hints = [("up+down".to_owned(), "move"), (picks, "pick"), ("esc".to_owned(), "close")]
            .map(|(k, w)| row().gap(6.0).items_center().child(kbd(t, k)).child(text(w).font(sans(MICRO, 400.0, 16.0)).color(c.muted_foreground.alpha(0.7))));
        footer = footer.child(row().gap(14.0).items_center().min_w(0.0).children(hints).a11y_hidden());
    }
    let last = index + 1 == total;
    let skipped = track.iter().filter(|s| **s == Step::Skipped).count();
    let status = if multi && !picked.is_empty() {
        Some(format!("{} selected", picked.len()))
    } else if last && skipped > 0 {
        Some(format!("{skipped} skipped"))
    } else {
        None
    };
    let mut right = row().gap(6.0).items_center();
    if let Some(status) = status {
        right = right.child(text(status).font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground.alpha(0.7)).mr(4.0));
    }
    let skip = {
        let cx = cx.clone();
        Button::new("Skip")
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Xs)
            .ink(c.muted_foreground)
            .build(t)
            .key("elicitation-q-skip")
            .h(if phone { 44.0 } else { 32.0 })
            .radius(9999.0)
            .px(12.0)
            .on_press(move |s: &mut S| cx.skip(s))
    };
    right = right.child(skip);
    if can_answer {
        let answered = !picked.is_empty() || typed;
        let label = if last { submit_label(&track) } else { "Next".to_owned() };
        let cx = cx.clone();
        let primary = Button::new(label)
            .size(ButtonSize::Sm)
            .disabled(!answered)
            .build(t)
            .key("elicitation-q-primary")
            .radius(8.0)
            .h(if phone { 44.0 } else { 32.0 })
            .pr(if phone { 14.0 } else { 6.0 })
            .child(if phone {
                el()
            } else {
                row().size(20.0, 20.0).center().radius(5.0).fill(c.primary_foreground.alpha(0.15)).child(text("↵").font(sans(MICRO, 400.0, 16.0)).color(c.primary_foreground)).a11y_hidden()
            })
            .on_press(move |s: &mut S| cx.primary(s));
        right = right.child(primary);
    }
    footer = footer.child(el().grow(1.0)).child(right);

    let keys = cx.clone();
    // With no options (a text answer only) Skip takes focus: the field would raise a phone's
    // keyboard unasked.
    let first = if q.options.is_empty() { "elicitation-q-skip".to_owned() } else { option_key(&q.name, 0) };
    let card = col()
        .key(format!("elicitation-{id}"))
        .role("dialog")
        .label(heading)
        .w_full()
        .on_key(move |s: &mut S, key: &KeyEvent, tx: &mut Tx| on_key(s, key, tx, &keys))
        .child(header)
        .child(body)
        .child(footer);
    let (acp, request) = (cx.lenses.acp, id.to_owned());
    let session = move |s: &S| acp(s).pending_elicitations.values().find(|e| e.request_id == request).map(|e| e.session_id.clone());
    let card = focus_on_appear(card, format!("elicitation-{id}"), session, first, cx.lenses);
    shadows(card.radius(16.0).border(1.0, c.border.alpha(0.6)).fill(c.card), &t.shadows.prompt_panel_shadow)
}
