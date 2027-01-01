//! A job that a teammate goes on with, where others work for it too and where its card does not
//! show. What the teammate handed on stands in the card, as a plan card draws it, and nowhere else
//! in the talk. While the card is scrolled away, the row over the talk (`apart_row`) has a button
//! with the title and how far the job is, which leads back to it. A job of a group is told of in
//! that group alone.

use std::collections::{BTreeMap, BTreeSet};

use model::acp::queries::opens_turn;
use model::acp::types::Role;
use model::crew::CrewPage;
use model::crew_groups::CrewGroupView;
use model::crew_handoffs::by_chat_turn;
use model::crew_posts::turn_id;
use model::crew_rooms::{self, Item, Reading, Turn, TurnState};
use model::crew_works::{self as works, MANY};
use model::crew_works_told::{self as told, Stand};
use rune::{El, IntersectionEntry, IntersectionSpec, Tx, col, icon, row, text};
use theme::icons as i;
use troupe_protocol::ws::{CrewWork, CrewWorkPhase as Phase, CrewWorkState as Is};

use super::activity_state::PAGES;
use super::apart_row::{needs_you, pill};
use super::group_plan;
use super::group_transcript::Page;
use super::handoffs::own_room;
use super::remembered::has_turn;
use super::rooms::GroupRoom;
use super::talk::{self, Look};
use super::works_card::Card;
use crate::State;
use crate::ids::now_ms;

/// A job that was only just heard of, while its talk is on screen, is drawn there before its card can
/// say that it shows.
const DRAWN: f64 = 0.1;
/// How long a talk that was opened for a card may take to come on screen and to be read.
const COMES: f64 = 10.0;

/// Where a card stands. It decides whose jobs and hand-offs can be told of there.
#[derive(Clone, Copy)]
pub(super) enum Spot<'a> {
    /// A chat of a teammate, with the group it is for.
    Chat(Option<&'a str>),
    /// A group's conversation.
    Group(&'a Page<'a>),
}

impl<'a> Spot<'a> {
    pub fn chat(s: &'a State, chat: &str) -> Self {
        Self::Chat(s.crew.seat(chat).and_then(|seat| seat.place.group()))
    }

    pub fn group(self) -> Option<&'a str> {
        match self {
            Self::Chat(group) => group,
            Self::Group(page) => Some(&page.group.id),
        }
    }
}

/// The turn of this group that a job knows as `turn`, once it is read.
fn turn_in<'a>(room: &'a GroupRoom, work: &CrewWork, turn: &str) -> Option<&'a Turn> {
    let is_there = |t: &&Turn| t.chat_id.as_deref().is_some_and(|chat| works::is_in(work, chat));
    room.room.turns().find(|t| is_there(t) && t.chat_turn_id.as_deref() == Some(turn))
}

/// The answer a job began with, among the turns of its group that are here.
fn answer<'a>(room: &'a GroupRoom, work: &CrewWork) -> Option<&'a Turn> {
    turn_in(room, work, &work.turn_id)
}

/// Whether the card of a job in this group has what `turn` handed on.
fn has_rows(s: &State, room: &GroupRoom, reading: &Reading<'_>, turn: &Turn) -> bool {
    let chat = turn.chat_id.as_deref().zip(turn.chat_turn_id.as_deref());
    let work = chat.and_then(|(chat, own)| s.crew_ui.works.list.of_turn(chat, own));
    let here = work.is_some_and(|work| work.group_id == turn.group_id && answer(room, work).is_some());
    here && reading.plan(&turn.id).next().is_some()
}

pub(super) fn on_card(p: &Page, turn: &Turn) -> bool {
    has_rows(p.s, p.room, &p.reading, turn)
}

/// Leaves out the turns that did nothing but hand work on which a card has now.
pub(super) fn leave_out(s: &State, room: &GroupRoom, reading: &mut Reading<'_>) {
    if s.crew_ui.works.list.all().is_empty() {
        return;
    }
    let silent = |turn: &Turn| {
        let more = s.crew.detailed && (!room.steps(&turn.id).is_empty() || reading.asked(&turn.id).any(|asked| asked.state == TurnState::Refused));
        let says = turn.said().is_some() || turn.can_continue || !turn.looked_in.is_empty() || turn.reason.is_some();
        turn.state == TurnState::Done && !says && !more && !s.turn_shows(turn)
    };
    let turns = reading.items.iter().filter_map(|item| if let Item::Turn(turn) = item { Some(*turn) } else { None });
    let gone: BTreeSet<String> = turns.filter(|turn| silent(turn) && has_rows(s, room, reading, turn)).map(|turn| turn.id.clone()).collect();
    reading.items.retain(|item| !matches!(item, Item::Turn(turn) if gone.contains(&turn.id)));
}

/// Takes from what the turns of `chat` handed on, by the chat's turn id, all that a card in it has.
pub(super) fn leave_to_cards(s: &State, chat: &str, left: &mut BTreeMap<&str, Vec<&Turn>>) {
    let group = Spot::chat(s, chat).group();
    let said = s.session.chat.acp.messages.get(chat).map_or(&[][..], Vec::as_slice);
    for (turn, rows) in left {
        let work = s.crew_ui.works.list.of_turn(chat, turn);
        if work.is_some_and(|work| work.group_id.as_deref() == group && has_turn(said, &work.turn_id)) {
            rows.retain(|asked| asked.state == TurnState::Refused);
        }
    }
}

impl Card<'_> {
    /// What the teammate handed on for this job, in any of its rounds.
    pub(super) fn handed_on(&self) -> Option<El> {
        let work = self.work;
        let turns = self.s.crew_ui.works.list.turns_of(work);
        if let Spot::Group(p) = self.spot {
            let rows: Vec<&Turn> = turns.filter_map(|turn| turn_in(p.room, work, turn)).flat_map(|turn| p.reading.plan(&turn.id)).collect();
            return self.lines(p, &rows);
        }
        let room = self.s.crew_ui.rooms.group(&own_room(&work.member_id))?;
        let handed = by_chat_turn(room.room.turns(), &work.member_id);
        let rows = turns.filter_map(|turn| handed.get(turn)).flatten().copied();
        let rows: Vec<&Turn> = rows.filter(|asked| asked.state != TurnState::Refused).collect();
        let held = CrewGroupView::new(own_room(&work.member_id), self.name.to_owned(), Vec::new());
        self.lines(&Page::own(self.s, self.look.t, &held, room, self.look.phone), &rows)
    }

    fn lines(&self, p: &Page, rows: &[&Turn]) -> Option<El> {
        if rows.is_empty() {
            return None;
        }
        let many = rows.len() > MANY;
        let (done, shown): (Vec<&Turn>, Vec<&Turn>) = rows.iter().copied().partition(|asked| many && group_plan::is_done(p, asked));
        let mut out = group_plan::plan_rows(p, &shown, true);
        if !done.is_empty() {
            let key = self.key("handed-on");
            let open = self.s.session.chat.reader.is_tool_open(&key);
            out.push(self.done(key, format!("{} done by others", done.len()), open));
            out.extend(open.then(|| group_plan::plan_rows(p, &done, true)).into_iter().flatten());
        }
        let label = format!("What {} asked for", self.name);
        Some(col().key("handed-on").role("list").label(label).w_full().children(group_plan::lined(p, out)))
    }
}

/// The way to a card that the person asked for.
struct Way {
    id: String,
    /// How many older pages it asked for.
    pages: u32,
    /// Until when it waits for the talk. None before the first look.
    until: Option<f64>,
    /// The answer is in the talk, which has drawn it by now, and the card with it.
    drawn: bool,
    /// The talk was sent there, and has drawn that.
    there: bool,
}

/// What the row over a talk knows of the cards in it.
#[derive(Default)]
pub(crate) struct RowUi {
    /// The talks and the cards that show, also in part, by their keys. No page is drawn from this.
    on_screen: BTreeSet<String>,
    /// The jobs whose talk was here to be read at the last look. A talk that comes on screen has
    /// their cards in it from its first drawing on.
    known: BTreeSet<String>,
    /// Since when a job on screen has not had its card in view.
    hidden: BTreeMap<String, f64>,
    /// The jobs that have a button.
    away: BTreeSet<String>,
    way: Option<Way>,
}

impl RowUi {
    /// Show the card of the job `id`, once its talk is on screen and read that far.
    pub(super) fn go(&mut self, id: String) {
        self.way = Some(Way { id, pages: 0, until: None, drawn: false, there: false });
    }

    /// Whether a talk goes to a card.
    pub(super) fn goes(&self) -> bool {
        self.way.is_some()
    }
}

pub(super) fn card_key(id: &str) -> String {
    format!("crew-work-{id}")
}

/// The talk a job is told of in: its group's, or the teammate's own chat.
fn talk_of(work: &CrewWork) -> String {
    work.group_id.as_deref().map_or_else(|| work.chat_id.clone(), crew_rooms::scope)
}

/// `el`, which is a talk or the card `key` names, says when it comes into view and leaves it.
pub(crate) fn watched(el: El, key: String) -> El {
    let gone = key.clone();
    let seen = |s: &mut State, key: &str, shows: bool, tx: &mut Tx| {
        let on_screen = &mut s.crew_ui.works.row.on_screen;
        let changed = if shows { on_screen.insert(key.to_owned()) } else { on_screen.remove(key) };
        // What follows from it is for the tick, so that the row comes and the talk scrolls at once.
        tx.live_only();
        if changed {
            tx.request_poll();
        }
    };
    el.on_intersection(IntersectionSpec::new(), move |s: &mut State, at: IntersectionEntry, tx: &mut Tx| seen(s, &key, at.is_intersecting, tx))
        .on_unmount(move |s: &mut State, tx: &mut Tx| seen(s, &gone, false, tx))
}

/// The jobs of `talk` whose card is scrolled away.
pub(super) fn away<'a>(s: &'a State, talk: &'a str) -> impl Iterator<Item = &'a CrewWork> {
    let ui = &s.crew_ui.works;
    ui.list.all().iter().filter(move |work| ui.row.away.contains(&work.id) && talk_of(work) == talk)
}

/// A button for each of them. The row goes to the first that needs the person, unless it goes to
/// another button already.
pub(super) fn buttons(s: &State, look: Look, talk: &str, mut goes: bool) -> Vec<El> {
    away(s, talk)
        .map(|work| {
            let waits = needs_answer(work);
            let first = waits && !goes;
            goes |= waits;
            button(s, look, work, first)
        })
        .collect()
}

/// Whether the job stands still until the person does something, as Today counts it.
fn needs_answer(work: &CrewWork) -> bool {
    works::needs_you(work) || told::stand(work, false, now_ms() as i64) == Stand::NeedsYou
}

fn button(s: &State, look: Look, work: &CrewWork, first: bool) -> El {
    let c = &look.t.colors;
    let key = format!("crew-apart-work-{}", work.id);
    let runs = work.state == Is::Working
        && match work.phase {
            Some(Phase::Round | Phase::LastLook) => true,
            None => !super::routine_parts::held(s, &work.member_id, now_ms() as i64),
            _ => false,
        };
    let (state, lead) = if needs_answer(work) {
        (", needs you", needs_you(look, first.then(|| key.clone())))
    } else if runs && super::today::link_live(s) {
        (", working", talk::spinner(look))
    } else {
        ("", icon(&i::LIST_CHECKS, 14.0).color(c.muted_foreground).a11y_hidden())
    };
    let words = |words: String| text(words).font(look.small(400.0)).color(c.secondary_foreground).single_line();
    let count = works::count(work);
    let label = count.as_ref().map_or_else(|| work.goal.clone(), |count| format!("{}, {count}", work.goal));
    let title = words(work.goal.clone()).key("title").truncate().max_w(if look.phone { 180.0 } else { 240.0 });
    let count = count.map(|count| words(format!("\u{b7} {count}")).shrink_by(0.0));
    let words = row().gap(4.0).items_center().child(title).children(count);
    let id = work.id.clone();
    pill(look, key, format!("{label}{state}. Show it"), lead, words)
        .on_press(move |s: &mut State| s.crew_ui.works.row.go(id.clone()))
}

/// The row in Code's transcript that the card under the answer of `turn` is a part of.
fn code_row(s: &State, chat: &str, turn: &str) -> Option<String> {
    let said = s.session.chat.acp.messages.get(chat)?;
    let at = said.iter().position(|m| turn_id(&m.id).as_deref() == Some(turn))?;
    let answer = said[at + 1..].iter().take_while(|m| !opens_turn(m));
    let words = answer.filter(|m| m.role != Role::User && model::crew::simple_message(&m.role) && !ui::chat::timeline::message_text(m).trim().is_empty());
    Some(words.last().unwrap_or(&said[at]).id.clone())
}

impl State {
    /// Whether a teammate's chat in view has the card of a job, whose rows the hand-offs are.
    pub(super) fn job_in_view(&self) -> bool {
        let mut jobs = self.crew_ui.works.list.all().iter().filter(|work| work.group_id.is_none() && !works::is_line(work)).peekable();
        jobs.peek().is_some() && {
            let viewing = self.viewing();
            jobs.any(|work| viewing.contains(&work.chat_id))
        }
    }

    /// Which jobs have a button over their talk. True when that changed.
    pub(super) fn crew_works_away(&mut self, tx: &mut Tx) -> bool {
        let now = self.now;
        let (loaded, rooms) = (&self.session.chat.loaded, &self.crew_ui.rooms);
        let is_read = |work: &&CrewWork| match &work.group_id {
            Some(id) => rooms.group(id).is_some_and(|group| group.room.loaded),
            None => loaded.contains(&work.chat_id),
        };
        let ui = &mut self.crew_ui.works;
        let known: BTreeSet<String> = ui.list.all().iter().filter(is_read).map(|work| work.id.clone()).collect();
        let on_screen = &ui.row.on_screen;
        let is_away = |work: &&CrewWork| {
            works::is_begun(work) && known.contains(&work.id) && on_screen.contains(&talk_of(work)) && !on_screen.contains(&card_key(&work.id))
        };
        let since = |work: &CrewWork| {
            let new = if ui.row.known.contains(&work.id) { f64::NEG_INFINITY } else { now };
            ui.row.hidden.get(&work.id).copied().unwrap_or(new)
        };
        let hidden: BTreeMap<String, f64> = ui.list.all().iter().filter(is_away).map(|work| (work.id.clone(), since(work))).collect();
        let away: BTreeSet<String> = hidden.iter().filter(|(_, since)| *since + DRAWN <= now).map(|(id, _)| id.clone()).collect();
        if let Some(at) = hidden.values().map(|since| since + DRAWN).filter(|at| *at > now).reduce(f64::min) {
            tx.wake_at(at);
        }
        ui.row.hidden = hidden;
        ui.row.known = known;
        let changed = away != ui.row.away;
        ui.row.away = away;
        changed
    }

    /// Whether the talk of `work` is what the person has open now, or what opens for them.
    fn talk_is_open(&self, work: &CrewWork) -> bool {
        if let Some(group) = &work.group_id {
            return self.groups_on_screen().contains(group) || (!self.in_crew() && !self.workspace_settled());
        }
        if self.viewing().contains(&work.chat_id) {
            return true;
        }
        if !self.in_crew() {
            return self.code_shows_member(&work.member_id);
        }
        matches!(&self.crew.crew_page, CrewPage::Member { id } if *id == work.member_id)
    }

    /// Goes to the card of the job that was pressed in a row of it, once the talk is on screen and
    /// its answer is read. True when it moved.
    pub(crate) fn crew_work_way_tick(&mut self, tx: &mut Tx) -> bool {
        let Some(way) = self.crew_ui.works.row.way.take() else { return false };
        if way.there {
            return true;
        }
        let Some(work) = self.crew_ui.works.list.get(&way.id) else { return false };
        // They went on to another page.
        if !self.talk_is_open(work) {
            return false;
        }
        let (talk, group) = (talk_of(work), work.group_id.clone());
        let row = match &group {
            Some(id) => self.crew_ui.rooms.group(id).and_then(|room| answer(room, work)).map(|turn| turn.id.clone()),
            None => code_row(self, &talk, &work.turn_id),
        };
        let is_read = match &group {
            Some(id) => self.crew_ui.rooms.group(id).is_some_and(|room| room.room.loaded),
            None => self.session.chat.loaded.contains(&talk),
        };
        let head = if works::is_line(work) { card_key(&way.id) } else { format!("{}/head", card_key(&way.id)) };
        if !self.crew_ui.works.row.on_screen.contains(&talk) || (row.is_none() && !is_read) {
            let until = way.until.unwrap_or(self.now + COMES);
            if self.now < until {
                if way.until.is_none() {
                    tx.wake_at(until);
                }
                self.crew_ui.works.row.way = Some(Way { until: Some(until), ..way });
            } else {
                // The page itself says what it waits for.
                log::info!("[crew.works] the talk of {} did not open in time", way.id);
            }
            return false;
        }
        let scroller = ui::chat::scroll_key(&talk);
        // Who stands at the end and sees it there stays there, so that the talk goes on following
        // what is written.
        let follows = !self.session.chat.reader.is_away(&talk);
        let show = |tx: &mut Tx, key: String| {
            if follows {
                tx.scroll_center_unless_visible_in_instant(scroller.clone(), key);
            } else {
                tx.scroll_center_in_instant(scroller.clone(), key);
            }
        };
        if let Some(row) = row {
            if way.drawn {
                // The head, since a long card in the middle would have its title over the top.
                show(tx, head);
                // Rows that are far away are laid out as long as there is a way.
                self.crew_ui.works.row.way = Some(Way { there: true, ..way });
                tx.wake_at(self.now);
                return true;
            }
            // Code draws only the rows near what shows.
            if group.is_none() && !self.in_crew() {
                show(tx, row);
            }
            self.crew_ui.works.row.way = Some(Way { drawn: true, ..way });
            tx.wake_at(self.now);
            return true;
        }
        let acp = &self.session.chat.acp;
        // A page that did not come before the press is asked for again.
        let pages = if group.is_some() { PAGES } else { self.pages_back(&talk) };
        let more = way.pages < pages
            && self.session.status == client::link::Status::Live
            && match group.as_deref().map(|id| self.crew_ui.rooms.group(id)) {
                Some(room) => room.is_some_and(|room| room.room.has_more && (way.pages == 0 || !room.older_failed)),
                None => acp.history_cut(&talk) && (way.pages == 0 || !acp.older_failed(&talk)),
            };
        if !more {
            log::info!("[crew.works] the answer of {} could not be read", way.id);
            self.toast_error("Could not go there", "The messages before these did not load. Try again.");
            return true;
        }
        let asked = match group {
            Some(id) => self.read_older_messages(&id),
            None if self.session.chat.acp.loading_older(&talk) => false,
            None => {
                self.acp_step(model::acp::Event::LoadOlderMessages(talk, 100));
                true
            }
        };
        self.crew_ui.works.row.way = Some(Way { pages: way.pages + u32::from(asked), ..way });
        asked
    }
}

#[cfg(test)]
#[path = "works_group_tests.rs"]
mod tests;
