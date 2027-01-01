//! One member's turn in a group: who, when and for whom, then what they said, what they asked of
//! others, and whatever they need from the person.

use std::rc::Rc;

use model::crew_knows::looked_words;
use model::crew_room_words as words;
use model::crew_rooms::{Question, Turn, TurnState};
use model::crew_works::round_words;
use rune::{El, col, row, text};
use theme::icons as i;
use troupe_protocol::ws::CrewWork;
use ui::{Button, ButtonSize, ButtonVariant};

use super::card_places::Side;
use super::doing::{self, Doing};
use super::group_transcript::Page;
use super::rooms::Act;
use super::talk::{self, NameLine};
use crate::State;

#[path = "group_deciding.rs"]
pub(super) mod deciding;

const WRITING: &str = "· writing…";

pub(super) fn view(p: &Page, turn: &Turn) -> El {
    // Over the answer, where it stays when the first word comes.
    let mut parts: Vec<El> = words::stopped_words(turn).map(|words| note(p, words).key("commands-stopped")).into_iter().collect();
    let work = if p.detailed() { super::group_plan::work(p, turn) } else { None };
    let writing = p.room.room.writing(turn);
    // It ended a moment ago, and what stands under it comes in one frame with its end.
    let ends = turn.chat_id.as_deref().zip(turn.chat_turn_id.as_deref()).is_some_and(|(chat, own)| p.s.made_awaited(chat, own));
    let quiet = writing.is_some() && follows(p) && p.room.has_quiet_row(turn);
    let said = turn.said().or(writing).map(|said| p.markdown(turn, said, writing.is_some()));
    let mut limit = turn.can_continue.then(|| limit(p, turn));
    let plan = if p.detailed() { None } else { super::group_plan::card(p, turn, &mut limit) };
    let looked = looked_words(turn, |id| p.s.crew.groups.iter().find(|group| group.id == id).map(|group| group.name.clone()));
    parts.extend(looked.map(|words| super::knows::looked(p.look(), words)));
    let before = parts.len();
    parts.extend(work.into_iter().chain(said));
    let words_end = parts.len();
    parts.extend(turn.truncated.then(|| rest_of_it(p, turn)).into_iter().chain(plan));
    let empty = parts.len() == before && !super::works_group::on_card(p, turn);
    // One at a time, as in a chat: the next takes its place, so no answer moves another card.
    let requests = p.s.turn_requests(turn).filter(|r| !r.is_pending() || p.s.crew_turn_shows(r));
    let requests = requests.map(|r| {
        let card = super::approval_card::turn_card(p.s, p.t, r, p.phone, &p.talk);
        if r.is_pending() { p.look().docked(&r.request_id, card) } else { card }
    });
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
    let noted = super::remembered::in_group(p, turn);
    let went_on = matches!(turn.state, TurnState::Failed | TurnState::Stopped) || limit.is_some() || noted.is_some();
    let words_last = parts.len() == words_end && !went_on;
    let nothing = parts.is_empty() && (turn.open() || ends);
    // Copy between the words and what stands under them would part the two. A long press has it too.
    let is_last = words_last && p.last.as_ref() == Some(&turn.id);
    if nothing && !p.look().code {
        // The room for the first word, and on a phone for Copy with the gap over it.
        let waits = col().w_full().min_h(p.look().first_word()).child(waiting(p, turn));
        return col().w_full().pb(if is_last { talk::BETWEEN + talk::COPY_PHONE } else { 0.0 }).child(waits);
    }
    match turn.state {
        // In Code the face and the name stand over it, where they stay when the first word comes.
        _ if nothing => parts.push(does(p, turn)),
        _ if ends && empty => parts.push(works(p, turn)),
        _ if ends => {}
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
    let copied = turn.said().filter(|_| !turn.open() && !ends).map(|said| p.said(&turn.id, said));
    // What was handed off in a teammate's own chat is not said in that chat.
    let reply = |said, copy| if p.own { copy } else { super::reply::beside(p.s, p.look(), said, &turn.member_name, copy) };
    let copy = copied.filter(|_| !p.phone).map(|said| reply(said, super::skill_press::beside(p.s, p.look(), said, talk::copy(p.s, p.look(), said))));
    parts.extend(copied.filter(|_| is_last).map(|said| reply(said, talk::copy(p.s, p.look(), said))));
    // Copy takes this place, so that nothing moves when the first word comes, nor when Copy does.
    parts.extend((is_last && (turn.open() || writing.is_some() || ends)).then(|| rune::el().key("copy-place").h(talk::COPY_PHONE)));
    parts.extend(noted);
    let face = p.face(&turn.member_id, &turn.member_name, p.look().face());
    let mut line = name(p, turn, copy);
    if ends && !empty && !needs {
        line.so_far = Some(WRITING);
    } else if writing.is_some() && !needs && !quiet {
        line.so_far = Some(match held(p, turn) {
            Some(Side::Above) => "· goes on after your answer above",
            Some(Side::Below) => "· goes on after your answer below",
            None if writes(p, turn) => WRITING,
            None => "· the words so far",
        });
    }
    let block = talk::said(p.look(), face, line, parts);
    // On a phone in Code the last answer's Copy has the room that others leave under them.
    let block = if is_last && p.look().code { block.pb(p.look().room()) } else { block };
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

/// Name, time, then for whom; Detailed also says what gave the answer, when that is known.
fn name(p: &Page, turn: &Turn, copy: Option<El>) -> NameLine {
    let leads = p.group.lead.as_ref() == Some(&turn.member_id);
    // What the member thinks with now may not be what gave this answer, so only the host's word counts.
    let runs = turn.ran_on.as_ref().filter(|_| p.detailed()).map(|on| super::ran_on::names(p.s, on)).unwrap_or_default();
    let why = match round_of(p, turn) {
        Some(work) => turn.chat_turn_id.as_deref().filter(|_| p.detailed()).and_then(|turn| round_words(work, turn)),
        None => words::cause_words(turn, leads, p.detailed()),
    };
    let after: Vec<String> = runs.into_iter().chain(why).map(|part| format!("· {part}")).collect();
    let name = if p.left(&turn.member_id) { format!("{}, left the crew", turn.member_name) } else { turn.member_name.clone() };
    NameLine {
        name,
        time: super::local_time::clock(turn.started_at.unwrap_or(turn.created_at)),
        so_far: None,
        after: (!after.is_empty()).then(|| after.join(" ")),
        copy,
    }
}

/// The job that this turn is a round of. An older host says so only in the job.
fn round_of<'a>(p: &'a Page, turn: &Turn) -> Option<&'a CrewWork> {
    let (chat, turn) = (turn.chat_id.as_deref()?, turn.chat_turn_id.as_deref()?);
    let work = p.s.crew_ui.works.list.of_turn(chat, turn)?;
    work.round_turns.iter().any(|round| round == turn).then_some(work)
}

fn note(p: &Page, words: String) -> El {
    text(words).font(p.body(400.0)).color(p.t.colors.muted_foreground).wrap_anywhere().min_w(0.0).shrink().role("status")
}

/// What a turn with nothing to show yet waits for, or what it does.
fn does(p: &Page, turn: &Turn) -> El {
    if turn.state == TurnState::Queued { queued(p, turn) } else { works(p, turn) }
}

/// Such a turn in Crew: the face, and beside it [`does`].
fn waiting(p: &Page, turn: &Turn) -> El {
    let runs = turn.state != TurnState::Queued;
    let words = does(p, turn);
    let side = p.look().face();
    let face = p.face(&turn.member_id, &turn.member_name, side);
    let out = row().w_full().min_h(side).gap(12.0);
    // On a phone the words beside Skip can have two lines, and the face stands at the first.
    let out = if p.phone && !runs {
        out.items_start().child(row().h(SKIP).items_center().child(face))
    } else {
        out.items_center().child(face)
    };
    out.child(col().grow(1.0).min_w(0.0).items_start().child(words))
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
    let line = doing::line(p.look(), "writing".to_owned(), &turn.member_name, &doing);
    // The first words take its place in Crew, also under steps, so it is as high as a line of them.
    if p.look().code { line } else { line.min_h(p.look().prose().line_height) }
}

/// The side of Skip on a phone.
const SKIP: f32 = 44.0;

/// Why a turn has not started, and the way to do without it. On a phone that is an icon at the end
/// of the line, so that the line is no higher than its words.
fn queued(p: &Page, turn: &Turn) -> El {
    let label = format!("Skip {}", turn.member_name);
    let line = super::waiting_row::line(p, turn);
    let skip = (!p.locked).then(|| {
        let button = if p.phone {
            Button::icon_only(&i::X, label, ButtonSize::IconLg).variant(ButtonVariant::Ghost).rest_ink(p.t.colors.muted_foreground)
        } else {
            p.small_button(label, ButtonVariant::Ghost)
        };
        pressed(p, turn, Act::Stop, button).key(format!("crew-group-skip-{}", turn.id))
    });
    let out = row().key("queued").w_full().gap(8.0);
    if p.phone {
        let line = row().grow(1.0).min_w(0.0).min_h(SKIP).items_center().child(line);
        return out.items_start().child(line).children(skip.map(|skip| skip.shrink_by(0.0)));
    }
    out.items_center().flex_wrap().child(line).children(skip)
}

/// A ghost button after a note. On a phone it mostly stands under the note.
fn after(p: &Page, button: El) -> El {
    if p.phone { talk::flush(button, true) } else { button }
}

fn rest_of_it(p: &Page, turn: &Turn) -> El {
    row()
        .key("rest")
        .gap(8.0)
        .items_center()
        .flex_wrap()
        .child(note(p, "This is the start of a long answer.".to_owned()))
        .children(p.open_chat(turn).map(|open| after(p, open)))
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
    pressed(p, turn, act, p.small_button(label, variant))
}

fn pressed(p: &Page, turn: &Turn, act: Act, button: Button) -> El {
    let (group, id) = (p.group.id.clone(), turn.id.clone());
    let kind = match act {
        Act::Stop => "stop",
        Act::StopAndEdit => "stop-and-edit",
        Act::Retry => "retry",
        Act::Continue => "continue",
    };
    button
        .disabled(p.s.turn_acting(&id, act))
        .build(p.t)
        .key(format!("crew-group-{kind}-{id}"))
        .on_press(move |s: &mut State| s.turn_act(&group, &id, act))
}

/// They asked each other as often as the group lets them: why it is quiet now, and the way on.
pub(super) fn limit(p: &Page, turn: &Turn) -> El {
    let button = after(p, act(p, turn, Act::Continue, words::more_words(p.group.hop_cap), ButtonVariant::Ghost));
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
            .children(p.open_chat(turn).map(|open| after(p, open)))
    });
    p.look().docked(&asks.question_id, super::card_places::stands(card.view(p.s, p.t, cut), &p.talk, &asks.question_id))
}
