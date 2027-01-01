//! `AskUserQuestion` in place of the composer: one question with numbered answers, answered
//! through the model's `answerQuestion`.

use crate::ThinBar as _;
use crate::overlay::FieldMenu as _;

use model::acp::Event;
use model::acp::approvals::PendingQuestion;
use rune::{El, col, text};
use serde_json::Value;
use theme::Tokens;
use theme::icons as i;

use super::Lenses;
use super::prompt_card::panel;
use super::question_card::{Choice, Mark, choice, choices, folded, footer, header, no_choices, own_answer, prompt, resume_button, send, submit_words, window_button};
use crate::type_::{TEXT_BASE, TEXT_SM};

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

/// The own answer's placeholder; the phone's row has no room for the question before it.
pub(super) fn other_placeholder(phone: bool) -> &'static str {
    if phone { "Type your own answer" } else { "Something else? Type your own answer" }
}

/// The question card of `asker`, a teammate, or of the chat's agent: its title with minimise and
/// `×` (cancel), the question, a numbered row per option (a pick fills its number; a question that
/// takes several adds a check box), the row for the user's own words, and the footer with the key
/// hints and Submit, which waits for an answer.
#[allow(clippy::too_many_arguments)]
pub fn question_card<S: 'static>(t: &'static Tokens, q: &PendingQuestion, picked: &[String], other: Option<&rune::TextEdit>, minimized: bool, phone: bool, lenses: Lenses<S>, asker: Option<&str>) -> El {
    let c = &t.colors;
    let options = question_options(q);
    let multi = question_is_multi(q);
    let heading = q.question.as_str().unwrap_or_default().to_owned();
    let qid = q.question_id.clone();
    let close = {
        let qid = qid.clone();
        window_button(t, &i::X, "Cancel", phone).key(format!("question-cancel-{qid}")).on_press(move |s: &mut S| {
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
    let on_key = move |s: &mut S, key: &rune::KeyEvent, tx: &mut rune::Tx| {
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
    if minimized {
        let resume = {
            let qid = qid.clone();
            move |s: &mut S, tx: &mut rune::Tx| {
                log::info!("[chat] question restored");
                (lenses.reader_mut)(s).picks.set_minimized(&qid, false);
                tx.focus(minimize_key(&qid), true);
            }
        };
        let bar = folded(t, asker, &heading, &[Mark::Current], None, resume_button(t, phone).key(resume_key(&qid)).on_press(resume), phone);
        return panel(t, col().key(format!("question-{qid}")).role("dialog").label(heading).on_key(on_key).child(bar));
    }
    let minimize = {
        let qid = qid.clone();
        window_button(t, &i::MINIMIZE2, "Minimize questions", phone).key(minimize_key(&qid)).on_press(move |s: &mut S, tx: &mut rune::Tx| {
            log::info!("[chat] question minimised");
            (lenses.reader_mut)(s).picks.set_minimized(&qid, true);
            tx.focus(resume_key(&qid), true);
        })
    };
    let notes: &[&str] = if multi { &["Select all that apply."] } else { &[] };
    let mut rows: Vec<El> = options
        .iter()
        .enumerate()
        .map(|(n, o)| {
            let (qid, value) = (qid.clone(), o.value.clone());
            let row = Choice {
                key: option_key(n),
                n: n + 1,
                label: &o.label,
                description: o.description.as_deref(),
                picked: picked.contains(&o.value),
                multi,
                phone,
            };
            choice(t, row).on_press(move |s: &mut S| (lenses.reader_mut)(s).picks.toggle(&qid, &value, multi))
        })
        .collect();
    let answer = {
        let qid = qid.clone();
        move |s: &mut S| {
            let values = (lenses.reader_mut)(s).picks.answer(&qid, multi);
            if values.is_empty() {
                return;
            }
            (lenses.reader_mut)(s).picks.forget(&qid);
            (lenses.step)(s, Event::AnswerQuestion(qid.clone(), values));
        }
    };
    let typed = free_text && other.is_some_and(|e| !e.text.trim().is_empty());
    if free_text {
        let qid = qid.clone();
        let last_option = options.len().checked_sub(1).map(option_key);
        let empty = rune::TextEdit::new("");
        let submit = answer.clone();
        let field = rune::text_input(other.unwrap_or(&empty), if phone { TEXT_BASE } else { TEXT_SM })
            .key(other_key(&qid))
            .label("Your own answer")
            .placeholder(other_placeholder(phone), c.muted_foreground)
            .color(c.foreground)
            .single_line()
            .align_y(rune::Align::Center)
            .on_edit_menu(move |s: &mut S| (lenses.reader_mut)(s).picks.other(&qid))
            .on_submit(move |s: &mut S, _tx: &mut rune::Tx| submit(s))
            // A field keeps its arrows: Up back to the last option is the card's (`moveRow`).
            .on_input_key(move |_s: &mut S, key: &rune::KeyEvent, tx: &mut rune::Tx| {
                let Some(last) = last_option.clone().filter(|_| matches!(key.key, rune::Key::Up) && key.mods == rune::Mods::default()) else {
                    return false;
                };
                tx.focus(last, true);
                true
            });
        rows.push(own_answer(t, options.len() + 1, typed, field, phone));
    }
    let count = rows.len();
    let body = if rows.is_empty() {
        no_choices(t, asker, phone)
    } else {
        // `QUESTION_PANEL_MAX_H`: the rows scroll, the header and the footer stay.
        col().w_full().max_h(380.0).scroll(rune::ScrollSpec { stick_bottom: false }).child(choices(&heading, multi, rows)).thin_bar(t)
    };
    let mut card = col()
        .key(format!("question-{qid}"))
        .role("dialog")
        .label(heading.clone())
        .w_full()
        .on_key(on_key)
        .child(header(t, asker, &[Mark::Current], vec![minimize, close], phone))
        .child(prompt(t, None, text(heading), notes, phone))
        .child(body);
    if count > 0 {
        let status = (multi && !picked.is_empty()).then(|| format!("{} selected", picked.len()));
        let submit = send(t, submit_words(asker), picked.is_empty() && !typed, phone).key(format!("question-submit-{qid}")).on_press(answer);
        card = card.child(footer(t, count, status, vec![submit], phone));
    }
    // Its first option takes focus as the card appears; with none, Minimize does (the field
    // would raise a phone's keyboard unasked). Escape works from either.
    let first = if options.is_empty() { minimize_key(&qid) } else { option_key(0) };
    let session = q.session_id.clone();
    panel(t, super::elicitation_questions::focus_on_appear(card, format!("question-{qid}"), move |_: &S| Some(session.clone()), first, lenses))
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
