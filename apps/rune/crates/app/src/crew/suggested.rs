//! A routine that a teammate suggested, where they did it: a card under that answer in every kind of
//! chat, and a row on Today. Once it is answered the card says so in the same place for as long as the
//! page is open, and is one quiet line the next time.

use std::collections::{BTreeMap, BTreeSet};

use model::crew_remembered::stands_under;
use model::crew_rooms::Turn;
use model::crew_routines::{CrewRoutine, Routines, RunStatus};
use rune::{El, col, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use super::local_time;
use super::offer_rows::{self, Offered};
use super::routine_app::watch;
use super::routine_parts::when_words;
use super::routines::RoutinesUi;
use super::routines::whose::{self, Owner};
use super::talk::Look;
use crate::ids::now_ms;
use crate::{Route, State};

const GONE: &str = "This suggestion isn't open any more.";
const SAID_NO: &str = "You said no to this.";
/// The words of the quiet line start here, as those of what a teammate remembered do.
const INDENT: f32 = super::remembered::INDENT;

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

    /// What was answered is as high as it was while it waited.
    fn height(&self, row: &Row) -> f32 {
        self.heights.get(&row.was.id).copied().filter(|_| !row.waits()).unwrap_or(0.0)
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

    /// Whether the words of `session` left the screen, so that what was opened from them closes. `shown`
    /// is the chat of the tab in front. Crew has its talks in no tab, and a group shows the words of
    /// chats that are not open.
    pub(crate) fn words_are_gone(&self, session: Option<&String>, shown: Option<&String>) -> bool {
        session != shown && !session.is_some_and(|id| self.crew.seat(id).is_some() && self.answers_on_screen(id))
    }

    /// Whether the routine that is open belongs to an answer or to a group on screen, so that it stays
    /// over it in Code.
    pub(super) fn routine_over_its_answer(&self) -> bool {
        let ui = &self.crew_ui.routines;
        if self.routine_over_its_group() {
            return true;
        }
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
    if routine.is_over() {
        return "done watching".to_owned();
    }
    if routine.spent(now) {
        let ran = routine.last_run.as_ref().is_some_and(|run| run.status == RunStatus::Succeeded);
        let how = if ran { "done" } else { "over" };
        return how.to_owned();
    }
    if !s.crew_ui.routines.switch_on(routine) {
        return "paused".to_owned();
    }
    if let Some(why) = whose::still(s, routine, now) {
        return format!("on, but {}", why.words());
    }
    match routine.slots(now).first() {
        Some(at) => {
            let slot = local_time::slot(*at, now).replace("Today", "today").replace("Tomorrow", "tomorrow");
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
fn button(s: &State, look: Look, row: &Row) -> Option<El> {
    let routine = row.now?;
    if matches!(s.route, Route::ThreadWindow(_)) || row.waits() && s.routines_locked() {
        return None;
    }
    let id = routine.id.clone();
    let slug = if row.waits() { "check" } else { "open" };
    let out = offer_rows::button(look, row.waits(), &routine.name, format!("crew-suggested-{slug}-{id}"));
    Some(out.on_press(move |s: &mut State| s.open_routine(&id)))
}

fn glyph(t: &'static Tokens, routine: &CrewRoutine, side: f32) -> El {
    icon(watch::glyph(routine), side).color(t.colors.muted_foreground).a11y_hidden()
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
    let rows = rows.iter().map(|row| card_row(s, look, kept, row)).collect();
    Some(offer_rows::card(look, key, "Suggested routines", rows))
}

fn card_row(s: &State, look: Look, kept: &Kept, row: &Row) -> El {
    let waits = row.waits();
    let routine = row.now.unwrap_or(row.was);
    let id = routine.id.clone();
    // In a teammate's own chat, and beside one that is for the teammate alone.
    let group = Owner::of(s, &routine.whose).and_then(Owner::group).map(|group| format!(" · for {}", group.name)).unwrap_or_default();
    let said = match row.now {
        Some(routine) if waits => when_words(routine) + &group,
        Some(routine) => capital(&standing(s, routine)),
        None => s.crew_ui.routines.suggested.gone(&id),
    };
    let offered = Offered {
        key: format!("crew-suggested-row-{id}"),
        title: routine.name.clone(),
        said: vec![said],
        waits,
        height: kept.height(row),
        press: button(s, look, row),
    };
    let out = offer_rows::in_card(look, glyph(look.t, routine, 16.0), offered);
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
    let rows = ui.suggested.today.rows(&ui.list, |routine| routine.proposed);
    let rows: Vec<El> =
        rows.iter().filter_map(|row| Some(today_row(s, Look::new(t, phone), row, Owner::of(s, &row.latest().whose)?))).collect();
    if rows.is_empty() {
        return None;
    }
    let out = col().key("crew-suggestions").role("region").label("Routines your crew suggests");
    Some(out.w_full().gap(8.0).children(rows))
}

fn today_row(s: &State, look: Look, row: &Row, owner: Owner) -> El {
    let waits = row.waits();
    let id = row.was.id.clone();
    let said = match row.now {
        Some(routine) if waits => format!("{} · {}", routine.name, when_words(routine)),
        _ => became(s, row),
    };
    let title = match owner {
        Owner::Member(member) => format!("{} suggests a routine", member.name),
        Owner::Group(group) => format!("A routine for {}", group.name),
    };
    let offered = Offered {
        key: format!("crew-suggestion-{id}"),
        title,
        said: vec![said],
        waits,
        height: s.crew_ui.routines.suggested.today.height(row),
        press: button(s, look, row),
    };
    let face = owner.face(s, if look.phone { 28.0 } else { 24.0 }, look.t.colors.background);
    let out = offer_rows::on_today(look, face, offered);
    if !waits {
        return out;
    }
    out.on_layout_tx(move |s: &mut State, [_, _, _, h], tx| {
        s.crew_ui.routines.suggested.today.heights.insert(id.clone(), h);
        tx.live_only();
    })
}
