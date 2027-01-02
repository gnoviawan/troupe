//! `ElicitationQuestions` (GH-935) on `QuestionStepper`'s chrome: a form whose fields are all
//! titled `enum` / `multi-enum` questions, each optionally followed by its `<name>_custom`
//! free-text field, is an agent's question batch. It shows one question at a time with the step
//! track and `‹ i / N ›` pager, numbered rows, an Other row, Skip, and Next / Submit. A single
//! pick moves on to the next question; Skip leaves the question unanswered.

use crate::ThinBar as _;
use crate::overlay::FieldMenu as _;
use std::collections::BTreeMap;

use model::acp::Event;
use rune::{El, Key, KeyEvent, Tx, col, row, text};
use serde_json::{Map, Value, json};
use theme::Tokens;
use theme::icons as i;

use super::Lenses;
use super::elicitation::{Field, Form, Hooks};
use super::prompt_card::{Weight, answer, panel, small};
use super::question_card::{Choice, Mark, choice, choices, folded, header, no_choices, own_answer, page_button, prompt, resume_button, send, submit_words, window_button};
use crate::base::diff_stat_counts::tabular;
use crate::type_::{TEXT_BASE, TEXT_SM};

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
        if super::opencode_asks::must_answer(q) {
            return None;
        }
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
pub fn submit_label(steps: &[Step], asker: Option<&str>) -> String {
    let answered = steps.iter().filter(|s| **s == Step::Answered).count();
    if steps.len() < 2 || answered == 0 {
        return submit_words(asker).into();
    }
    let verb = if asker.is_some() { "Send" } else { "Submit" };
    format!("{verb} {answered} {}", if answered == 1 { "answer" } else { "answers" })
}

/// Whether question `q` takes Other text: the request allows it, or the agent sent a companion.
fn allows_other(shape: &Shape, allow_other: bool, q: &Field) -> bool {
    // Only an async question (`async_question`) has a text question.
    allow_other || q.kind == "string" || shape.custom_for.contains_key(&q.name)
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
        if super::opencode_asks::stops(&cx.shape.questions) {
            // Cancelling would end the turn, so Escape only folds the card.
            log::info!("[chat] elicitation questions minimised");
            (cx.hooks.form)(s, &cx.id).minimized = true;
            tx.focus("elicitation-q-resume".to_owned(), true);
            return true;
        }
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
    /// The card stands over the composer and the agent does not wait for it.
    beside: bool,
}

impl<S> Clone for Ctx<S> {
    fn clone(&self) -> Self {
        Ctx { id: self.id.clone(), shape: self.shape.clone(), allow_other: self.allow_other, lenses: self.lenses, hooks: self.hooks, beside: self.beside }
    }
}

impl<S: 'static> Ctx<S> {
    fn send(&self, s: &mut S, content: Map<String, Value>) {
        if self.beside && content.is_empty() {
            log::info!("[chat] async question skipped");
            (self.lenses.step)(s, Event::RespondElicitation(self.id.clone(), "decline".into(), None));
            return;
        }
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

/// The question batch of request `id`, at the step `form` holds, from `asker` when a teammate asks.
#[allow(clippy::too_many_arguments)]
pub fn stepper<S: 'static>(t: &'static Tokens, id: &str, shape: Shape, note: Option<String>, allow_other: bool, form: &Form, phone: bool, lenses: Lenses<S>, hooks: Hooks<S>, asker: Option<&str>) -> El {
    stepper_in(t, id, shape, note, allow_other, form, phone, lenses, hooks, asker, false)
}

/// [`stepper`]; `beside` draws it as a card over the composer, which takes no focus as it appears
/// and gives way in a short window.
#[allow(clippy::too_many_arguments)]
pub(super) fn stepper_in<S: 'static>(t: &'static Tokens, id: &str, shape: Shape, note: Option<String>, allow_other: bool, form: &Form, phone: bool, lenses: Lenses<S>, hooks: Hooks<S>, asker: Option<&str>, beside: bool) -> El {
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
    let marks: Vec<Mark> = track
        .iter()
        .enumerate()
        .map(|(n, step)| match step {
            _ if n == index => Mark::Current,
            Step::Answered => Mark::Answered,
            Step::Skipped | Step::Pending => Mark::Open,
        })
        .collect();
    let place = format!("{} / {total}", index + 1);
    let cx = Ctx { id: id.to_owned(), shape, allow_other, lenses, hooks, beside };
    let keys = cx.clone();
    let shell = col()
        .key(format!("elicitation-{id}"))
        .role(if beside { "region" } else { "dialog" })
        .label(heading.clone())
        .w_full()
        .on_key(move |s: &mut S, key: &KeyEvent, tx: &mut Tx| on_key(s, key, tx, &keys));
    let shell = if beside && !form.minimized { shell.shrink().min_h(0.0) } else { shell };
    let close = if beside { "Dismiss question" } else { "Cancel" };
    let dismiss = |cx: &Ctx<S>| {
        let cancel = cx.clone();
        window_button(t, &i::X, close, phone).key("elicitation-q-cancel").on_press(move |s: &mut S| {
            (cancel.lenses.step)(s, Event::RespondElicitation(cancel.id.clone(), "cancel".into(), None));
        })
    };

    if form.minimized {
        let (h, rid) = (cx.hooks, cx.id.clone());
        let resume = resume_button(t, phone).key("elicitation-q-resume").on_press(move |s: &mut S, tx: &mut Tx| {
            log::info!("[chat] elicitation questions restored");
            (h.form)(s, &rid).minimized = false;
            tx.focus("elicitation-q-minimize".to_owned(), true);
        });
        let resume = if beside { row().gap(4.0).items_center().child(resume).child(dismiss(&cx)) } else { resume };
        return panel(t, shell.child(folded(t, asker, &heading, &marks, (total > 1).then_some(place), resume, phone)));
    }

    let mut controls = Vec::new();
    if total > 1 {
        let go = |to: usize, glyph, label: &str, key: &str, off: bool| {
            let (h, rid) = (cx.hooks, cx.id.clone());
            page_button(t, glyph, label, off, phone).key(format!("elicitation-q-{key}")).on_press(move |s: &mut S| (h.form)(s, &rid).step = to)
        };
        let place = text(place).font(tabular(small(phone))).color(c.muted_foreground);
        controls.push(
            row()
                .gap(2.0)
                .items_center()
                .child(go(index.saturating_sub(1), &i::CHEVRON_LEFT, "Previous question", "prev", index == 0))
                .child(row().min_w(32.0).justify_center().label(format!("Question {} of {total}", index + 1)).child(place))
                .child(go((index + 1).min(total - 1), &i::CHEVRON_RIGHT, "Next question", "next", index + 1 >= total)),
        );
    }
    let (h, rid) = (cx.hooks, cx.id.clone());
    controls.push(window_button(t, &i::MINIMIZE2, "Minimize questions", phone).key("elicitation-q-minimize").on_press(move |s: &mut S, tx: &mut Tx| {
        log::info!("[chat] elicitation questions minimised");
        (h.form)(s, &rid).minimized = true;
        tx.focus("elicitation-q-resume".to_owned(), true);
    }));
    let stops = super::opencode_asks::stops(&cx.shape.questions);
    let mut buttons = Vec::new();
    if stops {
        let cancel = cx.clone();
        buttons.push(answer(t, super::opencode_asks::DISMISS, Weight::Refuse, phone).build(t).key("elicitation-q-cancel").on_press(move |s: &mut S| {
            (cancel.lenses.step)(s, Event::RespondElicitation(cancel.id.clone(), "cancel".into(), None));
        }));
    } else {
        controls.push(dismiss(&cx));
    }

    let notes: Vec<&str> = note.as_deref().into_iter().chain(multi.then_some("Select all that apply.")).collect();
    let asked = prompt(t, (title != heading).then_some(title.as_str()), text(heading.clone()).key("elicitation-q-heading"), &notes, phone);
    let mut rows: Vec<El> = q
        .options
        .iter()
        .enumerate()
        .map(|(n, (value, label, description))| {
            let (h, rid, field, value) = (cx.hooks, cx.id.clone(), q.clone(), value.clone());
            let row = Choice { key: option_key(&q.name, n), n: n + 1, label, description: description.as_deref(), picked: picked.contains(&value), multi, phone };
            choice(t, row).on_press(move |s: &mut S| (h.form)(s, &rid).question_pick(&field, &value, total))
        })
        .collect();
    if other_ok {
        let plain = beside && q.options.is_empty();
        let empty = rune::TextEdit::new("");
        let edit = form.texts.get(&q.name).unwrap_or(&empty);
        let (h, rid, name) = (cx.hooks, cx.id.clone(), q.name.clone());
        let (rid2, field) = (cx.id.clone(), q.clone());
        let submit = cx.clone();
        let last_option = q.options.len().checked_sub(1).map(|n| option_key(&q.name, n));
        let input = rune::text_input(edit, if phone { TEXT_BASE } else { TEXT_SM })
            .key(other_key(&q.name))
            .label(if plain { format!("Answer for {title}") } else { format!("Other answer for {title}") })
            .placeholder(if plain { "Type your answer" } else { super::question::other_placeholder(phone) }, c.muted_foreground)
            .color(c.foreground)
            .single_line()
            .align_y(rune::Align::Center)
            .on_edit_menu(move |s: &mut S| (h.form)(s, &rid).text(&name))
            .on_input_change(move |s: &mut S, _tx: &mut Tx| (h.form)(s, &rid2).question_other_changed(&field))
            .on_submit(move |s: &mut S, _tx: &mut Tx| submit.primary(s))
            // A field keeps its arrows: Up back to the last option is the stepper's (`moveRow`).
            .on_input_key(move |_s: &mut S, key: &KeyEvent, tx: &mut Tx| {
                let Some(last) = last_option.clone().filter(|_| matches!(key.key, Key::Up) && key.mods == rune::Mods::default()) else { return false };
                tx.focus(last, true);
                true
            });
        rows.push(own_answer(t, q.options.len() + 1, typed, input, phone));
    }
    let count = rows.len();
    let body = if count > 0 {
        let body = col().w_full().max_h(if beside { 280.0 } else { 380.0 }).scroll(rune::ScrollSpec { stick_bottom: false }).child(asked).child(choices(&heading, multi, rows)).thin_bar(t);
        if beside { body.shrink().min_h(0.0) } else { body }
    } else {
        col().w_full().child(asked).child(no_choices(t, asker, phone))
    };

    let last = index + 1 == total;
    let skipped = track.iter().filter(|s| **s == Step::Skipped).count();
    let status = if multi && !picked.is_empty() {
        Some(format!("{} selected", picked.len()))
    } else if last && skipped > 0 {
        Some(format!("{skipped} skipped"))
    } else {
        None
    };
    let skip = cx.clone();
    if !super::opencode_asks::must_answer(&q) {
        buttons.push(answer(t, "Skip", Weight::Quiet, phone).build(t).key("elicitation-q-skip").on_press(move |s: &mut S| skip.skip(s)));
    }
    if count > 0 {
        let label = if last { submit_label(&track, asker) } else { "Next".to_owned() };
        let next = cx.clone();
        buttons.push(send(t, &label, picked.is_empty() && !typed, phone).key("elicitation-q-primary").on_press(move |s: &mut S| next.primary(s)));
    }

    // With no options (a text answer only) Skip takes focus: the field would raise a phone's
    // keyboard unasked.
    let first = if q.options.is_empty() { "elicitation-q-skip".to_owned() } else { option_key(&q.name, 0) };
    let card = shell.child(header(t, asker, &marks, controls, phone)).child(body).child(super::question_card::footer_with(t, count, status, buttons, phone, if stops { "esc hide" } else { "esc close" }));
    if beside {
        return panel(t, card);
    }
    let (acp, request) = (cx.lenses.acp, id.to_owned());
    let session = move |s: &S| acp(s).pending_elicitations.values().find(|e| e.request_id == request).map(|e| e.session_id.clone());
    panel(t, focus_on_appear(card, format!("elicitation-{id}"), session, first, cx.lenses))
}
