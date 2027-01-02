//! Everybody who reads, works or waits, as one line that always stands last: "Raka and Bima are
//! working, Nina is reading, 2 waiting". A press opens a line for each who works, one for all who read
//! and one for each who waits, and the next press closes them. One spinner stands beside it, where the
//! next face comes. Who begins to write leaves the line, and the answer takes the place.

use std::collections::BTreeSet;

use model::crew_hearing::{self, AtWorkWords, at_work_words, reading_words, stopped_words};
use model::crew_room_words::{name_list, so_far};
use model::crew_rooms::{Item, Room, Turn, TurnState};
use rune::{El, Span, Spring, Transition, Tx, col, el, icon, row, text};
use serde_json::{Value, json};
use theme::icons as i;
use ui::ThinBar as _;
use ui::base::shimmer_text::reduced_motion;
use ui::chat::{plan, sizes, turn};
use ui::{Button, ButtonSize, ButtonVariant};

use super::super::card_places::{self, Side};
use super::super::group_transcript::{Page, known};
use super::super::rooms::{Act, GroupRoom, RoomCall};
use super::super::talk::{self, steady::{self, Stand}};
use super::super::{doing, group_plan, waiting_row};
use crate::State;

/// The keys of the block, of its line for who reads, and of Stop in that.
pub(in crate::crew) const ROW: &str = "crew-group-at-work";
const READS: &str = "crew-group-reading";
const STOP: &str = "crew-group-reading-stop";
/// What opens under the line, and the line itself where a press does that.
const FOLD: &str = "crew-group-at-work-lines";
const TOGGLE: &str = "crew-group-at-work-toggle";

// How the block looks: these sizes, and [`laid_out`], which has the place of its mark and what it stands
// on. Nothing else here knows them.
/// More rows than this scroll in their own place, with half of the next one in view.
const TALL: usize = 8;
/// What is beside the rows then, so that a button which ends at the column is whole.
const BESIDE: f32 = 16.0;
/// The side of a face, how far the next one stands from it, and the space around one.
const FACE: f32 = 20.0;
const STEP: f32 = 14.0;
const RING: f32 = 1.5;
/// More faces than this say no more than the count beside them.
const FACES: usize = 5;
/// So many stay where the words need the room.
const FEW: usize = 2;
/// The space between the parts of a line.
const GAP: f32 = 10.0;
/// The height of a row, and on a phone that of the line which is pressed.
const LINE: f32 = 28.0;
const LINE_PHONE: f32 = 40.0;
/// The widest that the names are, on a desktop, and on a phone as a part of the talk.
const NAMES: f32 = 120.0;
const NAMES_PHONE: f32 = 0.27;
const SPINNER: f32 = 14.0;
/// The side of a button on a phone, and its icon.
const TOUCH: f32 = 44.0;
const GLYPH: f32 = 14.0;
/// How wide Stop is on a desktop, at most.
const STOP_WIDE: f32 = 48.0;

/// Whether the member of `turn` did something already that is not words.
pub(in crate::crew) fn has_begun(s: &State, room: &GroupRoom, turn: &Turn) -> bool {
    let in_chat = || turn.chat_id.as_deref().zip(turn.chat_turn_id.as_deref()).is_some_and(|(chat, own)| doing::has_begun(s, chat, own));
    turn.may_pass && (!room.steps(&turn.id).is_empty() || in_chat())
}

/// Whether the member of `turn` only reads the message, and is not at work for the person.
pub(in crate::crew) fn only_reads(s: &State, room: &GroupRoom, turn: &Turn) -> bool {
    room.room.decides(turn) && !has_begun(s, room, turn) && !s.turn_shows(turn)
}

/// How many have left the block in the groups on screen. It changes in the frame in which somebody gives
/// their place to an answer, or goes, and not when somebody comes.
pub(in crate::crew) fn shape(s: &State) -> String {
    let count = |id: &String| Some(left(s, s.crew_ui.rooms.group(id)?).to_string());
    s.groups_on_screen().iter().filter_map(count).collect::<Vec<_>>().join(" ")
}

/// How many turns of a group are not in the block, or not any more.
pub(in crate::crew) fn left(s: &State, room: &GroupRoom) -> usize {
    room.room.all_turns().filter(|turn| turn.quiet || !room.room.is_at_work(turn, known(s, room, turn))).count()
}

/// What has the room for Copy on a phone while no answer is the last thing in the talk: the block, and
/// nothing where nobody answered the last message, so that no older answer grows. None where somebody
/// did.
pub(in crate::crew) fn last(p: &Page) -> Option<Option<String>> {
    let waits = match p.reading.items.last()? {
        Item::AtWork(_) => return Some(Some(ROW.to_owned())),
        Item::Message(message) => p.room.room.only_read(&message.id),
        Item::Stopped(_) => true,
        Item::Turn(_) | Item::Chain { .. } => false,
    };
    waits.then_some(None)
}

/// One line of the block.
enum Line<'a> {
    Works(&'a Turn),
    Reads(Vec<&'a Turn>),
    Waits(&'a Turn),
}

impl<'a> Line<'a> {
    fn turns(&self) -> Vec<&'a Turn> {
        match self {
            Line::Works(turn) | Line::Waits(turn) => vec![*turn],
            Line::Reads(turns) => turns.clone(),
        }
    }

    fn key(&self) -> String {
        match self {
            Line::Works(turn) => format!("crew-group-works-{}", turn.id),
            Line::Reads(_) => READS.to_owned(),
            Line::Waits(turn) => format!("crew-group-waits-{}", turn.id),
        }
    }
}

/// Who works, who reads and who waits, in that order. Those who read start within a moment of each other
/// and in any order, so they keep the one in which the message went to them.
fn lines<'a>(p: &Page, turns: &[&'a Turn]) -> Vec<Line<'a>> {
    let (mut reads, others): (Vec<&Turn>, Vec<&Turn>) = turns.iter().copied().partition(|turn| only_reads(p.s, p.room, turn));
    let (waits, works): (Vec<&Turn>, Vec<&Turn>) = others.into_iter().partition(|turn| turn.state == TurnState::Queued);
    reads.sort_by_key(|turn| turn.seq);
    let reads = (!reads.is_empty()).then_some(Line::Reads(reads));
    works.into_iter().map(Line::Works).chain(reads).chain(waits.into_iter().map(Line::Waits)).collect()
}

/// Whether what is under the line shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::crew) enum Fold {
    #[default]
    Shut,
    Open,
    /// For a scene: on its way.
    Half,
}

impl GroupRoom {
    /// The line stays open while people come and go, and begins closed once nobody is at it any more.
    pub(in crate::crew) fn fold_when_done(&mut self) {
        if !self.room.all_turns().any(Turn::open) {
            self.at_work = Fold::Shut;
        }
    }
}

/// The block, and what of it goes again when somebody leaves. That has everybody's line also while the
/// block is shut, so that a press on it is nobody who left.
pub(in crate::crew) fn view(p: &Page, turns: &[&Turn]) -> (El, Vec<Stand>) {
    let all = lines(p, turns);
    let runs = turns.iter().any(|turn| turn.state != TurnState::Queued);
    let stands = std::iter::once(Stand::row(ROW)).chain(all.iter().map(|line| Stand::row(&line.key()))).collect();
    if let [one] = &all[..] {
        // A line with nothing to open has the steps of Detailed under it.
        let steps = if let Line::Works(turn) = one { steps(p, turn) } else { None };
        return (laid_out(p, runs, None, only(p, one, runs), steps), stands);
    }
    let of = |of: fn(&Line) -> bool| all.iter().filter(move |line| of(line)).flat_map(Line::turns).collect::<Vec<_>>();
    let words = at_work_words(&of(|line| matches!(line, Line::Works(_))), &of(|line| matches!(line, Line::Reads(_))), &of(|line| matches!(line, Line::Waits(_))));
    let is_open = p.room.at_work != Fold::Shut;
    let who: Vec<&Turn> = all.iter().flat_map(Line::turns).collect();
    let line = sum(p, &who, &words, runs);
    (laid_out(p, runs, Some(words.named), line, is_open.then(|| rows(p, &all))), stands)
}

/// The line with the one mark that says whether anything goes on, what is open under it, and the room
/// around them. `says` is for the mark, where the line itself is a button. The talk draws a row as high as
/// it is at the moment, so what opens comes out from under the line in the time of a fold in Code.
fn laid_out(p: &Page, runs: bool, says: Option<String>, line: El, open: Option<El>) -> El {
    let (look, high) = (p.look(), head_high(p));
    let mark = if runs {
        ui::Spinner::new().size(SPINNER).decorative().build(p.t.colors.muted_foreground, reduced_motion()).key("goes-on")
    } else {
        icon(&i::CLOCK, SPINNER).color(p.t.colors.muted_foreground).a11y_hidden().key("waits")
    };
    let mark = row().key("mark").size(look.face(), high).shrink_by(0.0).center().child(mark);
    let mark = if let Some(says) = says { mark.role("status").label(says) } else { mark };
    let fold = col().key(FOLD).w_full().children(open.map(|open| {
        open.key("rows").transition(turn::fold_body(is_still(p.room)))
    }));
    let fold = if p.room.at_work == Fold::Half { fold.max_h(1.5 * line_high(p)).clip_y() } else { fold };
    let lines = col().grow(1.0).min_w(0.0).child(line.transition(Transition::none())).child(fold);
    let copy = if p.phone { talk::BETWEEN + talk::COPY_PHONE } else { 0.0 };
    let block = row().w_full().items_start();
    let block = if look.code {
        // The mark is in the middle of the line with the next name, which is lower than a line here.
        let (over, under) = ((high - sizes::FACE) / 2.0, sizes::ROW + if p.phone { 0.0 } else { sizes::OVER_ACTIONS + sizes::ACTIONS });
        let answer = sizes::FACE + sizes::ROW + look.prose().line_height + copy + over;
        let block = block.gap(sizes::BESIDE_FACE).min_h(answer).mt(-over);
        col().w_full().pt(sizes::ROW).pb(under).child(block.child(mark).child(lines))
    } else {
        // As high as an answer with one line, which takes the place, so that nothing moves then.
        block.gap(12.0).min_h(look.first_word() + copy).child(mark).child(lines)
    };
    steady::is_high(block.fold_glide(Spring::new(turn::fold_secs(), 0.0)), &p.talk)
}

/// Nothing moves where the person wants none of it, nor while a card waits for their answer.
fn is_still(room: &GroupRoom) -> bool {
    reduced_motion() || room.room.keeps_words()
}

fn line_high(p: &Page) -> f32 {
    if p.phone { LINE_PHONE } else { LINE }
}

fn head_high(p: &Page) -> f32 {
    if p.phone { TOUCH } else { LINE }
}

/// How wide a line is, once the window was laid out.
fn room_for_lines(p: &Page) -> f32 {
    let look = p.look();
    let talk = rune::memo::layout_size(&ui::chat::scroll_key(&p.talk)).map(|[width, _]| width).or_else(super::super::page::window_width);
    let beside = look.face() + if look.code { sizes::BESIDE_FACE } else { 12.0 };
    talk.map_or(look.column(), |talk| (talk - 2.0 * look.side()).min(look.column())) - beside
}

/// The faces and what they do, which is the button for the lines under it.
fn sum(p: &Page, who: &[&Turn], words: &AtWorkWords, runs: bool) -> El {
    let c = &p.t.colors;
    let is_open = p.room.at_work != Fold::Shut;
    let [who, said] = told(p, who, words, GLYPH + GAP, runs);
    let id = p.group.id.clone();
    head(p, TOGGLE, who)
        .role("button")
        .label(words.named.clone())
        .expanded(is_open)
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, 0.0, c.focus_ring)
        .radius(6.0)
        .hover_group()
        .child(said)
        .child(plan::chevron(p.t, is_open, GLYPH, c.muted_foreground).group_color(c.foreground).key("chevron").shrink_by(0.0))
        .on_press(move |s: &mut State, tx: &mut Tx| {
            let room = s.crew_ui.rooms.group_mut(&id);
            room.at_work = if room.at_work == Fold::Shut { Fold::Open } else { Fold::Shut };
            turn::glide(tx, is_still(room));
        })
}

/// The only line there is, which says all of it: "Raka is using Canva…  1 min".
fn only(p: &Page, line: &Line, runs: bool) -> El {
    let turns = match line {
        Line::Waits(turn) => {
            return waits(p, turn, names_wide(p, &[line])).min_h(head_high(p)).key(line.key());
        }
        Line::Works(turn) => {
            let (what, since) = does(p, turn);
            let time = time(p, since);
            let beside = time.as_ref().map_or(0.0, |(_, wide)| wide + GAP);
            let whole = format!("{} is {what}", turn.member_name);
            let short = super::held(p, turn).map(|side| format!("{} goes on after your answer {}", turn.member_name, side_word(side)));
            let fits = rune::text::advance(&whole, p.body(400.0)) <= room_for_lines(p) - FACE - GAP - beside;
            let words = sweeps(p, short.as_deref().filter(|_| !fits).unwrap_or(&whole), &whole, runs);
            return head(p, &line.key(), faces(p, &[*turn])).role("status").label(whole).child(words).children(time.map(|(time, _)| time));
        }
        Line::Reads(turns) => turns,
    };
    let words = at_work_words(&[], turns, &[]);
    let (stop, wide) = stop_at_end(p, turns);
    let [who, said] = told(p, turns, &words, wide, runs);
    head(p, &line.key(), who).role("status").label(words.named).child(said).children(stop)
}

fn head(p: &Page, key: &str, who: El) -> El {
    row().key(key.to_owned()).w_full().min_h(head_high(p)).gap(GAP).items_center().child(who.shrink_by(0.0))
}

/// The faces of `who` and the first words for them that have room with what is `beside` them. Words that
/// count have everybody in them, so faces give way to those before they are cut.
fn told(p: &Page, who: &[&Turn], words: &AtWorkWords, beside: f32, runs: bool) -> [El; 2] {
    let who = crew_hearing::readers(who);
    let (most, font) = (who.len().min(FACES), p.body(400.0));
    let few = most.min(FEW);
    let room = room_for_lines(p) - beside - GAP;
    let fits = |words: &str, count: usize| rune::text::advance(words, font) <= room - faces_wide(count);
    let less = [&words.counts, &words.brief].into_iter().flat_map(|words| (few..=most).rev().map(move |count| (words, count)));
    let first = std::iter::once((&words.full, most)).chain(less).find(|(words, count)| fits(words, *count));
    let (said, count) = first.unwrap_or((&words.brief, few));
    [faces(p, &who[..count]), sweeps(p, said, &words.full, runs)]
}

/// `said` for `whole`, with the light over it that Code has.
fn sweeps(p: &Page, said: &str, whole: &str, runs: bool) -> El {
    let words = row().key("words").grow(1.0).min_w(0.0).child(ui::shimmer_text(p.t, said, p.body(400.0), !runs));
    if said == whole { words } else { words.help(whole) }
}

/// How wide the column of names is.
fn names_wide(p: &Page, lines: &[&Line]) -> f32 {
    let names = lines.iter().filter_map(|line| match line {
        Line::Works(turn) | Line::Waits(turn) => Some(rune::text::advance(&turn.member_name, p.body(500.0)).ceil()),
        Line::Reads(_) => None,
    });
    let most = if p.phone { room_for_lines(p) * NAMES_PHONE } else { NAMES };
    names.fold(0.0, f32::max).min(most)
}

/// Everybody, each with a row of their own but those who read.
fn rows(p: &Page, all: &[Line]) -> El {
    let names = names_wide(p, &all.iter().collect::<Vec<_>>());
    let drawn = all.iter().map(|line| {
        let drawn = match line {
            Line::Works(turn) => col().w_full().child(works(p, turn, names)).children(steps(p, turn)),
            Line::Reads(turns) => reads(p, turns),
            Line::Waits(turn) => waits(p, turn, names),
        };
        drawn.key(line.key())
    });
    let rows = col().w_full().children(drawn);
    if all.len() <= TALL && !p.detailed() {
        return rows;
    }
    let inside = col().key("crew-group-at-work-scroll").w_full().pr(BESIDE).max_h((TALL as f32 + 0.5) * line_high(p));
    let inside = card_places::scrolls(inside, &card_places::inside(&p.talk));
    col().min_w(0.0).mr(-BESIDE).child(inside.scroll(rune::ScrollSpec { stick_bottom: false }).child(rows).thin_bar(p.t))
}

/// A line: who, and what follows it.
fn line(p: &Page, who: El) -> El {
    row().w_full().min_h(line_high(p)).gap(GAP).items_center().child(who.shrink_by(0.0))
}

fn quiet(p: &Page, words: String) -> El {
    text(words).font(p.body(400.0)).color(p.t.colors.muted_foreground).min_w(0.0)
}

/// A face and a name, as wide as the widest of them.
fn person(p: &Page, turn: &Turn, names: f32) -> El {
    let face = el().size(FACE, FACE).shrink_by(0.0).a11y_hidden().child(p.face(&turn.member_id, &turn.member_name, FACE));
    let name = text(turn.member_name.clone()).font(p.body(500.0)).color(p.t.colors.foreground).single_line().truncate();
    row().gap(GAP).items_center().child(face).child(name.w(names))
}

/// "Raka  reading Gmail…  1 min".
fn works(p: &Page, turn: &Turn, names: f32) -> El {
    let (what, since) = does(p, turn);
    let is_held = super::held(p, turn).is_some();
    let words = quiet(p, what.clone()).key("does").grow(1.0);
    let words = if is_held { words.wrap_anywhere().max_lines(2) } else { words.single_line().truncate().help_when_truncated(what.clone()) };
    let time = time(p, since).map(|(time, _)| time);
    line(p, person(p, turn, names)).role("status").label(format!("{} is {what}", turn.member_name)).child(words).children(time)
}

/// What a teammate did so far, in Detailed. A turn that has its own row has them there.
fn steps(p: &Page, turn: &Turn) -> Option<El> {
    let here = p.detailed() && !p.reading.items.iter().any(|item| matches!(item, Item::Turn(one) if one.id == turn.id));
    let steps = if here { group_plan::work(p, turn) } else { None };
    steps.map(|steps| col().w_full().pl(FACE + GAP).pb(6.0).child(steps))
}

/// How long it takes so far, and how wide that is.
fn time(p: &Page, since: Option<f64>) -> Option<(El, f32)> {
    // A turn that began in 1970 is a clock nobody set.
    let time = since.and_then(|since| so_far((crate::ids::now_ms() - since) as i64))?;
    let (font, wide) = (p.look().time(), rune::text::advance(&time, p.look().time()).ceil());
    Some((text(time).key("time").font(font).color(p.t.colors.muted_foreground).single_line().shrink_by(0.0), wide))
}

fn side_word(side: Side) -> &'static str {
    if side == Side::Above { "above" } else { "below" }
}

/// What a teammate does, and since when.
fn does(p: &Page, turn: &Turn) -> (String, Option<f64>) {
    if let Some(side) = super::held(p, turn) {
        return (format!("writing, it shows after your answer {}", side_word(side)), None);
    }
    let doing = super::now(p, turn);
    let writes = super::writes(p, turn);
    // Their chat calls it writing until the message ends, also when no word of it comes.
    let what = match doing.what.as_str() {
        _ if writes => "writing",
        "writing" if p.room.has_quiet_row(turn) => "working",
        what => what,
    };
    (format!("{what}…"), doing.since)
}

/// "Nina, Raka and Mia are reading", with their faces and one Stop for all.
fn reads(p: &Page, turns: &[&Turn]) -> El {
    let who = crew_hearing::readers(turns);
    let names: Vec<&str> = who.iter().map(|turn| turn.member_name.as_str()).collect();
    let verb = reading_words(&who);
    let whole = format!("{} {verb}", name_list(&names));
    let (stop, wide) = stop_at_end(p, turns);
    let wide = room_for_lines(p) - faces_wide(who.len()) - GAP - wide;
    let fits = |who: &String| rune::text::advance(&format!("{who} {verb}"), p.body(500.0)) <= wide;
    // All names, or as much of them as is in one line.
    let called = [name_list(&names), format!("{} teammates", names.len())].into_iter().find(fits);
    let called = called.unwrap_or_else(|| if names.len() == 1 { names[0].to_owned() } else { names.len().to_string() });
    let bold = Span::new(0, called.len()).weight(500.0).color(p.t.colors.foreground);
    let words = quiet(p, format!("{called} {verb}")).key("words").grow(1.0).wrap_anywhere().max_lines(2).spans(vec![bold]);
    line(p, faces(p, &who)).role("status").label(whole.clone()).child(words.help(whole)).children(stop)
}

/// "Mia  busy in Launch", and the way to do without them.
fn waits(p: &Page, turn: &Turn, names: f32) -> El {
    let c = &p.t.colors;
    let skip = (!p.locked).then(|| {
        let label = format!("Skip {}", turn.member_name);
        let (group, id) = (p.group.id.clone(), turn.id.clone());
        let button = if p.phone {
            Button::icon_only(&i::X, label.clone(), ButtonSize::IconLg).glyph(GLYPH).variant(ButtonVariant::Ghost).rest_ink(c.muted_foreground)
        } else {
            Button::new("Skip").variant(ButtonVariant::Ghost).size(ButtonSize::Xs).rest_ink(c.muted_foreground)
        };
        let button = button.disabled(p.s.turn_acting(&turn.id, Act::Stop)).build(p.t).label(label);
        let press = move |s: &mut State| s.turn_act(&group, &id, Act::Stop);
        card_places::waits_to_stand(at_end(p, button), &p.talk, &format!("crew-group-skip-{}", turn.id), press)
    });
    line(p, person(p, turn, names)).child(waiting_row::short(p, turn).grow(1.0)).children(skip)
}

/// "Nina and Raka were stopped before the end."
pub(in crate::crew) fn stopped(p: &Page, turns: &[&Turn]) -> El {
    let look = p.look();
    let words = quiet(p, stopped_words(turns)).wrap_anywhere().shrink().role("status");
    if look.code {
        let faces = row().w_full().min_h(look.face()).items_center().child(faces(p, turns));
        return talk::under_line(faces, vec![words]);
    }
    col().w_full().min_h(look.first_word()).child(row().w_full().min_h(look.face()).gap(12.0).items_center().child(faces(p, turns)).child(words))
}

/// How wide [`faces`] of `count` are.
fn faces_wide(count: usize) -> f32 {
    FACE + STEP * count.min(FACES).saturating_sub(1) as f32
}

/// The first faces, one over the other. Decorative: the words name them or count them.
fn faces(p: &Page, turns: &[&Turn]) -> El {
    let shown = &turns[..turns.len().min(FACES)];
    let mut out = el().size(faces_wide(shown.len()), FACE).shrink_by(0.0).a11y_hidden();
    for (n, turn) in shown.iter().enumerate() {
        let at = STEP * n as f32;
        let plate = FACE + 2.0 * RING;
        let ring = el().absolute(at - RING, -RING).size(plate, plate).radius(plate / 2.0).fill(p.t.colors.background);
        let face = p.face(&turn.member_id, &turn.member_name, FACE);
        out = out.children((n > 0).then(|| ring.key(format!("ring-{}", turn.id))));
        out = out.child(el().key(format!("face-{}", turn.id)).absolute(at, 0.0).size(FACE, FACE).child(face));
    }
    out
}

/// A button at the end of a line, which is no higher for it. What is drawn of it ends where the column
/// and the message box do, and not its box.
fn at_end(p: &Page, button: El) -> El {
    let (high, out) = if p.phone { (TOUCH, (TOUCH - GLYPH) / 2.0) } else { (LINE, 8.0) };
    button.shrink_by(0.0).my(((line_high(p) - high) / 2.0).min(0.0)).mr(-out)
}

/// Stop for all who read, where the reader may, and how much of the line it takes.
fn stop_at_end(p: &Page, turns: &[&Turn]) -> (Option<El>, f32) {
    if p.locked {
        return (None, 0.0);
    }
    let wide = GAP + if p.phone { (TOUCH + GLYPH) / 2.0 } else { STOP_WIDE };
    (Some(stop(p, turns.iter().map(|turn| turn.id.clone()).collect())), wide)
}

fn stop(p: &Page, ids: Vec<String>) -> El {
    let group = p.group.id.clone();
    let button = if p.phone {
        let button = Button::icon_only(&ui::composer::view::STOP, "Stop them", ButtonSize::IconLg).glyph(GLYPH - 2.0);
        button.variant(ButtonVariant::Ghost).rest_ink(p.t.colors.muted_foreground)
    } else {
        Button::new("Stop").variant(ButtonVariant::Ghost).size(ButtonSize::Xs).rest_ink(p.t.colors.muted_foreground)
    };
    let sent = stops(&p.room.room, &ids);
    let is_busy = !sent.is_empty() && sent.iter().all(|payload| p.s.crew_ui.rooms.busy(Act::Stop.kind(), payload));
    let button = button.disabled(is_busy).build(p.t).label("Stop them");
    card_places::waits_to_stand(at_end(p, button), &p.talk, STOP, move |s| s.stop_reading(&group, &ids))
}

/// What the host is sent to stop these turns: the whole request where nobody else works on it, so that
/// nobody steps in for them either, else each of them.
fn stops(room: &Room, ids: &[String]) -> Vec<Value> {
    let turns: Vec<&Turn> = ids.iter().filter_map(|id| room.turn(id)).filter(|turn| turn.open()).collect();
    let requests: BTreeSet<&str> = turns.iter().map(|turn| turn.request_id.as_str()).collect();
    let mut out = Vec::new();
    for request in requests {
        let is_whole = room.turns().filter(|turn| turn.open() && turn.request_id == request).all(|turn| ids.contains(&turn.id));
        if is_whole && !request.is_empty() {
            out.push(json!({"requestId": request}));
        } else {
            out.extend(turns.iter().filter(|turn| turn.request_id == request).map(|turn| json!({"turnId": turn.id})));
        }
    }
    out
}

impl State {
    /// Stop those who read, as the line had them when it was pressed.
    pub(in crate::crew) fn stop_reading(&mut self, group: &str, ids: &[String]) {
        if self.groups_locked().is_some() {
            return;
        }
        let Some(room) = self.crew_ui.rooms.group(group) else { return };
        for payload in stops(&room.room, ids) {
            self.room_command(Act::Stop.kind(), payload, RoomCall::Act(group.to_owned(), Act::Stop));
        }
    }
}

#[cfg(test)]
#[path = "group_at_work_tests.rs"]
mod tests;
