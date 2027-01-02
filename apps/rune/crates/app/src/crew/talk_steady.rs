//! The rows of a talk in Crew stay where they are when what stood at its end goes: a card that was
//! answered, or the row that waits for a first word that never comes. The talk keeps the height it had,
//! so there is empty room under its last row until the next words have filled it, until the person's
//! next message, or until they scrolled it out of view or made the window another size. What came of a
//! press is always in view: after a card that was too tall for that the talk comes down to it.

use std::cell::RefCell;
use std::collections::BTreeMap;

use model::acp::types::{ChatMessage, Role};
use rune::{El, ScrollPos, Tx};

use super::{BETWEEN, COPY_PHONE, Look};
use crate::State;

/// Less than this is no move.
const SLACK: f32 = 0.5;
/// How much of the view the talk has over the empty room, and has it at its end: what came of the
/// press, the row of who goes on, and some lines from before. A phone takes more lines for the same.
const TALK: f32 = 240.0;
const TALK_PHONE: f32 = 360.0;

/// The talks on screen by the key of their scroller.
#[derive(Default)]
pub(in crate::crew) struct Steady(RefCell<BTreeMap<String, Rows>>);

/// Something that stands in a talk and goes again.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::crew) struct Stand {
    id: String,
    is_card: bool,
}

impl Stand {
    /// A card, which waits for a press.
    pub fn card(id: &str) -> Self {
        Self { id: id.to_owned(), is_card: true }
    }

    /// The row that stands for a first word.
    pub fn row(id: &str) -> Self {
        Self { id: id.to_owned(), is_card: false }
    }

    pub fn is_card(&self) -> bool {
        self.is_card
    }
}

#[derive(Debug, Default)]
struct Rows {
    /// What stands, from the top.
    stands: Vec<Stand>,
    /// The height of the tallest card since then, or of the block of who is at work.
    card: f32,
    /// The person's last message, and whether every step shows.
    at: String,
    /// The empty room that was drawn last.
    room: f32,
    /// How much of the talk is under what is in view.
    hidden: f32,
    keeps: Option<Keeps>,
    /// A scene shows the talk just after an answer.
    of_scene: bool,
}

/// What a talk keeps since something at its end went.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Keeps {
    height: f32,
    width: f32,
    window: f32,
    view: f32,
    /// The commit in which it went. Its first build still reads the height from before.
    commit: u64,
}

/// What one build of the view finds.
struct Now<'a> {
    stands: Vec<Stand>,
    at: &'a str,
    /// The size of all rows as they were laid out last, with the empty room.
    size: [f32; 2],
    window: f32,
    /// How high the part of the page is that scrolls the talk, and how much of it the talk has.
    view: f32,
    talk: f32,
    commit: u64,
    /// How much higher than a card what goes can be: the space over it and the line with a name.
    beside: f32,
}

impl Rows {
    /// Whether something went. A card that waits under it stands still instead: the person presses it
    /// next.
    fn lost(&self, now: &[Stand]) -> bool {
        let Some(last) = self.stands.iter().rposition(|stand| !now.contains(stand)) else { return false };
        !self.stands[last..].iter().any(|stand| stand.is_card && now.contains(stand))
    }

    /// The empty room under the rows.
    fn build(&mut self, now: Now<'_>) -> f32 {
        let [width, height] = now.size;
        let rows = height - self.room;
        let same = self.at == now.at;
        let begins = self.of_scene && self.keeps.is_none();
        if begins || same && self.lost(&now.stands) {
            let height = if begins { height + self.card } else { height };
            self.keeps = Some(Keeps { height, width, window: now.window, view: now.view, commit: now.commit });
        }
        if self.stands.is_empty() && self.keeps.is_none() {
            self.card = 0.0;
        }
        self.at = now.at.to_owned();
        self.stands = now.stands;
        let is_there = |keeps: &Keeps| {
            same && (keeps.width - width).abs() <= SLACK
                && keeps.window == now.window
                && (keeps.commit == now.commit || rows + SLACK < keeps.height)
        };
        self.keeps = self.keeps.filter(is_there);
        // Later the room only gets smaller, by what fills it or by a view that does.
        if let Some(keeps) = self.keeps.as_mut().filter(|keeps| keeps.commit == now.commit || now.view < keeps.view) {
            keeps.height = keeps.height.min(rows + (now.view - now.talk).max(0.0));
            keeps.view = now.view;
        }
        let most = self.card.max(BETWEEN + COPY_PHONE) + now.beside;
        self.room = self.keeps.map_or(0.0, |keeps| (keeps.height - rows).clamp(0.0, most));
        if self.room > 0.0 && self.hidden >= self.room && !self.of_scene {
            (self.keeps, self.room) = (None, 0.0);
        }
        self.room
    }
}

impl Steady {
    /// The person scrolled a talk, or it went on. True when its empty room is out of view.
    pub(in crate::crew) fn scrolled(&mut self, talk: &str, at: ScrollPos) -> bool {
        let Some(rows) = self.0.get_mut().get_mut(talk) else { return false };
        rows.hidden = (at.max[1] - at.offset[1]).max(0.0);
        rows.room > 0.0 && rows.hidden >= rows.room
    }

    /// For a scene: a card so high was answered just now at the end of `talk`.
    pub(in crate::crew) fn answered(&mut self, talk: &str, card: f32) {
        self.0.get_mut().insert(talk.to_owned(), Rows { card, of_scene: true, ..Rows::default() });
    }

    /// A card of a talk, or its block of who is at work, is so high.
    pub(in crate::crew) fn card(&mut self, talk: &str, height: f32) {
        if let Some(rows) = self.0.get_mut().get_mut(talk) {
            rows.card = rows.card.max(height);
        }
    }

    pub(in crate::crew) fn forget(&mut self, talk: &str) {
        self.0.get_mut().remove(talk);
    }
}

/// Where a talk is: the person's last message, and whether every step shows. The empty room is for
/// what follows in the same place.
pub(in crate::crew) fn at(s: &State, last: Option<&str>) -> String {
    format!("{} {}", last.unwrap_or_default(), s.crew.detailed)
}

/// `block` stands at the end of the talk named `talk` and goes as one.
pub(in crate::crew) fn is_high(block: El, talk: &str) -> El {
    let talk = talk.to_owned();
    block.on_layout_tx(move |s: &mut State, rect: [f32; 4], tx: &mut Tx| {
        s.crew_ui.talk.steady.card(&talk, rect[3]);
        tx.live_only();
    })
}

/// Whether a person wrote a message of a teammate's chat, and not the host.
pub(in crate::crew) fn is_persons(message: &ChatMessage) -> bool {
    let words = super::super::group_runs::words(message);
    message.role == Role::User
        && model::acp::subagent_update::parse(&message.blocks).is_none()
        && model::crew_posts::read(&message.id, &words).or_else(|| model::crew_posts::notice(&message.id, &words)).is_none()
}

/// `rows` are all of the talk named `talk`, keyed `key`, and `stands` what of them goes again, from the
/// top. [`at`] made the last one.
pub(in crate::crew) fn keep(s: &State, look: Look, talk: &str, key: &str, rows: El, stands: Vec<Stand>, at: &str) -> El {
    let mut talks = s.crew_ui.talk.steady.0.borrow_mut();
    let is_over = stands.is_empty() && !talks.get(talk).is_some_and(|known| known.of_scene);
    if is_over && !talks.contains_key(talk) {
        return rows;
    }
    let known = talks.entry(talk.to_owned()).or_default();
    // Before its first layout there is nothing to keep. It is read then too, so that this is built
    // again with every height that comes.
    let Some(size) = rune::memo::layout_size(key) else {
        (known.stands, known.at) = (stands, at.to_owned());
        return rows;
    };
    let now = Now {
        stands,
        at,
        size,
        window: s.rail.window_height.get(),
        view: rune::memo::layout_size(&ui::chat::scroll_key(talk)).map_or(f32::INFINITY, |[_, height]| height),
        talk: if look.phone { TALK_PHONE } else { TALK },
        commit: rune::commit_generation(),
        beside: look.gap() + look.first_word(),
    };
    let room = known.build(now);
    // Words that fill the room land at once: they push nothing up, and what they take of it goes in
    // the same frame.
    let moved = ui::workspace::swapped("crew-talk-room", format!("{talk} {room}"));
    if is_over && !moved && known.keeps.is_none() {
        talks.remove(talk);
    }
    let rows = if room > 0.0 { rows.pb(look.ends().1 + room) } else { rows };
    if moved || room > 0.0 { rows.instant_changes() } else { rows }
}

#[cfg(test)]
#[path = "talk_steady_tests.rs"]
mod tests;
