//! The prompts that wait on the user: `PermissionPrompt` inside the composer card, and
//! `AskUserQuestion` (the `QuestionStepper` chrome) in place of the composer. Both answer
//! through the model's actions (`respondPermission`, `answerQuestion`).

use crate::overlay::FieldMenu as _;
use std::collections::BTreeSet;

use model::acp::Event;
use model::acp::approvals::{PendingPermission, PendingQuestion};
use model::acp::asking::AskingChild;
use rune::{El, col, el, icon, row, text};
use serde_json::Value;
use theme::Tokens;
use theme::icons as i;

use super::Lenses;
use crate::paint::shadows;
use crate::type_::{MICRO, mono, sans};
use crate::{Button, ButtonSize, ButtonVariant, kbd};

/// One option of a permission request (`PermissionOption`).
struct Choice {
    id: String,
    name: String,
    kind: String,
}

impl Choice {
    fn allows(&self) -> bool {
        matches!(self.kind.as_str(), "allow_once" | "allow_always")
    }
    fn rejects(&self) -> bool {
        matches!(self.kind.as_str(), "reject_once" | "reject_always")
    }
}

fn choices(options: &Value) -> Vec<Choice> {
    let text = |o: &Value, k: &str| o.get(k).and_then(Value::as_str).unwrap_or_default().to_owned();
    options
        .as_array()
        .into_iter()
        .flatten()
        .map(|o| Choice { id: text(o, "optionId"), name: text(o, "name"), kind: text(o, "kind") })
        .collect()
}

/// `pickPrimaryAllowOption`: the narrowest allow, else the first.
fn primary_allow(choices: &[Choice]) -> Option<&str> {
    let mut allows = choices.iter().filter(|c| c.allows());
    let first = allows.clone().next();
    allows.find(|c| c.kind == "allow_once").or(first).map(|c| c.id.as_str())
}

/// `permissionToolTitle`.
pub fn permission_tool_title(tool_call: Option<&model::acp::types::Object>) -> String {
    let Some(call) = tool_call else { return "this action".into() };
    call.get("title")
        .or_else(|| call.get("toolCallId"))
        .and_then(Value::as_str)
        .unwrap_or("this action")
        .to_owned()
}

/// `APPROVAL_ACTIVATION_GUARD_MS`: on a phone, taps this soon after a request shows are
/// ignored, so a tap aimed at the editor cannot land on Allow as the prompt appears.
pub const APPROVAL_GUARD_MS: f64 = 400.0;

/// The orchestrated child asking (`askingOrchestratedSubagent`) and its glyph.
pub struct Asking<'a> {
    pub child: &'a AskingChild,
    pub glyph: El,
}

/// `PermissionPrompt` embedded in the composer card: the warning-tinted head ("Approval
/// needed", what the agent wants to run, or which sub-agent asks) and a button per option,
/// allows first, rejects last; with no reject option, "Cancel request". On a phone a tap in
/// the request's first 400 ms on screen is ignored.
pub fn permission_prompt<S: 'static>(t: &'static Tokens, p: &PendingPermission, asking: Option<Asking<'_>>, phone: bool, lenses: Lenses<S>) -> El {
    let c = &t.colors;
    let choices = choices(&p.options);
    let primary = primary_allow(&choices).map(str::to_owned);
    let size = if phone { ButtonSize::Touch } else { ButtonSize::Xs };
    let answer = |option: Option<String>| {
        let request = p.request_id.clone();
        move |s: &mut S| {
            // `respond(requestId, optionId)` never runs for an option without an id.
            if option.as_deref() == Some("") {
                return;
            }
            if phone && (lenses.reader)(s).picks.too_early(&request, super::subagents::now_ms()) {
                log::info!("[chat] ignored an early tap on a permission request");
                return;
            }
            (lenses.step)(s, Event::RespondPermission(request.clone(), option.clone()));
        }
    };
    let button = |choice: &Choice| {
        let is_primary = primary.as_deref() == Some(choice.id.as_str());
        let mut b = Button::new(choice.name.clone()).size(size);
        if choice.allows() {
            b = b.icon(&i::SHIELD_CHECK);
        } else if choice.rejects() {
            b = b.icon(&i::SHIELD_ALERT);
        }
        b = if is_primary {
            b.variant(ButtonVariant::Default)
        } else if choice.rejects() {
            b.variant(ButtonVariant::Ghost).ink(c.muted_foreground)
        } else {
            b.variant(ButtonVariant::Outline).fill(c.secondary.alpha(0.3))
        };
        let b = b.build(t).key(format!("permission-option-{}", choice.id)).radius(8.0);
        // `size="touch"` keeps the 44-point floor with `px-3`.
        let b = if phone { b.px(12.0) } else { b };
        b
            .on_press(answer(Some(choice.id.clone())))
    };
    let ordered = choices
        .iter()
        .filter(|c| c.allows())
        .chain(choices.iter().filter(|c| !c.allows() && !c.rejects()))
        .chain(choices.iter().filter(|c| c.rejects()));
    let mut buttons: Vec<El> = ordered.map(button).collect();
    let has_reject = choices.iter().any(Choice::rejects);
    if !has_reject {
        buttons.push(
            Button::new("Cancel request")
                .icon(&i::SHIELD_ALERT)
                .variant(ButtonVariant::Ghost)
                .size(size)
                .ink(c.muted_foreground)
                .build(t)
                .key("permission-cancel")
                .radius(8.0)
                .px(if phone { 12.0 } else { 10.0 })
                .on_press(answer(None)),
        );
    }
    let title = permission_tool_title(p.tool_call.as_ref());
    let lead = match &asking {
        Some(a) => format!("{} sub-agent wants to run", a.child.name),
        None => "The agent is waiting for permission to run".to_owned(),
    };
    let end = if asking.as_ref().is_some_and(|a| a.child.worktree) { " in its worktree." } else { "." };
    let line = row()
        .w_full()
        .min_w(0.0)
        .gap(4.0)
        .items_center()
        .flex_wrap()
        .child(text(lead).font(sans(12.0, 400.0, 19.5)).color(c.muted_foreground).wrap_anywhere().shrink().min_w(0.0))
        .child(
            row()
                .min_w(0.0)
                .max_w_full()
                .shrink()
                .px(6.0)
                .py(2.0)
                .radius(4.0)
                .border(1.0, c.border.alpha(0.5))
                .fill(c.muted.alpha(0.6))
                .child(text(title).font(mono(12.0, 400.0, 16.0)).color(c.foreground).wrap_anywhere().shrink().min_w(0.0)),
        )
        .child(text(end).font(sans(12.0, 400.0, 19.5)).color(c.muted_foreground));
    let mut heading = row().min_w(0.0).gap(6.0).items_center().child(text("Approval needed").font(sans(12.0, 600.0, 20.0)).color(c.foreground));
    if let Some(a) = asking {
        // "Approval needed · <glyph> <dispatch title>" (`AskingChild`).
        heading = heading.child(text("·").font(sans(12.0, 400.0, 20.0)).color(c.muted_foreground).a11y_hidden()).child(
            row()
                .key("permission-asking")
                .min_w(0.0)
                .gap(4.0)
                .items_center()
                .child(a.glyph)
                .child(text(a.child.title.clone()).font(sans(12.0, 400.0, 20.0)).color(c.muted_foreground).single_line().truncate().min_w(0.0)),
        );
    }
    let head = row()
        .w_full()
        .gap(10.0)
        .items_start()
        .child(
            row()
                .mt(2.0)
                .size(24.0, 24.0)
                .center()
                .radius(6.0)
                .border(1.0, c.warning.alpha(0.3))
                .fill(c.warning.alpha(0.15))
                .child(icon(&i::SHIELD_ALERT, 13.0).color(c.warning)),
        )
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(2.0)
                .child(heading)
                .child(line),
        );
    let mut card = col()
        .key(format!("permission-{}", p.request_id))
        .role("region")
        .label("Approval needed")
        .w_full()
        .px(if phone { 14.0 } else { 16.0 })
        .py(12.0)
        .radius(15.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], c.warning.alpha(0.2))
        .fill(c.warning.alpha(0.035))
        .child(head);
    if choices.is_empty() {
        card = card.child(
            text("The agent provided no choices. Cancel the request to keep this action blocked.")
                .font(sans(12.0, 400.0, 19.5))
                .color(c.muted_foreground)
                .wrap()
                .ml(32.0)
                .mt(8.0),
        );
    }
    card = card.child(row().w_full().mt(10.0).gap(if phone { 12.0 } else { 8.0 }).items_center().flex_wrap().children(buttons));
    if has_reject {
        card = card.child(
            text("Choose an option to resume the agent. This request stays here until you respond.")
                .font(sans(MICRO, 400.0, 15.0))
                .color(c.muted_foreground.alpha(if phone { 1.0 } else { 0.7 }))
                .wrap()
                .mt(8.0),
        );
    }
    card
}

/// What the reader did with the open prompts: picks and typed answers by question id, the
/// questions minimised, and when each permission request came on screen (the tap guard).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Picks {
    picked: std::collections::BTreeMap<String, Vec<String>>,
    /// The typed answer of a question that allows one (`allowFreeText`).
    other: std::collections::BTreeMap<String, rune::TextEdit>,
    /// Questions folded to their one-line bar (`minimized`).
    minimized: BTreeSet<String>,
    /// Permission requests on screen, with the wall-clock ms they came on screen at.
    shown: std::collections::BTreeMap<String, f64>,
}

impl Picks {
    pub fn of(&self, question_id: &str) -> &[String] {
        self.picked.get(question_id).map_or(&[], Vec::as_slice)
    }

    /// Toggle `value`: several picks for a multi-select question, else the one.
    pub fn toggle(&mut self, question_id: &str, value: &str, multi: bool) {
        let picked = self.picked.entry(question_id.to_owned()).or_default();
        if !multi {
            *picked = vec![value.to_owned()];
        } else if let Some(at) = picked.iter().position(|v| v == value) {
            picked.remove(at);
        } else {
            picked.push(value.to_owned());
        }
    }

    pub fn forget(&mut self, question_id: &str) {
        self.picked.remove(question_id);
        self.other.remove(question_id);
        self.minimized.remove(question_id);
    }

    pub fn is_minimized(&self, question_id: &str) -> bool {
        self.minimized.contains(question_id)
    }

    /// Minimise or restore the question.
    pub fn set_minimized(&mut self, question_id: &str, minimized: bool) {
        if minimized {
            self.minimized.insert(question_id.to_owned());
        } else {
            self.minimized.remove(question_id);
        }
    }

    /// The permission requests on screen now: a newcomer is stamped `now`, one gone from the
    /// screen forgets its stamp so it is stamped again when it shows (`isVisible`).
    pub fn stamp_shown(&mut self, visible: &[String], now: f64) {
        self.shown.retain(|id, _| visible.contains(id));
        for id in visible {
            self.shown.entry(id.clone()).or_insert(now);
        }
    }

    /// Whether a tap on request `request_id` at `now` falls in its first 400 ms on screen. A
    /// clock that stepped back never keeps the guard closed.
    pub fn too_early(&self, request_id: &str, now: f64) -> bool {
        self.shown.get(request_id).is_some_and(|at| (0.0..APPROVAL_GUARD_MS).contains(&(now - at)))
    }

    pub fn other_of(&self, question_id: &str) -> Option<&rune::TextEdit> {
        self.other.get(question_id)
    }

    /// The question's typed answer.
    pub fn other(&mut self, question_id: &str) -> &mut rune::TextEdit {
        self.other.entry(question_id.to_owned()).or_default()
    }

    /// `sendAnswer`: the picks, then the typed answer; on a single-choice question typing
    /// replaces the pick.
    pub fn answer(&self, question_id: &str, multi: bool) -> Vec<String> {
        let typed = self.other.get(question_id).map_or("", |e| e.text.trim());
        let picked = self.of(question_id).to_vec();
        match (typed.is_empty(), multi) {
            (true, _) => picked,
            (false, true) => picked.into_iter().chain([typed.to_owned()]).collect(),
            (false, false) => vec![typed.to_owned()],
        }
    }
}

/// One option of a question (`StepperOption`), with its `cardinality`.
struct QuestionOption {
    value: String,
    label: String,
    description: Option<String>,
    multi: bool,
}

fn question_options(q: &PendingQuestion) -> Vec<QuestionOption> {
    q.options
        .as_array()
        .into_iter()
        .flatten()
        .map(|o| {
            let s = |k: &str| o.get(k).and_then(Value::as_str).map(str::to_owned);
            QuestionOption {
                value: s("value").unwrap_or_default(),
                label: s("label").unwrap_or_default(),
                description: s("description").filter(|d| !d.is_empty()),
                multi: s("cardinality").as_deref() == Some("multi"),
            }
        })
        .collect()
}

/// `isMulti`.
pub fn question_is_multi(q: &PendingQuestion) -> bool {
    q.multi_select == Some(true) || question_options(q).iter().any(|o| o.multi)
}

/// `parseOptionLabel`: a trailing "(Recommended)" becomes the badge.
pub(super) fn option_label(label: &str) -> (&str, bool) {
    let trimmed = label.trim_end();
    match trimmed.strip_suffix("(Recommended)") {
        Some(rest) => (rest.trim_end(), true),
        None => (label, false),
    }
}

/// `RowKey`: the option's number, which doubles as its shortcut.
pub(super) fn row_key(t: &Tokens, n: usize, active: bool) -> El {
    let c = &t.colors;
    let (border, fill, ink) = if active {
        (c.primary.alpha(0.25), c.primary.alpha(0.2), c.primary)
    } else {
        (c.foreground.alpha(0.08), c.muted, c.muted_foreground)
    };
    row()
        .h(20.0)
        .min_w(20.0)
        .px(4.0)
        .center()
        .radius(5.0)
        .border(1.0, border)
        .fill(fill)
        .child(text(n.to_string()).font(mono(MICRO, 500.0, 16.0)).color(ink))
        .a11y_hidden()
}

/// `AskUserQuestion`: the composer turned into the question. "Agent question" and `×` (cancel)
/// on top, the question, a numbered row per option with its radio or check, and the footer
/// with the key hints and Submit, which waits for a pick.
#[allow(clippy::too_many_arguments)]
pub fn question_card<S: 'static>(t: &'static Tokens, q: &PendingQuestion, picked: &[String], other: Option<&rune::TextEdit>, minimized: bool, phone: bool, lenses: Lenses<S>) -> El {
    let c = &t.colors;
    let options = question_options(q);
    let multi = question_is_multi(q);
    let heading = q.question.as_str().unwrap_or_default().to_owned();
    let selected: BTreeSet<&str> = picked.iter().map(String::as_str).collect();
    let qid = q.question_id.clone();
    let close = {
        let qid = qid.clone();
        window_button(t, &i::X, "Cancel", format!("question-cancel-{qid}"), phone).on_press(move |s: &mut S| {
            (lenses.reader_mut)(s).picks.forget(&qid);
            (lenses.step)(s, Event::AnswerQuestion(qid.clone(), Vec::new()));
        })
    };
    let escape = qid.clone();
    let values: Vec<String> = options.iter().map(|o| o.value.clone()).collect();
    let free_text = q.allow_free_text == Some(true);
    let mut row_keys: Vec<String> = (0..options.len()).map(option_key).collect();
    if free_text {
        row_keys.push(other_key(&qid));
    }
    // `QuestionStepper`'s keys while focus is inside it: Escape closes the question; not while
    // minimised, Up / Down move between the rows (`moveRow`), 1-9 pick and the digit after the
    // last option focuses Other.
    let on_escape = move |s: &mut S, key: &rune::KeyEvent, tx: &mut rune::Tx| {
        if key.mods != rune::Mods::default() {
            return false;
        }
        match key.key {
            rune::Key::Escape => {
                (lenses.reader_mut)(s).picks.forget(&escape);
                (lenses.step)(s, Event::AnswerQuestion(escape.clone(), Vec::new()));
                true
            }
            rune::Key::Up | rune::Key::Down if !minimized && !row_keys.is_empty() => {
                let down = matches!(key.key, rune::Key::Down);
                let at = tx.focused().and_then(|f| row_keys.iter().position(|r| r == f));
                let next = match at {
                    None if down => 0,
                    None => row_keys.len() - 1,
                    Some(at) if down => (at + 1).min(row_keys.len() - 1),
                    Some(at) => at.saturating_sub(1),
                };
                tx.focus(row_keys[next].clone(), true);
                true
            }
            rune::Key::Text(ref digit) if !minimized && tx.focused() != Some(other_key(&escape).as_str()) => {
                let Some(n) = digit.parse::<usize>().ok().filter(|n| (1..=9).contains(n)) else { return false };
                if let Some(value) = values.get(n - 1) {
                    (lenses.reader_mut)(s).picks.toggle(&escape, value, multi);
                } else if free_text && n == values.len() + 1 {
                    tx.focus(other_key(&escape), true);
                } else {
                    return false;
                }
                true
            }
            _ => false,
        }
    };
    let frame = |card: El| shadows(card.radius(16.0).border(1.0, c.border.alpha(0.6)).fill(c.card), &t.shadows.prompt_panel_shadow);
    if minimized {
        let resume = {
            let qid = qid.clone();
            move |s: &mut S, tx: &mut rune::Tx| {
                log::info!("[chat] question restored");
                (lenses.reader_mut)(s).picks.set_minimized(&qid, false);
                tx.focus(minimize_key(&qid), true);
            }
        };
        let title = row()
            .gap(8.0)
            .items_center()
            .child(icon(&i::HELP_CIRCLE, 14.0).color(c.muted_foreground))
            .child(text("Agent question").font(sans(12.0, 500.0, 16.0)).color(c.muted_foreground));
        let card = col()
            .key(format!("question-{qid}"))
            .role("dialog")
            .label(heading.clone())
            .w_full()
            .on_key(on_escape)
            .child(minimized_bar(t, title, None, &heading, None, resume_button(t, resume_key(&qid), phone).on_press(resume), phone));
        return frame(card);
    }
    let minimize = {
        let qid = qid.clone();
        window_button(t, &i::MINUS, "Minimize questions", minimize_key(&qid), phone).on_press(move |s: &mut S, tx: &mut rune::Tx| {
            log::info!("[chat] question minimised");
            (lenses.reader_mut)(s).picks.set_minimized(&qid, true);
            tx.focus(resume_key(&qid), true);
        })
    };
    let header = row()
        .w_full()
        .gap(10.0)
        .pl(16.0)
        .pr(8.0)
        .pt(10.0)
        .items_center()
        .child(
            row()
                .gap(8.0)
                .items_center()
                .child(icon(&i::HELP_CIRCLE, 14.0).color(c.muted_foreground))
                .child(text("Agent question").font(sans(12.0, 500.0, 16.0)).color(c.muted_foreground)),
        )
        .child(el().grow(1.0))
        .child(el().w(1.0).h(14.0).mx(4.0).fill(c.border))
        .child(minimize)
        .child(close);
    let mut prompt = col()
        .w_full()
        .gap(6.0)
        .px(20.0)
        .pt(14.0)
        .pb(6.0)
        .child(text(heading.clone()).font(sans(16.0, 600.0, 22.0)).color(c.foreground).wrap());
    if multi {
        prompt = prompt.child(text("Select all that apply.").font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground));
    }
    let rows = options.iter().enumerate().map(|(n, o)| {
        let on = selected.contains(o.value.as_str());
        let (label, recommended) = option_label(&o.label);
        let mut title = row()
            .min_h(20.0)
            .gap(8.0)
            .items_center()
            .child(text(label.to_owned()).font(sans(14.0, 500.0, 20.0)).color(c.foreground));
        if recommended {
            title = title.child(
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
        let mut body = col().grow(1.0).min_w(0.0).child(title);
        if let Some(d) = &o.description {
            body = body.child(text(d.clone()).font(sans(12.0, 400.0, 18.0)).color(c.muted_foreground).wrap().mt(2.0));
        }
        let mark = row()
            .size(16.0, 16.0)
            .center()
            .radius(if multi { 5.0 } else { 8.0 })
            .border(1.5, if on { c.primary_fill } else { c.foreground.alpha(0.15) });
        let mark = if on {
            mark.fill(c.primary_fill).child(icon(&i::CHECK, 10.0).color(c.primary_foreground))
        } else {
            mark
        };
        let (qid, value) = (qid.clone(), o.value.clone());
        let mut r = row()
            .key(option_key(n))
            .role("button")
            .label(o.label.clone())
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
            .on_press(move |s: &mut S| (lenses.reader_mut)(s).picks.toggle(&qid, &value, multi));
        r = if on { r.fill(c.primary.alpha(0.07)).border(1.0, c.primary.alpha(0.3)) } else { r.hover(c.foreground.alpha(crate::base::button::GHOST_HOVER)).press(c.foreground.alpha(crate::base::button::GHOST_PRESS)) };
        r
    });
    let free = q.allow_free_text == Some(true);
    let typed = if free { other.map_or("", |e| e.text.as_str()).trim().to_owned() } else { String::new() };
    let rows: Vec<El> = rows.collect();
    let rows = if free {
        let (qid, sent) = (qid.clone(), qid.clone());
        let last_option = options.len().checked_sub(1).map(option_key);
        let empty = rune::TextEdit::new("");
        let field = rune::text_input(other.unwrap_or(&empty), sans(14.0, 400.0, 20.0))
            .key(other_key(&qid))
            .label("Your own answer")
            .placeholder("Something else? Type your own answer", c.muted_foreground.alpha(0.7))
            .color(c.foreground)
            .single_line()
            .align_y(rune::Align::Center)
            .grow(1.0)
            .min_w(0.0)
            .on_edit_menu(move |s: &mut S| (lenses.reader_mut)(s).picks.other(&qid))
            .on_submit(move |s: &mut S, _tx: &mut rune::Tx| {
                let values = (lenses.reader_mut)(s).picks.answer(&sent, multi);
                if values.is_empty() {
                    return;
                }
                (lenses.reader_mut)(s).picks.forget(&sent);
                (lenses.step)(s, Event::AnswerQuestion(sent.clone(), values));
            })
            // A field keeps its arrows: Up back to the last option is the card's (`moveRow`).
            .on_input_key(move |_s: &mut S, key: &rune::KeyEvent, tx: &mut rune::Tx| {
                let Some(last) = last_option.clone().filter(|_| matches!(key.key, rune::Key::Up) && key.mods == rune::Mods::default()) else {
                    return false;
                };
                tx.focus(last, true);
                true
            });
        let other_row = row()
            .w_full()
            .min_h(if phone { 44.0 } else { 36.0 })
            .gap(12.0)
            .py(8.0)
            .pl(10.0)
            .pr(12.0)
            .items_center()
            .radius(8.0)
            .child(row_key(t, options.len() + 1, !typed.is_empty()))
            .child(icon(&i::EDIT, 13.0).color(c.muted_foreground.alpha(if typed.is_empty() { 0.7 } else { 1.0 })))
            .child(field);
        rows.into_iter().chain([other_row]).collect()
    } else {
        rows
    };
    let body = if options.is_empty() && !free {
        col().w_full().child(
            text("The agent provided no options.").font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground).px(20.0).pb(12.0),
        )
    } else {
        // `QUESTION_PANEL_MAX_H`: the rows scroll, the header and the footer stay.
        col().w_full().max_h(380.0).scroll(rune::ScrollSpec { stick_bottom: false }).child(col().w_full().gap(2.0).px(8.0).py(6.0).children(rows))
    };
    let mut card = col()
        .key(format!("question-{qid}"))
        .role("dialog")
        .label(heading)
        .w_full()
        .on_key(on_escape)
        .child(header)
        .child(prompt)
        .child(body);
    if !options.is_empty() || free {
        let can_submit = !picked.is_empty() || !typed.is_empty();
        let submit = {
            let qid = qid.clone();
            Button::new("Submit")
                .size(ButtonSize::Sm)
                .disabled(!can_submit)
                .build(t)
                .key(format!("question-submit-{qid}"))
                .radius(8.0)
                .h(if phone { 44.0 } else { 32.0 })
                .pr(if phone { 14.0 } else { 6.0 })
                .child(if phone {
                    // A keyboard hint: touch has no Enter key to press here.
                    el()
                } else {
                    row()
                        .size(20.0, 20.0)
                        .center()
                        .radius(5.0)
                        .fill(c.primary_foreground.alpha(0.15))
                        .child(text("↵").font(sans(MICRO, 400.0, 16.0)).color(c.primary_foreground))
                        .a11y_hidden()
                })
                .on_press(move |s: &mut S| {
                    let values = (lenses.reader_mut)(s).picks.answer(&qid, multi);
                    if values.is_empty() {
                        return;
                    }
                    (lenses.reader_mut)(s).picks.forget(&qid);
                    (lenses.step)(s, Event::AnswerQuestion(qid.clone(), values));
                })
        };
        // `pickCount`: the digit after the last option focuses Other.
        let count = options.len() + usize::from(free);
        let picks = if count > 1 { format!("1–{count}") } else { "1".to_owned() };
        let hints = [("↑↓".to_owned(), "move"), (picks, "pick"), ("esc".to_owned(), "close")].map(|(k, w)| {
            row()
                .gap(6.0)
                .items_center()
                .child(kbd(t, k))
                .child(text(w).font(sans(MICRO, 400.0, 16.0)).color(c.muted_foreground.alpha(0.7)))
        });
        let mut right = row().gap(6.0).items_center();
        if multi && !picked.is_empty() {
            right = right.child(text(format!("{} selected", picked.len())).font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground.alpha(0.7)).mr(4.0));
        }
        let mut footer = row()
            .w_full()
            .gap(8.0)
            .py(10.0)
            .pl(if phone { 12.0 } else { 20.0 })
            .pr(10.0)
            .items_center()
            .border_sides([1.0, 0.0, 0.0, 0.0], c.border);
        if !phone {
            footer = footer.child(row().gap(14.0).items_center().min_w(0.0).children(hints).a11y_hidden());
        }
        card = card.child(footer.child(el().grow(1.0)).child(right.child(submit)));
    }
    // Its first option takes focus as the card appears; with none, Minimize does (the field
    // would raise a phone's keyboard unasked). Escape works from either.
    let first = if options.is_empty() { minimize_key(&qid) } else { option_key(0) };
    let session = q.session_id.clone();
    frame(super::elicitation_questions::focus_on_appear(card, format!("question-{qid}"), move |_: &S| Some(session.clone()), first, lenses))
}

/// The key of option row `n` of the question card.
pub fn option_key(n: usize) -> String {
    format!("question-option-{n}")
}

/// The key of the question card's Other field.
pub fn other_key(question_id: &str) -> String {
    format!("question-other-{question_id}")
}

pub fn minimize_key(question_id: &str) -> String {
    format!("question-minimize-{question_id}")
}

pub fn resume_key(question_id: &str) -> String {
    format!("question-resume-{question_id}")
}

/// A header window button (minimise, `×`): ghost, 44 points on a phone (`pointer-coarse:size-11`).
pub(super) fn window_button(t: &Tokens, glyph: &'static rune::Icon, label: &str, key: String, phone: bool) -> El {
    let b = Button::icon_only(glyph, label, ButtonSize::IconXs).variant(ButtonVariant::Ghost).ink(t.colors.muted_foreground).build(t).key(key);
    if phone { b.size(44.0, 44.0) } else { b }
}

/// `Resume` with its chevron, on the minimised bar.
pub(super) fn resume_button(t: &Tokens, key: String, phone: bool) -> El {
    Button::new("Resume")
        .variant(ButtonVariant::Secondary)
        .size(ButtonSize::Xs)
        .build(t)
        .key(key)
        .h(if phone { 44.0 } else { 32.0 })
        .radius(8.0)
        .pl(12.0)
        .pr(10.0)
        .child(icon(&i::CHEVRON_UP, 14.0).color(t.colors.muted_foreground).a11y_hidden())
}

/// `QuestionMinimizedBar`: the title, the step track, the question on one line, `i / N` and
/// `resume`.
pub(super) fn minimized_bar(t: &Tokens, title: El, progress: Option<El>, heading: &str, count: Option<String>, resume: El, phone: bool) -> El {
    let c = &t.colors;
    row()
        .key("question-minimized")
        .w_full()
        .h(if phone { 56.0 } else { 48.0 })
        .gap(10.0)
        .pl(16.0)
        .pr(8.0)
        .items_center()
        .child(title)
        .children(progress)
        .child(text(heading.to_owned()).font(sans(12.0, 400.0, 16.0)).color(c.secondary_foreground).single_line().truncate().grow(1.0).min_w(0.0))
        .children(count.map(|n| text(n).font(mono(MICRO, 400.0, 16.0)).color(c.muted_foreground.alpha(0.7))))
        .child(resume)
}
