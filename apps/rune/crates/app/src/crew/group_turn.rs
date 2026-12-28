//! One member's turn in a group: who, when and for whom, then what they said, what they asked of
//! others, and whatever they need from the person.

use model::crew_room_words as words;
use model::crew_rooms::{Question, Turn, TurnState};
use rune::{El, Key, col, row, text};
use ui::ButtonVariant;
use ui::base::diff_stat_counts::tabular;
use ui::base::panel_styles::panel_field_state;
use ui::overlay::FieldMenu;

use super::group_transcript::Page;
use super::rooms::Act;
use crate::State;

const FACE: f32 = 28.0;

pub(super) fn view(p: &Page, turn: &Turn) -> El {
    let mut parts: Vec<El> = Vec::new();
    let work = if p.detailed() { super::group_plan::work(p, turn) } else { None };
    let said = turn.said().map(|said| p.markdown(turn, said));
    let plan = if p.detailed() { None } else { super::group_plan::card(p, turn) };
    parts.extend(work.into_iter().chain(said).chain(turn.truncated.then(|| rest_of_it(p, turn))).chain(plan));
    let empty = parts.is_empty();
    let requests = p.s.turn_requests(turn).map(|r| super::approval_card::turn_card(p.s, p.t, r, p.phone));
    parts.extend(requests);
    if let Some(asks) = p.s.turn_question(turn) {
        parts.push(question(p, turn, asks));
    }
    if let Some(said) = p.s.turn_answer(turn) {
        parts.push(note(p, format!("You answered: {said}")).key("answered"));
    }
    if p.s.turn_blocked(turn) {
        parts.push(blocked(p, turn));
    }
    parts.extend(words::new_chat_words(turn).map(|words| note(p, words).key("new-chat")));
    let needs = p.s.turn_needs(turn);
    if parts.is_empty() && turn.open() {
        return waiting(p, turn);
    }
    match turn.state {
        TurnState::Running if !needs => parts.push(writing(p, turn)),
        TurnState::Queued => parts.push(note(p, words::waiting_words(turn))),
        TurnState::Failed => parts.push(ended(p, turn, p.s.failure_words(turn))),
        TurnState::Stopped => parts.push(ended(p, turn, "Stopped.".to_owned())),
        TurnState::Done if empty => parts.push(note(p, format!("{} finished without a message.", turn.member_name))),
        TurnState::Other if empty => parts.push(note(p, words::state_word(turn, false).to_owned())),
        _ => {}
    }
    parts.extend(turn.can_continue.then(|| more(p, turn)));
    row()
        .w_full()
        .gap(12.0)
        .items_start()
        .child(p.face(&turn.member_id, &turn.member_name, FACE))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(header(p, turn))
                .child(col().key("body").w_full().pt(4.0).gap(10.0).children(parts)),
        )
}

/// Name, time, then for whom; Detailed also says what the member runs on. A phone has the name
/// alone in Simple, as the design does.
fn header(p: &Page, turn: &Turn) -> El {
    let c = &p.t.colors;
    let leads = p.group.lead.as_ref() == Some(&turn.member_id);
    let runs = p.detailed().then(|| p.member(&turn.member_id)).flatten().map(|m| super::about::runs_on(p.s, m));
    let after: String = runs
        .into_iter()
        .flatten()
        .chain(words::cause_words(turn, leads, p.detailed()))
        .map(|part| format!("· {part}"))
        .collect::<Vec<_>>()
        .join(" ");
    let at = super::local_time::clock(turn.started_at.unwrap_or(turn.created_at));
    let name = text(turn.member_name.clone()).font(p.small(500.0)).color(c.foreground).single_line();
    if p.phone && !p.detailed() {
        return row().key("header").w_full().min_h(20.0).items_center().child(name);
    }
    row()
        .key("header")
        .w_full()
        .min_h(20.0)
        .gap(6.0)
        .items_center()
        .child(name)
        .child(text(at).font(tabular(p.small(400.0))).color(c.muted_foreground).single_line())
        .children((!after.is_empty()).then(|| {
            text(after).font(p.small(400.0)).color(c.muted_foreground).single_line().truncate().shrink().min_w(0.0)
        }))
}

fn note(p: &Page, words: String) -> El {
    text(words).font(p.body(400.0)).color(p.t.colors.muted_foreground).wrap().min_w(0.0).shrink().role("status")
}

/// A turn with nothing to show yet: the face, and what it waits for or that it works.
fn waiting(p: &Page, turn: &Turn) -> El {
    let words = if turn.state == TurnState::Running { writing(p, turn) } else { note(p, words::waiting_words(turn)) };
    row()
        .w_full()
        .min_h(FACE)
        .gap(12.0)
        .items_center()
        .child(p.face(&turn.member_id, &turn.member_name, FACE))
        .child(col().grow(1.0).min_w(0.0).child(words))
}

fn writing(p: &Page, turn: &Turn) -> El {
    let c = &p.t.colors;
    let words = format!("{} is writing…", turn.member_name);
    row()
        .key("writing")
        .role("status")
        .label(words.clone())
        .gap(8.0)
        .items_center()
        .child(ui::Spinner::new().size(12.0).decorative().build(c.muted_foreground, false))
        .child(text(words).font(p.body(400.0)).color(c.muted_foreground))
}

fn rest_of_it(p: &Page, turn: &Turn) -> El {
    row()
        .key("rest")
        .gap(8.0)
        .items_center()
        .flex_wrap()
        .child(note(p, "This is the start of a long answer.".to_owned()))
        .children(p.open_chat(turn))
}

/// Why a turn ended without its work done, and the way to run it again.
fn ended(p: &Page, turn: &Turn, words: String) -> El {
    row()
        .key("ended")
        .w_full()
        .gap(8.0)
        .items_center()
        .flex_wrap()
        .child(note(p, words))
        .children(again(p, turn))
}

/// "Try again", for a turn the host can run again and nobody has yet.
pub(super) fn again(p: &Page, turn: &Turn) -> Option<El> {
    let can = turn.can_retry() && !p.locked && p.member(&turn.member_id).is_some() && !p.room.room.retried(&turn.id);
    can.then(|| act(p, turn, Act::Retry, "Try again".to_owned(), ButtonVariant::Secondary))
}

pub(super) fn act(p: &Page, turn: &Turn, act: Act, label: String, variant: ButtonVariant) -> El {
    let (group, id) = (p.group.id.clone(), turn.id.clone());
    let kind = match act {
        Act::Stop => "stop",
        Act::Retry => "retry",
        Act::Continue => "continue",
    };
    p.small_button(label, variant)
        .disabled(p.s.turn_acting(&id, act))
        .build(p.t)
        .key(format!("crew-group-{kind}-{id}"))
        .on_press(move |s: &mut State| s.turn_act(&group, &id, act))
}

/// The members ran into the hand-off limit: let them go on.
pub(super) fn more(p: &Page, turn: &Turn) -> El {
    let button = act(p, turn, Act::Continue, words::more_words(p.group.hop_cap), ButtonVariant::Ghost);
    row().key("more").child(if p.locked { button.disabled(true).opacity(0.5) } else { button })
}

/// The member's chat waits for something this page cannot show.
fn blocked(p: &Page, turn: &Turn) -> El {
    let c = &p.t.colors;
    row()
        .key("blocked")
        .role("status")
        .w_full()
        .min_h(if p.phone { 52.0 } else { 40.0 })
        .px(12.0)
        .gap(10.0)
        .items_center()
        .radius(10.0)
        .fill(c.card)
        .border(1.0, c.border)
        .child(rune::el().size(6.0, 6.0).radius(3.0).fill(c.warning))
        .child(
            text(words::needs_words(turn)).font(p.body(400.0)).color(c.foreground).wrap().grow(1.0).min_w(0.0),
        )
        .children(p.open_chat(turn))
}

/// A member's question: its choices as chips, and a field when they take other words.
fn question(p: &Page, turn: &Turn, asks: &Question) -> El {
    let c = &p.t.colors;
    let id = &asks.question_id;
    let picks = &p.s.session.chat.reader.picks;
    let send = {
        let (turn, chat, asks) = (turn.id.clone(), turn.chat_id.clone(), asks.clone());
        move |s: &mut State| {
            let values = s.session.chat.reader.picks.answer(&asks.question_id, asks.multi_select);
            s.answer_turn_question(&turn, chat.as_deref(), &asks, values);
        }
    };
    let mut chips = row().key("choices").w_full().gap(8.0).flex_wrap();
    for (n, choice) in asks.options.iter().enumerate() {
        let picked = picks.of(id).iter().any(|value| value == choice.answer());
        let (turn, chat) = (turn.id.clone(), turn.chat_id.clone());
        let (question, value) = (asks.clone(), choice.answer().to_owned());
        let chip = row()
            .key(format!("crew-group-choice-{id}-{n}"))
            .role(if asks.multi_select { "checkbox" } else { "button" })
            .label(choice.label.clone())
            .min_h(if p.phone { 44.0 } else { 32.0 })
            .px(12.0)
            .py(5.0)
            .items_center()
            .radius(if p.phone { 22.0 } else { 16.0 })
            .border(1.0, c.border)
            .child(text(choice.label.clone()).font(p.body(400.0)).color(c.foreground).wrap());
        let chip = if picked { chip.fill(c.foreground.alpha(0.10)) } else { chip };
        let chip = if asks.multi_select { chip.checked(picked) } else { chip };
        let chip = match &choice.description {
            Some(more) => chip.help(more.clone()),
            None => chip,
        };
        chips = chips.child(if p.locked {
            chip.disabled(true).opacity(0.5)
        } else {
            // One choice is the whole answer; several are sent together.
            chip.focusable(true).focus_ring(2.0, 2.0, c.focus_ring).hover(c.row_hover).on_press(move |s: &mut State| {
                if question.multi_select {
                    s.session.chat.reader.picks.toggle(&question.question_id, &value, true);
                } else {
                    s.answer_turn_question(&turn, chat.as_deref(), &question, vec![value.clone()]);
                }
            })
        });
    }
    let field = asks.allow_free_text.then(|| {
        let spare = rune::TextEdit::default();
        let edit = picks.other_of(id).unwrap_or(&spare);
        let hint = if asks.options.is_empty() { "Your answer" } else { "Or write your own answer" };
        let (other, enter) = (id.clone(), send.clone());
        panel_field_state(p.t, edit, hint, p.phone, p.locked)
            .key(format!("crew-group-answer-{id}"))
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
    });
    let foot = (field.is_some() || asks.multi_select).then(|| {
        let ready = !picks.answer(id, asks.multi_select).is_empty();
        row().key("answer").w_full().gap(8.0).items_center().children(field).child(
            p.small_button("Send".to_owned(), ButtonVariant::Secondary)
                .disabled(p.locked || !ready)
                .build(p.t)
                .key(format!("crew-group-answer-send-{id}"))
                .on_press(send),
        )
    });
    col()
        .key(format!("crew-group-question-{id}"))
        .role("region")
        .label(format!("{} asks you", turn.member_name))
        .w_full()
        .px(16.0)
        .py(14.0)
        .gap(12.0)
        .radius(12.0)
        .fill(c.card)
        .border(1.0, c.border)
        .child(text(asks.text.clone()).font(p.body(500.0)).color(c.foreground).wrap())
        .children((!asks.options.is_empty()).then_some(chips))
        .children(foot)
        .children(asks.truncated.then(|| {
            row()
                .key("cut")
                .w_full()
                .gap(8.0)
                .items_center()
                .flex_wrap()
                .child(note(p, format!("Some of this question is only in {}'s chat.", turn.member_name)))
                .children(p.open_chat(turn))
        }))
}
