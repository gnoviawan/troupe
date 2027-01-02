//! A teammate's question, the same card in their own chat and in a group: the question in their
//! words, its answers as chips, and a field when they take other words. The sheet that stands in
//! the composer's place stays for Code, and for a form that is more than one question.

use std::rc::Rc;

use model::acp::Event;
use model::acp::approvals::{PendingElicitation, PendingQuestion};
use model::crew::CrewMemberView;
use rune::{El, Key, TextEdit, col, row, text};
use serde_json::Value;
use theme::Tokens;
use ui::base::panel_styles::panel_field_state;
use ui::chat::elicitation::{Form, fields};
use ui::chat::elicitation_questions::{Shape, answers, question_shape};
use ui::crew_face::Motion;
use ui::overlay::FieldMenu;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use super::approval_guard::Aim;
use super::card_places::stands;
use crate::State;

/// One answer to pick.
pub(super) struct Choice {
    pub value: String,
    pub label: String,
    pub more: Option<String>,
}

/// What the card draws, and what it does with an answer.
pub(super) struct Card {
    /// The first part of every key in it.
    pub keys: &'static str,
    /// The question's id: what is picked and typed is kept under it.
    pub id: String,
    /// The list it stands in (`card_places`).
    pub list: String,
    pub name: String,
    pub words: String,
    /// What the agent says beside the question.
    pub note: Option<String>,
    pub choices: Vec<Choice>,
    pub multi: bool,
    pub free_text: bool,
    pub locked: bool,
    pub phone: bool,
    pub send: Rc<dyn Fn(&mut State, Vec<String>)>,
    /// Goes on without an answer, where that can be told.
    pub skip: Option<Rc<dyn Fn(&mut State)>>,
}

impl Card {
    fn button(&self, label: &str, variant: ButtonVariant) -> Button {
        Button::new(label).variant(variant).size(if self.phone {
            ButtonSize::Touch
        } else {
            ButtonSize::Sm
        })
    }

    fn aim(&self, s: &State) -> Aim {
        Aim::at(s, &self.list, &self.id)
    }

    fn body(&self, weight: f32) -> rune::TextStyle {
        sans(if self.phone { 15.0 } else { 14.0 }, weight, 20.0)
    }

    fn quiet(&self, t: &Tokens, words: String) -> El {
        text(words)
            .font(self.body(400.0))
            .color(t.colors.muted_foreground)
            .wrap_anywhere()
    }

    /// Whether an answer says more than its name. Then each has a line of its own, with all of it to
    /// read: a phone has no pointer to rest on a chip, and the first tap can be the whole answer.
    fn explains(&self) -> bool {
        self.choices.iter().any(|choice| choice.more.is_some())
    }

    fn chip(&self, s: &State, t: &'static Tokens, n: usize, choice: &Choice) -> El {
        let c = &t.colors;
        let line = self.explains();
        let radius = match (line, self.phone) {
            (true, _) => 10.0,
            (false, true) => 22.0,
            (false, false) => 16.0,
        };
        let said = match &choice.more {
            Some(more) => format!("{}. {more}", choice.label),
            None => choice.label.clone(),
        };
        let (id, multi, phone) = (self.id.clone(), self.multi, self.phone);
        let picked = s.session.chat.reader.picks.of(&id).contains(&choice.value);
        let chip = row()
            .key(format!("{}-choice-{id}-{n}", self.keys))
            .role(if multi { "checkbox" } else { "button" })
            .label(said)
            .max_w_full()
            .min_h(if phone { 44.0 } else { 32.0 })
            .px(12.0)
            .py(if line { 9.0 } else { 5.0 })
            .items_center()
            .radius(radius)
            .border(1.0, c.border)
            .child(
                col()
                    .min_w(0.0)
                    .shrink()
                    .gap(2.0)
                    .child(
                        text(choice.label.clone())
                            .font(self.body(if line { 500.0 } else { 400.0 }))
                            .color(c.foreground)
                            .wrap_anywhere(),
                    )
                    .children(choice.more.clone().map(|more| self.quiet(t, more))),
            );
        let chip = if line { chip.w_full() } else { chip };
        let chip = if picked {
            chip.fill(c.foreground.alpha(0.10))
        } else {
            chip
        };
        let chip = if multi { chip.checked(picked) } else { chip };
        if self.locked {
            return chip.disabled(true).opacity(0.5);
        }
        let (value, send) = (choice.value.clone(), self.send.clone());
        let aim = self.aim(s);
        let chip = if aim.settles { chip.opacity(aim.opacity()) } else { chip.hover(c.row_hover) };
        // One choice is the whole answer; several are sent together.
        chip.focusable(true)
            .focus_ring(2.0, 2.0, c.focus_ring)
            .on_press(aim.press(move |s| {
                if multi {
                    s.session.chat.reader.picks.toggle(&id, &value, true);
                } else {
                    send(s, vec![value.clone()]);
                }
            }))
    }

    fn field(&self, s: &State, t: &'static Tokens) -> El {
        let spare = TextEdit::default();
        let edit = s
            .session
            .chat
            .reader
            .picks
            .other_of(&self.id)
            .unwrap_or(&spare);
        let hint = if self.choices.is_empty() {
            "Your answer"
        } else {
            "Or write your own answer"
        };
        let (other, enter) = (self.id.clone(), self.sends());
        let field = panel_field_state(t, edit, hint, self.phone, self.locked);
        // As high as Send beside it, with the words of the card.
        let field = if self.phone { field } else { field.h(36.0).font(self.body(400.0)) };
        field
            .key(format!("{}-answer-{}", self.keys, self.id))
            .label("Your answer")
            .grow(1.0)
            .min_w(0.0)
            .on_edit_menu(move |s: &mut State| s.session.chat.reader.picks.other(&other))
            .on_input_key(move |s: &mut State, key, _| {
                let sends = key.key == Key::Enter && !key.mods.shift;
                if sends {
                    enter(s);
                }
                sends
            })
    }

    /// Sends what is picked and typed, once there is something.
    fn sends(&self) -> impl Fn(&mut State) + 'static + use<> {
        let (id, multi, send) = (self.id.clone(), self.multi, self.send.clone());
        move |s: &mut State| {
            let values = s.session.chat.reader.picks.answer(&id, multi);
            if !values.is_empty() {
                send(s, values);
            }
        }
    }

    /// The field and its Send, then Skip. A phone has room for them only under the field. None when
    /// a press on a chip is all there is to do.
    fn foot(&self, s: &State, t: &'static Tokens) -> Option<El> {
        let collects = self.free_text || self.multi;
        if !collects && self.skip.is_none() {
            return None;
        }
        let ready = !s
            .session
            .chat
            .reader
            .picks
            .answer(&self.id, self.multi)
            .is_empty();
        let aim = self.aim(s);
        let send = collects.then(|| {
            self.button("Send", ButtonVariant::Secondary)
                .disabled(self.locked || !ready)
                .settling(aim.settles)
                .build(t)
                .key(format!("{}-answer-send-{}", self.keys, self.id))
                .on_press(aim.press(self.sends()))
        });
        let skip = self.skip.clone().map(|skip| {
            self.button("Skip", ButtonVariant::Ghost)
                .disabled(self.locked)
                .settling(aim.settles)
                .build(t)
                .key(format!("{}-answer-skip-{}", self.keys, self.id))
                .on_press(aim.press(move |s| skip(s)))
        });
        let field = self.free_text.then(|| self.field(s, t));
        let line = |field: Option<El>| {
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .children(field)
                .children(send)
                .children(skip)
        };
        Some(if self.phone {
            col()
                .key("answer")
                .w_full()
                .gap(8.0)
                .children(field.map(|field| row().w_full().child(field)))
                .child(line(None))
        } else {
            line(field).key("answer")
        })
    }

    /// The card; `more` stands under it.
    pub fn view(&self, s: &State, t: &'static Tokens, more: Option<El>) -> El {
        let c = &t.colors;
        let chips = self
            .choices
            .iter()
            .enumerate()
            .map(|(n, choice)| self.chip(s, t, n, choice));
        let chips = if self.explains() {
            col().children(chips)
        } else {
            row().flex_wrap().children(chips)
        };
        let chips = chips.key("choices").w_full().gap(8.0);
        let many = self.multi.then(|| "Pick one or more.".to_owned());
        col()
            .key(format!("{}-question-{}", self.keys, self.id))
            .role("region")
            .label(format!("{} asks you", self.name))
            .w_full()
            .px(16.0)
            .py(14.0)
            .gap(12.0)
            .radius(12.0)
            .fill(c.card)
            .border(1.0, c.border)
            .child(
                col()
                    .w_full()
                    .gap(4.0)
                    .child(
                        text(self.words.clone())
                            .font(self.body(500.0))
                            .color(c.foreground)
                            .wrap_anywhere(),
                    )
                    .children(
                        self.note
                            .clone()
                            .into_iter()
                            .chain(many)
                            .map(|note| self.quiet(t, note)),
                    ),
            )
            .children((!self.choices.is_empty()).then_some(chips))
            .children(self.foot(s, t))
            .children(more)
    }
}

/// A question that a teammate's own chat draws among its messages.
pub(crate) enum Asked<'a> {
    Question(&'a PendingQuestion),
    /// A form that is one question, as some AIs ask theirs.
    Form(&'a PendingElicitation, Shape),
}

impl Asked<'_> {
    pub(super) fn id(&self) -> &str {
        match self {
            Self::Question(q) => &q.question_id,
            Self::Form(form, _) => &form.request_id,
        }
    }

    fn card(&self, name: &str, phone: bool) -> Card {
        match self {
            Self::Question(q) => question(q, name, phone),
            Self::Form(form, shape) => one_question(form, shape, name, phone),
        }
    }
}

fn question(q: &PendingQuestion, name: &str, phone: bool) -> Card {
    let said = |o: &Value, key: &str| {
        o.get(key)
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned)
    };
    let choices = q.options.as_array().into_iter().flatten().filter_map(|o| {
        let value = said(o, "value").or_else(|| said(o, "label"))?;
        Some(Choice {
            label: said(o, "label").unwrap_or_else(|| value.clone()),
            value,
            more: said(o, "description"),
        })
    });
    let answer = |id: String| {
        move |s: &mut State, values: Vec<String>| {
            s.session.chat.reader.picks.forget(&id);
            s.acp_step(Event::AnswerQuestion(id.clone(), values));
        }
    };
    let (send, skip) = (answer(q.question_id.clone()), answer(q.question_id.clone()));
    Card {
        keys: "crew-chat",
        id: q.question_id.clone(),
        list: q.session_id.clone(),
        name: name.to_owned(),
        words: q.question.as_str().unwrap_or_default().to_owned(),
        note: None,
        choices: choices.collect(),
        multi: ui::chat::approvals::question_is_multi(q),
        free_text: q.allow_free_text == Some(true),
        locked: false,
        phone,
        send: Rc::new(send),
        skip: Some(Rc::new(move |s: &mut State| skip(s, Vec::new()))),
    }
}

fn one_question(form: &PendingElicitation, shape: &Shape, name: &str, phone: bool) -> Card {
    let q = &shape.questions[0];
    let words = q
        .description
        .clone()
        .filter(|d| !d.trim().is_empty())
        .unwrap_or_else(|| q.label().to_owned());
    let message = form
        .message
        .as_str()
        .map(str::trim)
        .filter(|m| !m.is_empty() && *m != words.trim());
    let answer = |id: String, shape: Shape| {
        move |s: &mut State, values: Vec<String>| {
            s.session.chat.reader.picks.forget(&id);
            let content = content(&shape, values);
            s.acp_step(Event::RespondElicitation(
                id.clone(),
                "accept".into(),
                Some(Value::Object(content)),
            ));
        }
    };
    let id = &form.request_id;
    let (send, skip) = (
        answer(id.clone(), shape.clone()),
        answer(id.clone(), shape.clone()),
    );
    Card {
        keys: "crew-chat",
        id: id.clone(),
        list: form.session_id.clone(),
        name: name.to_owned(),
        note: message.map(str::to_owned),
        choices: q
            .options
            .iter()
            .map(|(value, label, more)| Choice {
                value: value.clone(),
                label: label.clone(),
                more: more.clone(),
            })
            .collect(),
        multi: q.kind == "multi-enum",
        free_text: form.allow_other == Some(true) || shape.custom_for.contains_key(&q.name),
        words,
        locked: false,
        phone,
        send: Rc::new(send),
        skip: Some(Rc::new(move |s: &mut State| skip(s, Vec::new()))),
    }
}

/// The answers as the form wants them: what is no option of it is the person's own words.
fn content(shape: &Shape, values: Vec<String>) -> serde_json::Map<String, Value> {
    let q = &shape.questions[0];
    let (picked, own): (Vec<String>, Vec<String>) = values
        .into_iter()
        .partition(|value| q.options.iter().any(|(known, _, _)| known == value));
    let mut form = Form::default();
    if !picked.is_empty() {
        form.picks.insert(q.name.clone(), picked);
    }
    if let Some(own) = own.first() {
        form.texts.insert(q.name.clone(), TextEdit::new(own));
    }
    answers(shape, &form, None)
}

impl State {
    /// What the chat on screen in Crew asks, when a card among its messages can take the whole
    /// answer. None leaves it to the sheet, as every chat in Code does.
    pub(crate) fn crew_question(&self, session: &str) -> Option<Asked<'_>> {
        self.crew_member_for_chat(session)
            .filter(|_| self.session.chat.loaded.contains(session))?;
        let acp = &self.session.chat.acp;
        // One the teammate does not wait for has its card over the message box (`async_question`).
        if let Some(form) = acp.blocking_elicitation(session) {
            let shape = (form.mode.as_str().unwrap_or("form") == "form")
                .then(|| question_shape(&fields(form)))
                .flatten();
            return shape
                .filter(|shape| shape.questions.len() == 1)
                .map(|shape| Asked::Form(form, shape));
        }
        acp.pending_questions
            .values()
            .find(|q| q.session_id == session)
            .map(Asked::Question)
    }
}

/// The chat with its question as the last row. The frame that brings or takes the question lands at
/// once: a card that grew in would move under the pointer.
pub(super) fn after(
    s: &State,
    t: &'static Tokens,
    member: &CrewMemberView,
    session: &str,
    phone: bool,
    talk: El,
) -> El {
    let asked = s.crew_question(session);
    let id = asked
        .as_ref()
        .map(|a| a.id().to_owned())
        .unwrap_or_default();
    let talk = if ui::workspace::swapped("crew-chat-question", format!("{session} {id}")) {
        talk.instant_changes()
    } else {
        talk
    };
    let Some(asked) = asked else { return talk };
    let card = stands(asked.card(&member.name, phone).view(s, t, None), session, &id);
    // Under the teammate's own words the card needs no face.
    let theirs = s
        .session
        .chat
        .acp
        .messages
        .get(session)
        .and_then(|list| list.last())
        .is_some_and(|m| m.role != model::acp::types::Role::User);
    let place = if theirs {
        col().w_full().pl(44.0).child(card)
    } else {
        let size = if phone { 15.0 } else { 12.0 };
        let name = text(member.name.clone())
            .font(sans(size, 500.0, 20.0))
            .color(t.colors.foreground);
        row()
            .w_full()
            .gap(12.0)
            .items_start()
            .child(super::member_view::avatar_on_page(s, member, 32.0, Motion::Still))
            .child(col().grow(1.0).min_w(0.0).gap(4.0).child(name).child(card))
    };
    talk.child(place.key(format!("crew-question-place-{id}")))
}

#[cfg(test)]
#[path = "question_tests.rs"]
mod tests;
