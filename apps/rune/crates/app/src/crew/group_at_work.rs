//! Everybody who reads, works or waits, as one block that always stands last: a line for each who
//! works, one line for all who read, and one for each who waits. One spinner beside them, where the next
//! face comes, says for all that it goes on. Who begins to write leaves it, and the answer takes the
//! place.

use std::collections::BTreeSet;

use model::crew_hearing::{self, reading_words, stopped_words};
use model::crew_room_words::{name_list, so_far};
use model::crew_rooms::{Item, Room, Turn, TurnState};
use rune::{El, Span, col, el, icon, row, text};
use serde_json::{Value, json};
use theme::icons as i;
use ui::chat::sizes;
use ui::{Button, ButtonSize, ButtonVariant};

use super::super::card_places::Side;
use super::super::group_transcript::{Page, known};
use super::super::rooms::{Act, GroupRoom, RoomCall};
use super::super::talk::{self, steady::Stand};
use super::super::{doing, group_plan, waiting_row};
use crate::State;

/// The keys of the block, of its line for who reads, and of Stop in that.
pub(in crate::crew) const ROW: &str = "crew-group-at-work";
const READS: &str = "crew-group-reading";
const STOP: &str = "crew-group-reading-stop";
/// So many lines at most, and then how many more there are. One more is no longer than that.
const MOST: usize = 4;
// How the block looks: these sizes, and [`laid_out`], which has the place of its mark and what it stands
// on. Nothing else here knows them.
/// The side of a face, how far the next one stands from it, and the space around one.
const FACE: f32 = 20.0;
const STEP: f32 = 14.0;
const RING: f32 = 1.5;
/// More faces than this say no more than the count beside them.
const FACES: usize = 5;
/// The space between the parts of a line.
const GAP: f32 = 10.0;
/// The height of a line.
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

impl Line<'_> {
    fn key(&self) -> String {
        match self {
            Line::Works(turn) => format!("crew-group-works-{}", turn.id),
            Line::Reads(_) => READS.to_owned(),
            Line::Waits(turn) => format!("crew-group-waits-{}", turn.id),
        }
    }
}

/// Who works, who reads and who waits, in that order.
fn lines<'a>(p: &Page, turns: &[&'a Turn]) -> Vec<Line<'a>> {
    let (reads, others): (Vec<&Turn>, Vec<&Turn>) = turns.iter().copied().partition(|turn| only_reads(p.s, p.room, turn));
    let (waits, works): (Vec<&Turn>, Vec<&Turn>) = others.into_iter().partition(|turn| turn.state == TurnState::Queued);
    let reads = (!reads.is_empty()).then_some(Line::Reads(reads));
    works.into_iter().map(Line::Works).chain(reads).chain(waits.into_iter().map(Line::Waits)).collect()
}

/// The lines that show while the rest is not open, and how many do not. Those who read always do: their
/// Stop is for all.
fn short(lines: Vec<Line<'_>>) -> (Vec<Line<'_>>, usize) {
    let has_reads = lines.iter().any(|line| matches!(line, Line::Reads(_)));
    let (all, mut left) = (lines.len(), MOST - usize::from(has_reads));
    let shown: Vec<Line> = lines
        .into_iter()
        .filter(|line| {
            let shows = matches!(line, Line::Reads(_)) || left > 0;
            left -= usize::from(shows && !matches!(line, Line::Reads(_)));
            shows
        })
        .collect();
    let more = all - shown.len();
    (shown, more)
}

fn more_key(p: &Page) -> String {
    format!("{ROW}-more-{}", p.group.id)
}

/// The block, and what of it goes again when somebody leaves.
pub(in crate::crew) fn view(p: &Page, turns: &[&Turn]) -> (El, Vec<Stand>) {
    let look = p.look();
    let all = lines(p, turns);
    let is_open = p.s.session.chat.reader.is_tool_open(&more_key(p));
    let is_long = all.len() > MOST + 1;
    let names = all.iter().filter_map(|line| match line {
        Line::Works(turn) | Line::Waits(turn) => Some(rune::text::advance(&turn.member_name, p.body(500.0)).ceil()),
        Line::Reads(_) => None,
    });
    let most = if p.phone { room_for_lines(p) * NAMES_PHONE } else { NAMES };
    let names = names.fold(0.0, f32::max).min(most);
    let (shown, more) = if is_long && !is_open { short(all) } else { (all, 0) };
    let stands = shown.iter().map(|line| Stand::row(&line.key())).collect();
    let rows = shown.iter().map(|line| {
        let drawn = match line {
            Line::Works(turn) => works(p, turn, names),
            Line::Reads(turns) => reads(p, turns),
            Line::Waits(turn) => waits(p, turn, names),
        };
        drawn.key(line.key())
    });
    let rows = col().grow(1.0).min_w(0.0).children(rows).children(is_long.then(|| rest(p, more)));
    (laid_out(p, rows, turns.iter().any(|turn| turn.state != TurnState::Queued)), stands)
}

/// The lines with the one mark that says whether anything goes on, and the room around them.
fn laid_out(p: &Page, rows: El, runs: bool) -> El {
    let look = p.look();
    let mark = if runs {
        ui::Spinner::new().size(SPINNER).decorative().build(p.t.colors.muted_foreground, false)
    } else {
        icon(&i::CLOCK, SPINNER).color(p.t.colors.muted_foreground).a11y_hidden()
    };
    let mark = row().key("mark").size(look.face(), line_high(p)).shrink_by(0.0).center().child(mark);
    let copy = if p.phone { talk::BETWEEN + talk::COPY_PHONE } else { 0.0 };
    let block = row().w_full().items_start();
    if look.code {
        // The mark is in the middle of the line with the next name, which is lower than a line here.
        let (over, under) = ((line_high(p) - sizes::FACE) / 2.0, sizes::ROW + if p.phone { 0.0 } else { sizes::OVER_ACTIONS + sizes::ACTIONS });
        let answer = sizes::FACE + sizes::ROW + look.prose().line_height + copy + over;
        let block = block.gap(sizes::BESIDE_FACE).min_h(answer).mt(-over);
        col().w_full().pt(sizes::ROW).pb(under).child(block.child(mark).child(rows))
    } else {
        // As high as an answer with one line, which takes the place, so that nothing moves then.
        block.gap(12.0).min_h(look.first_word() + copy).child(mark).child(rows)
    }
}

fn line_high(p: &Page) -> f32 {
    if p.phone { LINE_PHONE } else { LINE }
}

/// How wide a line is, once the window was laid out.
fn room_for_lines(p: &Page) -> f32 {
    let look = p.look();
    let talk = rune::memo::layout_size(&ui::chat::scroll_key(&p.talk)).map(|[width, _]| width).or_else(super::super::page::window_width);
    let beside = look.face() + if look.code { sizes::BESIDE_FACE } else { 12.0 };
    talk.map_or(look.column(), |talk| (talk - 2.0 * look.side()).min(look.column())) - beside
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

/// "Raka  reading Gmail…  1 min", and in Detailed the steps of it.
fn works(p: &Page, turn: &Turn, names: f32) -> El {
    let (what, since) = does(p, turn);
    // A turn that began in 1970 is a clock nobody set.
    let time = since.and_then(|since| so_far((crate::ids::now_ms() - since) as i64));
    let time = time.map(|time| text(time).key("time").font(p.look().time()).color(p.t.colors.muted_foreground).single_line().shrink_by(0.0));
    let is_held = super::held(p, turn).is_some();
    let words = quiet(p, what.clone()).key("does").grow(1.0);
    let words = if is_held { words.wrap_anywhere().max_lines(2) } else { words.single_line().truncate().help_when_truncated(what.clone()) };
    let out = line(p, person(p, turn, names)).role("status").label(format!("{} is {what}", turn.member_name)).child(words).children(time);
    // A turn that has its own row has them there.
    let here = p.detailed() && !p.reading.items.iter().any(|item| matches!(item, Item::Turn(one) if one.id == turn.id));
    let steps = if here { group_plan::work(p, turn) } else { None };
    col().w_full().child(out).children(steps.map(|steps| col().w_full().pl(FACE + GAP).pb(6.0).child(steps)))
}

/// What a teammate does, and since when.
fn does(p: &Page, turn: &Turn) -> (String, Option<f64>) {
    if let Some(side) = super::held(p, turn) {
        let side = if side == Side::Above { "above" } else { "below" };
        return (format!("writing, it shows after your answer {side}"), None);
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
    let stop = (!p.locked).then(|| stop(p, turns.iter().map(|turn| turn.id.clone()).collect()));
    let beside = faces_wide(who.len()) + GAP + stop.as_ref().map_or(0.0, |_| GAP + if p.phone { (TOUCH + GLYPH) / 2.0 } else { STOP_WIDE });
    let wide = room_for_lines(p) - beside;
    let fits = |who: &String| rune::text::advance(&format!("{who} {verb}"), p.body(500.0)) <= wide;
    // All names, or as much of them as is in one line.
    let called = [crew_hearing::who(&names), format!("{} teammates", names.len())].into_iter().find(fits);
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
        let button = if p.phone {
            Button::icon_only(&i::X, label.clone(), ButtonSize::IconLg).glyph(GLYPH).variant(ButtonVariant::Ghost).rest_ink(c.muted_foreground)
        } else {
            Button::new("Skip").variant(ButtonVariant::Ghost).size(ButtonSize::Xs)
        };
        at_end(p, super::pressed(p, turn, Act::Stop, button).label(label).key(format!("crew-group-skip-{}", turn.id)))
    });
    line(p, person(p, turn, names)).child(waiting_row::short(p, turn).grow(1.0)).children(skip)
}

/// "+3 more", or the way back.
fn rest(p: &Page, more: usize) -> El {
    let c = &p.t.colors;
    let key = more_key(p);
    let (words, glyph) = if more == 0 { ("Show less".to_owned(), &i::CHEVRON_UP) } else { (format!("+{more} more"), &i::CHEVRON_DOWN) };
    let label = if more == 0 { words.clone() } else { format!("Show {more} more at work") };
    let mark = row().size(FACE, FACE).shrink_by(0.0).center().child(icon(glyph, GLYPH).color(c.muted_foreground)).a11y_hidden();
    let high = if p.phone { TOUCH } else { LINE };
    row()
        .key(key.clone())
        .role("button")
        .label(label)
        .expanded(more == 0)
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .self_start()
        .h(high)
        .my((line_high(p) - high) / 2.0)
        .pr(8.0)
        .gap(GAP)
        .items_center()
        .radius(6.0)
        .hover(c.row_hover)
        .child(mark)
        .child(quiet(p, words).single_line())
        .on_press(move |s: &mut State| {
            s.session.chat.reader.toggle_tool(&key);
        })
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

fn stop(p: &Page, ids: Vec<String>) -> El {
    let group = p.group.id.clone();
    let button = if p.phone {
        let button = Button::icon_only(&ui::composer::view::STOP, "Stop them", ButtonSize::IconLg).glyph(GLYPH - 2.0);
        button.variant(ButtonVariant::Ghost).rest_ink(p.t.colors.muted_foreground)
    } else {
        Button::new("Stop").variant(ButtonVariant::Ghost).size(ButtonSize::Xs)
    };
    let sent = stops(&p.room.room, &ids);
    let is_busy = !sent.is_empty() && sent.iter().all(|payload| p.s.crew_ui.rooms.busy(Act::Stop.kind(), payload));
    let button = button.disabled(is_busy).build(p.t).label("Stop them").key(STOP);
    at_end(p, button).on_press(move |s: &mut State| s.stop_reading(&group, &ids))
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
