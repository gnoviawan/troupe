//! The files a teammate made, under the answer that handed them over. The host looks at what a turn
//! made once it is over and tells (the `made` scope). `view` draws a row, `open` does what is
//! pressed there, `pictures` has the small pictures.
//!
//! The end of a turn is told before the look at it. So that the end of an answer and its rows come in
//! one frame, an answer that ended here goes on for a moment more: until the host says that it looked,
//! and never longer than [`WAIT`].

#[path = "made_folds.rs"]
mod folds;
#[path = "made_open.rs"]
mod open;
#[path = "made_pictures.rs"]
mod pictures;
#[path = "made_view.rs"]
mod view;

pub(super) use folds::{Homes, homes};
pub(super) use open::layer;

use std::cell::RefCell;
use std::collections::BTreeMap;

use model::acp::types::Role;
use model::crew_made::{self as made, Made};
use model::crew_posts::turn_id;
use rune::{El, Tx, col};
use serde_json::Value;
use troupe_protocol::ws::WsWatchName;

use super::remembered::{entry, steered};
use super::talk::Look;
use super::today::link_live;
use super::works_group::Spot;
use crate::State;
use open::Handing;
use pictures::MadePictures;

/// The longest an answer waits for its files, in seconds.
const WAIT: f64 = 0.5;

/// A turn: its chat, and the chat's own id for it.
type At = (String, String);

#[derive(Default)]
pub(crate) struct MadeUi {
    pub list: Made,
    /// This link was asked for the scope.
    watched: bool,
    /// The turns that were at work while their talk was on screen, and once one is over, until when
    /// it is waited for.
    ends: RefCell<BTreeMap<At, Option<f64>>>,
    pictures: MadePictures,
    handing: Handing,
}

impl MadeUi {
    /// The link was replaced: watch again, and wait for nothing of the old one.
    pub fn relink(&mut self) {
        self.watched = false;
        self.ends.borrow_mut().clear();
        self.handing.relink();
        self.pictures.relink();
    }
}

impl State {
    /// Watches the scope while a talk of the crew is on screen, never at boot, and ends the waits
    /// whose time is up. Whether the view changed, and when to come again.
    pub(crate) fn crew_made_tick(&mut self, now: f64, tx: &mut Tx) -> (bool, Option<f64>) {
        if !self.crew_ui.made.watched && link_live(self) && self.crew.loaded && self.crew_talk_on() {
            self.crew_ui.made.watched = true;
            self.send(client::ws::Command::Watch { watch: WsWatchName::Crew, scope: made::SCOPE.to_owned() });
        }
        let (mut changed, mut next) = self.made_pictures_tick(now);
        self.made_handing_tick(tx);
        let mut ends = std::mem::take(&mut *self.crew_ui.made.ends.borrow_mut());
        ends.retain(|(chat, turn), until| {
            if self.made_goes_on(chat, turn) {
                *until = None;
                return true;
            }
            let end = until.unwrap_or(now + WAIT);
            if !self.made_can_come(chat, turn) || end <= now {
                changed |= until.is_some();
                return false;
            }
            *until = Some(end);
            next = Some(next.map_or(end, |next: f64| next.min(end)));
            true
        });
        *self.crew_ui.made.ends.borrow_mut() = ends;
        (changed, next)
    }

    /// A frame of the scope. An older host answers with its Crew view, which has none of this.
    pub(crate) fn crew_made_watched(&mut self, value: &Value, delta: bool) {
        let ui = &mut self.crew_ui.made;
        let others = if delta {
            let told = ui.list.add(value);
            // It looked at a turn there whose id it does not know, so nobody waits for one that is over.
            ui.ends.borrow_mut().retain(|(chat, _), until| until.is_none() || !told.chats.contains(chat));
            told.others
        } else if let Some(others) = ui.list.replace(value) {
            others
        } else {
            return log::info!("[crew.made] this host does not tell what teammates make");
        };
        for was in &others {
            self.made_became_other(was);
        }
    }

    /// Whether the turn `turn` of `chat` is still at work, as far as this window knows.
    fn made_goes_on(&self, chat: &str, turn: &str) -> bool {
        let of_group = |id: &str| self.crew_ui.rooms.groups.values().find_map(|room| room.room.turn(id));
        if let Some(turn) = entry(turn).and_then(of_group) {
            return turn.open();
        }
        let busy = self.session.chat.acp.sessions.get(chat).is_some_and(model::acp::types::Session::turn_busy);
        busy && self.newest_turn(chat).as_deref() == Some(turn)
    }

    /// The turn that the last answer of `chat` belongs to.
    fn newest_turn(&self, chat: &str) -> Option<String> {
        let messages = self.session.chat.acp.messages.get(chat)?;
        let asked = messages.iter().rev().find(|message| message.role == Role::User && !steered(message))?;
        turn_id(&asked.id)
    }

    /// Whether the host will still say what `turn` made.
    pub(super) fn made_can_come(&self, chat: &str, turn: &str) -> bool {
        let list = &self.crew_ui.made.list;
        list.known() && link_live(self) && !list.has_looked(chat, turn)
    }

    /// Whether `turn` ended here a moment ago and what it made is not told yet.
    pub(super) fn made_awaited(&self, chat: &str, turn: &str) -> bool {
        let ends = self.crew_ui.made.ends.borrow();
        if ends.is_empty() {
            return false;
        }
        let until = ends.get(&(chat.to_owned(), turn.to_owned()));
        until.is_some_and(|until| until.is_none_or(|until| self.now < until)) && self.made_can_come(chat, turn) && !self.made_goes_on(chat, turn)
    }

    /// [`State::made_awaited`] for the last answer of `chat`.
    pub(super) fn made_awaited_in(&self, chat: &str) -> bool {
        self.newest_turn(chat).is_some_and(|turn| self.made_awaited(chat, &turn))
    }

    /// Whether the last answer of a teammate's chat may still get what stands at its end.
    pub(crate) fn made_end_open(&self, chat: &str) -> bool {
        if !self.crew_ui.made.list.known() || self.crew_chat_member(chat).is_none() {
            return false;
        }
        let open = |turn: String| self.made_can_come(chat, &turn) && self.made_goes_on(chat, &turn) || self.made_awaited(chat, &turn);
        self.newest_turn(chat).is_some_and(open)
    }

    /// What changes when an answer ends or gets its rows, so that all of it lands at once.
    pub(super) fn made_shape(&self) -> String {
        let waits = self.crew_ui.made.ends.borrow().keys().filter(|(chat, turn)| self.made_awaited(chat, turn)).count();
        format!("{} {waits}", self.crew_ui.made.list.count())
    }
}

/// The files that the turn `turn` of `chat` made, and those of the turns that are folded into its
/// answer (`folds`, and always what others made for it). None while it is at work or waited for.
pub(super) fn under(s: &State, look: Look, chat: &str, turn: &str, spot: Spot<'_>, folds: bool, placed: impl Fn(&str) -> bool) -> Option<El> {
    let ui = &s.crew_ui.made;
    if !ui.list.known() {
        return None;
    }
    if s.made_can_come(chat, turn) && s.made_goes_on(chat, turn) {
        ui.ends.borrow_mut().entry((chat.to_owned(), turn.to_owned())).or_insert(None);
        return None;
    }
    if s.made_awaited(chat, turn) {
        return None;
    }
    let folded = folds::into(s, spot, chat, turn, folds);
    // One that a group keeps to itself is on that group's page and nowhere else.
    let group = if let Spot::Group(page) = spot { Some(page.group.id.as_str()) } else { None };
    let rows = ui.list.under((chat, turn), placed, &folded, group);
    if rows.is_empty() {
        return None;
    }
    let from = view::Under::answer(s, look, chat, spot);
    let key = format!("crew-made-{chat}-{turn}");
    let (first, rest) = made::first(&rows);
    let open = s.session.chat.reader.is_tool_open(&key);
    let shown = if open { rows.len() } else { first };
    let cards = rows[..shown].iter().map(|row| view::card(&from, row, None));
    let more = (rest > 0).then(|| view::rest(look, &key, rest, open));
    let list = col().key(key).role("list").label("Files").max_w(view::WIDEST).gap(6.0).children(cards.collect::<Vec<_>>()).children(more);
    // A phone gives them the room under the face too, as they have it in a teammate's own chat.
    let beside = look.phone && group.is_some() && !look.code;
    Some(if beside { list.ml(-(look.face() + 12.0)) } else { list.w_full() })
}
