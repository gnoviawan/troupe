//! The crew's hand-offs outside a group's page: Today, Activity and a member's own chat. They are
//! read while a page that shows them is open, and again when the host says that they changed. A
//! host that never says so has none, and is not asked.

use std::collections::BTreeMap;

use model::crew::CrewPage;
use model::crew_groups::CrewGroupView;
use model::crew_handoffs::{self, HandOffs, LISTED};
use model::crew_requests::unknown_command;
use model::crew_rooms::Turn;
use serde_json::{Value, json};
use troupe_protocol::ws::WsError;

use super::members::Call;
use crate::State;
use crate::ids::now_ms;
use crate::sync::{CLOSED, Pending};

const READ: &str = "crew_handoffs";
/// How often a list is asked for before the page says that it did not load.
const TRIES: u8 = 3;
/// How long after a failed read the next one is, times the tries so far.
const RETRY_MS: f64 = 5_000.0;
/// Starts the name a member's own hand-offs are kept under among the groups' conversations. A
/// group's id has no colon.
const OWN: &str = "member:";

/// Where the hand-offs of one member's own chat are kept.
pub(super) fn own_room(member: &str) -> String {
    format!("{OWN}{member}")
}

pub(super) fn is_own_room(id: &str) -> bool {
    id.starts_with(OWN)
}

/// Whose hand-offs a list has.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Of {
    Everyone,
    /// Those this member asked for or worked on.
    Member(String),
}

#[derive(Default)]
struct List {
    /// Newest first.
    rows: Vec<Turn>,
    reading: bool,
    /// The host's number of changes when this was asked for.
    read_at: Option<i64>,
    tries: u8,
    again_at: f64,
}

#[derive(Default)]
pub(crate) struct HandOffsUi {
    lists: BTreeMap<Of, List>,
    /// The host's number of changes. None until it says one.
    rev: Option<i64>,
    unsupported: bool,
    /// What a member's own chat has of the two lists.
    held: BTreeMap<String, [Option<i64>; 2]>,
}

impl HandOffsUi {
    /// The link was replaced: a read on the old one never answers. What was read stays.
    pub fn relink(&mut self) {
        self.rev = None;
        self.unsupported = false;
        for list in self.lists.values_mut() {
            list.reading = false;
            list.read_at = None;
            list.tries = 0;
        }
    }

    pub fn rows(&self, of: &Of) -> &[Turn] {
        self.lists.get(of).map_or(&[], |list| list.rows.as_slice())
    }

    fn loaded(&self, of: &Of) -> Option<i64> {
        self.lists.get(of)?.read_at
    }

    /// The host has hand-offs and none are read yet.
    pub fn waiting(&self, of: &Of) -> bool {
        self.rev.is_some() && !self.unsupported && !self.lists.get(of).is_some_and(|list| list.read_at.is_some() || list.tries > 0)
    }

    /// The last tries to read them failed.
    pub fn failed(&self, of: &Of) -> bool {
        self.lists.get(of).is_some_and(|list| list.tries >= TRIES)
    }

    /// The group a listed hand-off is in. The outer None is one that is not listed.
    pub(super) fn group_of(&self, turn: &str) -> Option<Option<&str>> {
        self.rows(&Of::Everyone).iter().find(|row| row.id == turn).map(|row| row.group_id.as_deref())
    }

    /// Every hand-off of the crew is here.
    pub(super) fn complete(&self) -> bool {
        self.loaded(&Of::Everyone).is_some() && self.rows(&Of::Everyone).len() < LISTED
    }

    /// The hand-offs a scene shows.
    pub fn fill(&mut self, of: Of, rows: Vec<Turn>) {
        self.rev = Some(1);
        self.lists.insert(of, List { rows, read_at: Some(1), ..List::default() });
    }
}

impl State {
    /// The member whose own chat is on screen.
    pub(super) fn own_chat_on_screen(&self) -> Option<&str> {
        match &self.crew.crew_page {
            CrewPage::Member { id } if self.in_crew() && !self.crew_ui.about => Some(id),
            _ => None,
        }
    }

    /// The lists the page on screen shows. A member's own is only needed where the crew's does not
    /// reach back far enough: that one also has what others handed on.
    fn hand_offs_shown(&self) -> Vec<Of> {
        if let Some(id) = self.own_chat_on_screen() {
            let ui = &self.crew_ui.hand_offs;
            let whole = ui.loaded(&Of::Everyone).is_none() || ui.complete();
            return std::iter::once(Of::Everyone).chain((!whole).then(|| Of::Member(id.to_owned()))).collect();
        }
        let shown = self.in_crew() && matches!(self.crew.crew_page, CrewPage::Today | CrewPage::Activity);
        if shown { vec![Of::Everyone] } else { Vec::new() }
    }

    /// The host said how many changes there were.
    pub(super) fn hand_offs_changed(&mut self, frame: &Value) {
        let ui = &mut self.crew_ui.hand_offs;
        let rev = crew_handoffs::rev(frame);
        if rev != ui.rev {
            ui.rev = rev;
            for list in ui.lists.values_mut() {
                list.tries = 0;
            }
        }
    }

    /// Read what is on screen and changed. True when a member's chat has something new to show.
    pub(super) fn hand_offs_tick(&mut self) -> bool {
        let Some(rev) = self.crew_ui.hand_offs.rev.filter(|_| !self.crew_ui.hand_offs.unsupported) else { return false };
        let now = now_ms();
        for of in self.hand_offs_shown() {
            let list = self.crew_ui.hand_offs.lists.entry(of.clone()).or_default();
            if list.reading || list.read_at == Some(rev) || list.tries >= TRIES || now < list.again_at {
                continue;
            }
            list.reading = true;
            let payload = match &of {
                Of::Everyone => json!({"limit": LISTED}),
                Of::Member(id) => json!({"memberId": id, "limit": LISTED}),
            };
            self.raw_call_with(READ, payload, |_| Pending::Crew(Call::HandOffs(of, rev)));
        }
        self.hold_hand_offs()
    }

    /// Give every member's own chat what was read, as a group's page holds its turns. All of them,
    /// so a chat has its cards in the first frame it is on screen.
    fn hold_hand_offs(&mut self) -> bool {
        let mut changed = false;
        for id in self.crew.members.iter().map(|member| member.id.clone()).collect::<Vec<_>>() {
            let of = [Of::Everyone, Of::Member(id.clone())];
            let ui = &self.crew_ui.hand_offs;
            let now = of.each_ref().map(|of| ui.loaded(of));
            if ui.held.get(&id).copied().unwrap_or_default() == now {
                continue;
            }
            let room = self.crew_ui.rooms.group_mut(&own_room(&id));
            for of in &of {
                room.room.hold(self.crew_ui.hand_offs.rows(of));
            }
            self.crew_ui.hand_offs.held.insert(id, now);
            changed = true;
        }
        changed
    }

    pub(super) fn hand_offs_read(&mut self, of: Of, rev: i64, result: Result<Option<Value>, WsError>) {
        let ui = &mut self.crew_ui.hand_offs;
        let list = ui.lists.entry(of).or_default();
        list.reading = false;
        match result {
            Ok(value) => {
                list.rows = value.as_ref().map(crew_handoffs::parse).unwrap_or_default();
                list.read_at = Some(rev);
                list.tries = 0;
            }
            Err(e) if e.code == CLOSED => {}
            Err(e) if e.code == "unsupported" || e.code == "forbidden" || unknown_command(&e.code, &e.message) => {
                log::warn!("[crew.handoffs] this host does not list hand-offs: {}", e.code);
                ui.unsupported = true;
            }
            Err(e) => {
                log::warn!("[crew.handoffs] reading the hand-offs failed: {}", e.code);
                list.tries += 1;
                list.again_at = now_ms() + RETRY_MS * f64::from(list.tries);
            }
        }
    }

    pub(super) fn retry_hand_offs(&mut self) {
        for list in self.crew_ui.hand_offs.lists.values_mut() {
            list.tries = 0;
            list.again_at = 0.0;
        }
    }

    pub(super) fn group_named(&self, id: &str) -> Option<&CrewGroupView> {
        self.crew.groups.iter().find(|group| group.id == id)
    }

    /// The crew's hand-offs as Activity shows them.
    pub(super) fn crew_hand_offs(&self) -> HandOffs<'_> {
        HandOffs::of(self.crew_ui.hand_offs.rows(&Of::Everyone), |id| self.group_named(id).map(|group| group.name.as_str()))
    }
}
