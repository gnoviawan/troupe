//! A routine that a teammate suggested, where they did it: a card under that answer in every kind of
//! chat, and a row on Today. Once it is answered the card says so in the same place for as long as the
//! page is open, and is one quiet line the next time.

use std::collections::{BTreeMap, BTreeSet};

use model::crew::CrewMemberView;
use model::crew_remembered::stands_under;
use model::crew_rooms::Turn;
use model::crew_routines::{CrewRoutine, Routines, RunStatus};
use rune::{El, col, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::{Button, ButtonSize, ButtonVariant};

use super::local_time;
use super::member_view;
use super::routine_parts::{held, when_words};
use super::routines::RoutinesUi;
use super::talk::Look;
use crate::ids::now_ms;
use crate::{Route, State};

const GONE: &str = "This suggestion isn't open any more.";
const SAID_NO: &str = "You said no to this.";
/// The words of the quiet line start here, as those of what a teammate remembered do.
const INDENT: f32 = 20.0;

/// What one page shows of the suggestions, in the order they came to it. One that was answered stays
/// where it stood until the page is left.
#[derive(Default)]
struct Kept {
    /// Each as it was while it last waited.
    rows: Vec<CrewRoutine>,
    /// How high each row was while it waited.
    heights: BTreeMap<String, f32>,
}

#[derive(Default)]
pub(crate) struct SuggestedUi {
    talk: Kept,
    today: Kept,
    /// Those the person said no to here, for as long as a page shows them.
    declined: BTreeSet<String>,
}

impl SuggestedUi {
    pub(super) fn said_no(&mut self, id: &str) {
        self.declined.insert(id.to_owned());
    }

    /// What is said of one that is not there any more.
    fn gone(&self, id: &str) -> String {
        let words = if self.declined.contains(id) { SAID_NO } else { GONE };
        words.to_owned()
    }
}

/// A suggestion as it stood, and the routine as it is.
struct Row<'a> {
    was: &'a CrewRoutine,
    now: Option<&'a CrewRoutine>,
}

impl Row<'_> {
    fn waits(&self) -> bool {
        self.now.is_some_and(|routine| routine.proposed)
    }

    /// One that waits may have been suggested again since, under a newer answer.
    fn latest(&self) -> &CrewRoutine {
        self.now.filter(|routine| routine.proposed).unwrap_or(self.was)
    }
}

impl Kept {
    /// Take in what waits `here`, and let go of what is not here any more.
    fn follow(&mut self, list: &Routines, here: impl Fn(&CrewRoutine) -> bool) {
        for routine in list.all().iter().filter(|routine| routine.proposed) {
            match self.rows.iter_mut().find(|kept| kept.id == routine.id) {
                Some(kept) if *kept == *routine => {}
                Some(kept) => *kept = routine.clone(),
                None if here(routine) => self.rows.push(routine.clone()),
                None => {}
            }
        }
        self.rows.retain(|kept| here(kept));
        self.heights.retain(|id, _| self.rows.iter().any(|kept| kept.id == *id));
    }

    fn has(&self, id: &str) -> bool {
        self.rows.iter().any(|kept| kept.id == id)
    }

    fn rows<'a>(&'a self, list: &'a Routines, here: impl Fn(&CrewRoutine) -> bool) -> Vec<Row<'a>> {
        let kept = self.rows.iter().map(|was| Row { was, now: list.get(&was.id) });
        let new = list.all().iter().filter(|routine| !self.has(&routine.id));
        let new = new.map(|routine| Row { was: routine, now: Some(routine) });
        kept.chain(new).filter(|row| here(row.latest())).collect()
    }

    /// The least height of a row: what was answered is as high as it was while it waited.
    fn height(&self, row: &Row, least: f32) -> f32 {
        self.heights.get(&row.was.id).copied().filter(|_| !row.waits()).unwrap_or(0.0).max(least)
    }
}

fn chat_of(routine: &CrewRoutine) -> Option<&str> {
    routine.from.as_ref()?.chat_id.as_deref()
}

fn is_under(routine: &CrewRoutine, chat: &str, turn: &str, placed: impl Fn(&str) -> bool) -> bool {
    routine.from.as_ref().is_some_and(|from| stands_under(from, chat, turn, placed))
}

impl State {
    /// Whether a member's chat or a group is on screen, in either workspace.
    pub(super) fn crew_talk_on(&self) -> bool {
        let drawn = self.session.chat.drawn.borrow().iter().any(|chat| self.crew.seat(chat).is_some());
        drawn || !self.groups_on_screen().is_empty()
    }

    /// Whether the answers of the member's chat `chat` are on screen, by themselves or in a group.
    pub(super) fn answers_on_screen(&self, chat: &str) -> bool {
        let of_group = |id: &String| {
            let room = self.crew_ui.rooms.group(id);
            room.is_some_and(|room| room.room.turns().any(|turn| turn.chat_id.as_deref() == Some(chat)))
        };
        self.session.chat.drawn.borrow().iter().any(|drawn| drawn == chat) || self.groups_on_screen().iter().any(of_group)
    }

    /// Whether the routine that is open belongs to an answer on screen, so that it stays over it in
    /// Code.
    pub(super) fn routine_over_its_answer(&self) -> bool {
        let ui = &self.crew_ui.routines;
        let edited = ui.dialog.as_ref().and_then(|draft| draft.routine.as_deref());
        let open = edited.into_iter().chain(ui.panel.as_deref()).filter_map(|id| ui.list.get(id));
        open.filter_map(chat_of).any(|chat| self.answers_on_screen(chat))
    }

    pub(crate) fn crew_suggested_tick(&mut self) {
        let ui = &self.crew_ui.routines;
        let waits = ui.list.all().iter().filter(|routine| routine.proposed);
        let chats = waits.chain(&ui.suggested.talk.rows).filter_map(chat_of);
        let shown: BTreeSet<String> = chats.filter(|chat| self.answers_on_screen(chat)).map(str::to_owned).collect();
        let today = self.on_today();
        let RoutinesUi { list, suggested, .. } = &mut self.crew_ui.routines;
        suggested.talk.follow(list, |routine| chat_of(routine).is_some_and(|chat| shown.contains(chat)));
        suggested.today.follow(list, |_| today);
        let SuggestedUi { talk, today, declined } = suggested;
        declined.retain(|id| talk.has(id) || today.has(id));
    }

    /// Whether a turn of a group suggested something: then it has a place of its own there.
    pub(super) fn turn_suggested(&self, turn: &Turn) -> bool {
        let Some((chat, own)) = turn.chat_id.as_deref().zip(turn.chat_turn_id.as_deref()) else { return false };
        let ui = &self.crew_ui.routines;
        !ui.suggested.talk.rows(&ui.list, |routine| is_under(routine, chat, own, |_| true)).is_empty()
    }
}

/// What a routine that was suggested does now, after "is": "on, next run tomorrow 08:00".
fn standing(s: &State, routine: &CrewRoutine) -> String {
    let now = now_ms() as i64;
    if routine.spent(now) {
        let ran = routine.last_run.as_ref().is_some_and(|run| run.status == RunStatus::Succeeded);
        let how = if ran { "done" } else { "over" };
        return how.to_owned();
    }
    if !s.crew_ui.routines.switch_on(routine) {
        return "paused".to_owned();
    }
    if let Some(member) = s.crew.members.iter().find(|m| m.id == routine.member_id && m.paused) {
        return format!("on, but {} is paused", member.name);
    }
    if held(s, &routine.member_id, now) {
        return "on, but your crew is paused".to_owned();
    }
    // The next one of what an app starts is only its next check.
    let slots = routine.next_run_at.iter().chain(&routine.upcoming).copied();
    match slots.filter(|at| *at > now && !routine.is_event()).min() {
        Some(at) => {
            let slot = local_time::slot(at, now).replace("Today", "today").replace("Tomorrow", "tomorrow");
            format!("on, next run {slot}")
        }
        None => "on".to_owned(),
    }
}

/// What became of a suggestion that was answered.
fn became(s: &State, row: &Row) -> String {
    match row.now {
        Some(routine) => format!("{} is {}", routine.name, standing(s, routine)),
        None => s.crew_ui.routines.suggested.gone(&row.was.id),
    }
}

/// The button of a row: to answer while it waits, then to see the routine. None on a device that may
/// only look, and in a chat's own window, which has no dialogs of the crew.
fn button(s: &State, t: &'static Tokens, row: &Row, phone: bool) -> Option<El> {
    let routine = row.now?;
    if matches!(s.route, Route::ThreadWindow(_)) || row.waits() && s.routines_locked() {
        return None;
    }
    let (id, name) = (routine.id.clone(), &routine.name);
    let (words, slug, variant) =
        if row.waits() { ("Check it", "check", ButtonVariant::Secondary) } else { ("Open", "open", ButtonVariant::Ghost) };
    let out = Button::new(words)
        .variant(variant)
        .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
        .build(t)
        .label(format!("{words}: {name}"))
        .shrink_by(0.0)
        .key(format!("crew-suggested-{slug}-{id}"))
        .on_press(move |s: &mut State| s.open_routine(&id));
    // A finger on a desktop window needs the same room as on a phone.
    Some(if phone || ui::pointer::coarse() { out.min_h(44.0) } else { out })
}

fn glyph(t: &'static Tokens, routine: &CrewRoutine, side: f32) -> El {
    let glyph = if routine.is_event() { &i::INBOX } else { &i::CALENDAR_CLOCK };
    icon(glyph, side).color(t.colors.muted_foreground).a11y_hidden()
}

/// What the turn with the chat's own id `turn` suggested, for under its answer. None when there is
/// nothing left to say.
pub(super) fn under(s: &State, look: Look, chat: &str, turn: &str, placed: impl Fn(&str) -> bool) -> Option<El> {
    let ui = &s.crew_ui.routines;
    let kept = &ui.suggested.talk;
    let rows = kept.rows(&ui.list, |routine| is_under(routine, chat, turn, &placed));
    if rows.is_empty() {
        return None;
    }
    let key = format!("crew-suggested-{chat}-{turn}");
    if !rows.iter().any(|row| row.waits() || kept.has(&row.was.id)) {
        return Some(col().key(key).w_full().children(rows.iter().map(|row| line(s, look, row)).collect::<Vec<_>>()));
    }
    let c = &look.t.colors;
    let mut out = col()
        .key(key)
        .role("list")
        .label("Suggested routines")
        .w_full()
        .radius(10.0)
        .fill(c.card)
        .border(1.0, c.border);
    for (n, row) in rows.iter().enumerate() {
        let one = card_row(s, look, kept, row);
        out = out.child(if n == 0 { one } else { one.border_sides([1.0, 0.0, 0.0, 0.0], c.border) });
    }
    Some(out)
}

fn card_row(s: &State, look: Look, kept: &Kept, row_of: &Row) -> El {
    let c = &look.t.colors;
    let waits = row_of.waits();
    let routine = row_of.now.unwrap_or(row_of.was);
    let id = routine.id.clone();
    let said = match row_of.now {
        Some(routine) if waits => when_words(routine),
        Some(routine) => capital(&standing(s, routine)),
        None => s.crew_ui.routines.suggested.gone(&id),
    };
    let name = text(routine.name.clone())
        .font(look.body(400.0))
        .color(if waits { c.foreground } else { c.muted_foreground })
        .wrap_anywhere();
    let mut said = text(said).key("said").font(look.small(400.0)).color(c.muted_foreground).wrap_anywhere();
    if !waits {
        said = said.color(c.secondary_foreground).role("status");
    }
    let out = row()
        .key(format!("crew-suggested-row-{id}"))
        .role("listitem")
        .w_full()
        .min_h(kept.height(row_of, if look.phone { 60.0 } else { 52.0 }))
        .px(12.0)
        .py(8.0)
        .gap(10.0)
        .items_center()
        .child(row().shrink_by(0.0).child(glyph(look.t, routine, 16.0)))
        .child(col().key("words").grow(1.0).min_w(0.0).gap(2.0).child(name).child(said))
        .children(button(s, look.t, row_of, look.phone));
    if !waits {
        return out;
    }
    out.on_layout_tx(move |s: &mut State, [_, _, _, h], tx| {
        s.crew_ui.routines.suggested.talk.heights.insert(id.clone(), h);
        tx.live_only();
    })
}

fn capital(words: &str) -> String {
    let mut chars = words.chars();
    chars.next().map_or_else(String::new, |first| first.to_uppercase().chain(chars).collect())
}

/// A routine that was turned on some time ago, in one line that opens it.
fn line(s: &State, look: Look, row_of: &Row) -> El {
    let c = &look.t.colors;
    let id = row_of.was.id.clone();
    let words = became(s, row_of);
    let label = text(words.clone()).font(look.small(400.0)).color(c.muted_foreground).wrap_anywhere().min_w(0.0).shrink();
    let mark = row().shrink_by(0.0).w(INDENT).items_center().child(glyph(look.t, row_of.was, 14.0));
    let line = row()
        .key(format!("crew-suggested-line-{id}"))
        .min_w(0.0)
        .shrink()
        .min_h(if look.phone { 44.0 } else { 28.0 })
        .items_center()
        .child(mark)
        .child(label);
    if matches!(s.route, Route::ThreadWindow(_)) {
        return row().w_full().child(line);
    }
    let more = icon(&i::CHEVRON_RIGHT, 14.0).color(c.muted_foreground).a11y_hidden();
    let line = line
        .role("button")
        .label(format!("{words}. Open it"))
        .focusable(true)
        .focus_ring(2.0, 2.0, c.focus_ring)
        .radius(6.0)
        .hover(c.row_hover)
        .child(row().shrink_by(0.0).pl(2.0).child(more))
        .on_press(move |s: &mut State| s.open_routine(&id));
    row().w_full().child(line)
}

/// The suggestions on Today, under what the crew could do without asking. None while there are none.
pub(super) fn section(s: &State, t: &'static Tokens, phone: bool) -> Option<El> {
    let ui = &s.crew_ui.routines;
    let member = |routine: &CrewRoutine| s.crew.members.iter().find(|m| m.id == routine.member_id);
    let rows = ui.suggested.today.rows(&ui.list, |routine| routine.proposed);
    let rows: Vec<El> =
        rows.iter().filter_map(|row| Some(today_row(s, Look { t, phone }, row, member(row.latest())?))).collect();
    if rows.is_empty() {
        return None;
    }
    let out = col().key("crew-suggestions").role("region").label("Routines your crew suggests");
    Some(out.w_full().gap(8.0).children(rows))
}

/// The look of a row of `today_offers`.
fn today_row(s: &State, look: Look, row_of: &Row, m: &CrewMemberView) -> El {
    let (c, phone) = (&look.t.colors, look.phone);
    let waits = row_of.waits();
    let id = row_of.was.id.clone();
    let ask = format!("{} suggests a routine", m.name);
    let title = text(ask.clone())
        .font(look.body(400.0))
        .color(if waits { c.foreground } else { c.muted_foreground })
        .wrap_anywhere();
    let said = match row_of.now {
        Some(routine) if waits => format!("{} · {}", routine.name, when_words(routine)),
        _ => became(s, row_of),
    };
    let mut said = text(said).key("said").font(look.small(400.0)).color(c.muted_foreground).wrap_anywhere().pt(2.0);
    if !waits {
        said = said.color(c.secondary_foreground).role("status");
    }
    let words = col().key("words").grow(1.0).min_w(0.0).child(title).child(said);
    let face = member_view::avatar(s, m, if phone { 28.0 } else { 24.0 }, ui::crew_face::Motion::Still);
    let press = button(s, look.t, row_of, phone);
    // Once it is answered its words are longer and its button is small. Beside each other they
    // need no more height than while it waited.
    let stacked = phone && waits;
    let out = if stacked { col().gap(12.0) } else { row().gap(12.0).items_center() };
    let out = if phone { out.px(12.0).py(12.0) } else { out.pl(12.0).pr(10.0).py(10.0) };
    let out = out
        .key(format!("crew-suggestion-{id}"))
        .role("group")
        .label(ask)
        .w_full()
        .min_h(s.crew_ui.routines.suggested.today.height(row_of, 52.0))
        .radius(10.0)
        .fill(c.card)
        .border(0.5, c.border);
    let out = if stacked {
        let head = row().w_full().gap(12.0).items_start().child(face).child(words);
        out.child(head).children(press.map(|press| row().w_full().child(press.grow(1.0))))
    } else {
        out.child(face).child(words).children(press)
    };
    if !waits {
        return out;
    }
    out.on_layout_tx(move |s: &mut State, [_, _, _, h], tx| {
        s.crew_ui.routines.suggested.today.heights.insert(id.clone(), h);
        tx.live_only();
    })
}
