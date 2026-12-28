//! One member's turn in a group: who, when and for whom, then what they said, what they asked of
//! others, and whatever they need from the person.

use std::rc::Rc;

use model::crew_knows::looked_words;
use model::crew_room_words as words;
use model::crew_rooms::{Question, Turn, TurnState};
use rune::{El, col, row, text};
use ui::ButtonVariant;

use super::card_places::Side;
use super::doing::{self, Doing};
use super::group_transcript::Page;
use super::rooms::Act;
use super::talk::{self, NameLine};
use crate::State;

const FACE: f32 = 28.0;

pub(super) fn view(p: &Page, turn: &Turn) -> El {
    let mut parts: Vec<El> = Vec::new();
    let work = if p.detailed() { super::group_plan::work(p, turn) } else { None };
    let writing = p.room.room.writing(turn);
    let quiet = writing.is_some() && follows(p) && p.room.has_quiet_row(turn);
    let said = turn.said().or(writing).map(|said| p.markdown(turn, said, writing.is_some()));
    let mut limit = turn.can_continue.then(|| limit(p, turn));
    let plan = if p.detailed() { None } else { super::group_plan::card(p, turn, &mut limit) };
    parts.extend(work.into_iter().chain(said).chain(turn.truncated.then(|| rest_of_it(p, turn))).chain(plan));
    let empty = parts.is_empty();
    let looked = looked_words(turn, |id| p.s.crew.groups.iter().find(|group| group.id == id).map(|group| group.name.clone()));
    if let Some(words) = looked {
        parts.insert(0, super::knows::looked(p.look(), words));
    }
    // One at a time, as in a chat: the next takes its place, so no answer moves another card.
    let requests = p.s.turn_requests(turn).filter(|r| !r.is_pending() || p.s.crew_turn_shows(r));
    let requests = requests.map(|r| super::approval_card::turn_card(p.s, p.t, r, p.phone, &p.talk));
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
        // While words come the name line says it: a line under them would go when they are all there.
        TurnState::Running if !needs && (writing.is_none() || quiet) => parts.push(works(p, turn)),
        TurnState::Queued => parts.push(queued(p, turn)),
        TurnState::Failed => parts.push(ended(p, turn, p.s.failure_words(turn))),
        TurnState::Stopped => parts.push(ended(p, turn, format!("{} was stopped before the end.", turn.member_name))),
        TurnState::Done if empty => parts.push(note(p, format!("{} finished without a message.", turn.member_name))),
        TurnState::Other if empty => parts.push(note(p, words::state_word(turn, false).to_owned())),
        _ => {}
    }
    parts.extend(limit);
    let copied = turn.said().filter(|_| !turn.open()).map(|said| p.said(&turn.id, said));
    let copy = copied.filter(|_| !p.phone).map(|said| talk::copy(p.s, p.look(), said));
    let is_last = p.last.as_ref() == Some(&turn.id);
    parts.extend(copied.filter(|_| is_last).map(|said| talk::copy(p.s, p.look(), said)));
    // Copy takes this place, so that the words do not move when it comes.
    parts.extend(writing.filter(|_| is_last).map(|_| rune::el().key("copy-place").h(talk::COPY_PHONE)));
    parts.extend(super::remembered::in_group(p, turn));
    let face = p.face(&turn.member_id, &turn.member_name, FACE);
    let mut line = name(p, turn, copy);
    if writing.is_some() && !needs && !quiet {
        line.so_far = Some(match held(p, turn) {
            Some(Side::Above) => "· goes on after your answer above",
            Some(Side::Below) => "· goes on after your answer below",
            None if writes(p, turn) => "· writing…",
            None => "· the words so far",
        });
    }
    let block = talk::said(p.look(), face, line, parts);
    match copied {
        Some(said) => talk::held(p.look(), block, said, true),
        None => block,
    }
}

/// Without a link nobody knows what a teammate does now.
fn follows(p: &Page) -> bool {
    p.s.session.status == client::link::Status::Live && p.room.fresh
}

/// Words come in, also when they do not show yet because a card waits.
fn writes(p: &Page, turn: &Turn) -> bool {
    follows(p) && p.room.is_writing(turn)
}

/// Where the card is that this turn's words wait for, which is another turn's. None while it is in
/// view, where it says so itself.
fn held(p: &Page, turn: &Turn) -> Option<Side> {
    let waits = p.room.room.keeps_words() && (writes(p, turn) || follows(p) && p.room.room.holds_words(turn));
    if waits { p.s.group_card_out_of_view(&p.group.id) } else { None }
}

/// Name, time, then for whom; Detailed also says what the member runs on, when that is known.
fn name(p: &Page, turn: &Turn, copy: Option<El>) -> NameLine {
    let leads = p.group.lead.as_ref() == Some(&turn.member_id);
    let mut runs = p.member(&turn.member_id).filter(|_| p.detailed()).map(|m| super::about::runs_on(p.s, m)).unwrap_or_default();
    // An agent this app does not know has only an id, which is no name.
    if runs.first().is_some_and(|agent| !p.s.session.composer.agents.iter().any(|a| a.name == *agent)) {
        runs.remove(0);
    }
    let after: Vec<String> =
        runs.into_iter().chain(words::cause_words(turn, leads, p.detailed())).map(|part| format!("· {part}")).collect();
    let name = if p.left(&turn.member_id) { format!("{}, left the crew", turn.member_name) } else { turn.member_name.clone() };
    NameLine {
        name,
        time: super::local_time::clock(turn.started_at.unwrap_or(turn.created_at)),
        so_far: None,
        after: (!after.is_empty()).then(|| after.join(" ")),
        copy,
    }
}

fn note(p: &Page, words: String) -> El {
    text(words).font(p.body(400.0)).color(p.t.colors.muted_foreground).wrap_anywhere().min_w(0.0).shrink().role("status")
}

/// A turn with nothing to show yet: the face, and what it waits for or what it does.
fn waiting(p: &Page, turn: &Turn) -> El {
    let words = if turn.state == TurnState::Running { works(p, turn) } else { queued(p, turn) };
    row()
        .w_full()
        .min_h(FACE)
        .gap(12.0)
        .items_center()
        .child(p.face(&turn.member_id, &turn.member_name, FACE))
        .child(col().grow(1.0).min_w(0.0).items_start().child(words))
}

/// What a turn that runs does: from the member's chat when this window has it, else from the steps
/// that were read.
pub(super) fn now(p: &Page, turn: &Turn) -> Doing {
    let since = turn.started_at.map(|at| at as f64);
    let chat = turn.chat_id.as_deref().zip(turn.chat_turn_id.as_deref());
    if let Some(now) = chat.and_then(|(chat, id)| doing::in_chat(p.s, chat, Some(id))) {
        return Doing { since, ..now };
    }
    let step = p.room.steps(&turn.id).iter().rfind(|step| step.open());
    step.map_or_else(|| Doing::working(since), |step| Doing { what: super::group_plan::step_words(step), since })
}

fn works(p: &Page, turn: &Turn) -> El {
    if let Some(side) = held(p, turn) {
        let side = if side == Side::Above { "above" } else { "below" };
        return note(p, format!("What {} writes shows after your answer {side}.", turn.member_name)).key("writing");
    }
    let mut doing = now(p, turn);
    let writes = writes(p, turn);
    // Their chat calls it writing until the message ends, also when no word of it comes.
    if writes || doing.what == "writing" && p.room.has_quiet_row(turn) {
        doing.what = if writes { "writing" } else { "working" }.to_owned();
    }
    doing::line(p.look(), "writing".to_owned(), &turn.member_name, &doing)
}

/// Why a turn has not started, and the way to do without it.
fn queued(p: &Page, turn: &Turn) -> El {
    let skip = (!p.locked).then(|| {
        act(p, turn, Act::Stop, format!("Skip {}", turn.member_name), ButtonVariant::Ghost).key(format!("crew-group-skip-{}", turn.id))
    });
    row()
        .key("queued")
        .w_full()
        .gap(8.0)
        .items_center()
        .flex_wrap()
        .child(super::waiting_row::line(p, turn))
        .children(skip)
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
        Act::StopAndEdit => "stop-and-edit",
        Act::Retry => "retry",
        Act::Continue => "continue",
    };
    p.small_button(label, variant)
        .disabled(p.s.turn_acting(&id, act))
        .build(p.t)
        .key(format!("crew-group-{kind}-{id}"))
        .on_press(move |s: &mut State| s.turn_act(&group, &id, act))
}

/// They asked each other as often as the group lets them: why it is quiet now, and the way on.
pub(super) fn limit(p: &Page, turn: &Turn) -> El {
    let button = act(p, turn, Act::Continue, words::more_words(p.group.hop_cap), ButtonVariant::Ghost);
    row()
        .key("limit")
        .w_full()
        .gap(8.0)
        .items_center()
        .flex_wrap()
        .child(note(p, words::limit_words(p.group.hop_cap)))
        .child(if p.locked { button.disabled(true).opacity(0.5) } else { button })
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
            text(words::needs_words(turn)).font(p.body(400.0)).color(c.foreground).wrap_anywhere().grow(1.0).min_w(0.0),
        )
        .children(p.open_chat(turn))
}

/// A member's question, with the way to their chat when the host cut it.
fn question(p: &Page, turn: &Turn, asks: &Question) -> El {
    let (id, chat, asked) = (turn.id.clone(), turn.chat_id.clone(), asks.clone());
    let choice = |choice: &model::crew_rooms::Choice| super::question::Choice {
        value: choice.answer().to_owned(),
        label: choice.label.clone(),
        more: choice.description.clone(),
    };
    let card = super::question::Card {
        keys: "crew-group",
        id: asks.question_id.clone(),
        list: p.talk.clone(),
        name: turn.member_name.clone(),
        words: asks.text.clone(),
        note: None,
        choices: asks.options.iter().map(choice).collect(),
        multi: asks.multi_select,
        free_text: asks.allow_free_text,
        locked: p.locked,
        phone: p.phone,
        send: Rc::new(move |s: &mut State, values: Vec<String>| s.answer_turn_question(&id, chat.as_deref(), &asked, values)),
        skip: None,
    };
    let cut = asks.truncated.then(|| {
        row()
            .key("cut")
            .w_full()
            .gap(8.0)
            .items_center()
            .flex_wrap()
            .child(note(p, format!("Some of this question is only in {}'s chat.", turn.member_name)))
            .children(p.open_chat(turn))
    });
    super::card_places::stands(card.view(p.s, p.t, cut), &p.talk, &asks.question_id)
}
