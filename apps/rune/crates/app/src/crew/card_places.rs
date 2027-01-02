//! Where the cards that wait for an answer stand, for the pause in `approval_guard`.
//!
//! What counts is where the card is in the window, its top and its bottom, with what the person
//! scrolled put back. The place in the window alone would call every scroll a move, and the place in
//! the list alone would miss a strip over the message box, the keyboard, and a talk that follows its
//! end. The person knows where a card goes that they scroll; they do not know it of the others.
//!
//! [`waits_to_stand`] is the same pause for a button that is on no card, such as Stop and Skip in the
//! line of who is at work.

use std::collections::{BTreeMap, BTreeSet};

use rune::{El, ScrollPos, ScrollSource, Tx};

use crate::State;

/// How far a card can go and still be where it was.
const SLACK: f32 = 4.0;

#[derive(Debug, Default)]
pub(super) struct Places {
    lists: BTreeMap<String, List>,
    /// By the list and the card's id: two panes can show the same card.
    cards: BTreeMap<(String, String), Card>,
    /// Buttons that are on no card, in the same way.
    buttons: BTreeMap<(String, String), Card>,
}

/// A viewport that has cards in it.
#[derive(Debug, Default)]
struct List {
    rect: [f32; 4],
    offset: f32,
    /// How far the person scrolled it, down less up, since it was first here.
    by_hand: f32,
}

#[derive(Debug)]
struct Card {
    /// Its top and its bottom in the window.
    edges: [f32; 2],
    /// The same without the person's scrolling, where it last came to stand.
    stood: [f32; 2],
    /// When that was.
    since: f64,
}

/// Where a card is that does not show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Side {
    Above,
    Below,
}

impl Card {
    /// Something that was laid out from `edges[0]` to `edges[1]` for the first time.
    fn new(edges: [f32; 2], by_hand: f32, at: f64) -> Self {
        Self { edges, stood: edges.map(|edge| edge + by_hand), since: at }
    }

    /// It was laid out again.
    fn laid(&mut self, edges: [f32; 2], by_hand: f32, at: f64) {
        let stands = edges.map(|edge| edge + by_hand);
        self.edges = edges;
        if stands.iter().zip(self.stood).any(|(now, before)| (now - before).abs() > SLACK) {
            (self.stood, self.since) = (stands, at);
        }
    }
}

impl List {
    /// A whole viewport away from what shows.
    fn is_far(&self, [top, bottom]: [f32; 2]) -> bool {
        let [_, y, _, height] = self.rect;
        height > 0.0 && (bottom < y - height || top > y + 2.0 * height)
    }

    /// None for a card that shows, also when only a part of it does.
    fn side(&self, [top, bottom]: [f32; 2]) -> Option<Side> {
        let [_, y, _, height] = self.rect;
        if height <= 0.0 {
            None
        } else if bottom <= y + SLACK {
            Some(Side::Above)
        } else {
            (top >= y + height - SLACK).then_some(Side::Below)
        }
    }
}

impl Places {
    fn scrolled(&mut self, list: &str, at: ScrollPos) {
        let list = self.lists.entry(list.to_owned()).or_default();
        let hand = matches!(at.source, ScrollSource::Direct | ScrollSource::Momentum | ScrollSource::EdgeReturn);
        if hand {
            list.by_hand += at.offset[1] - list.offset;
        }
        list.offset = at.offset[1];
    }

    /// The viewport of a list was laid out at `rect`. True when a card of it shows now or does not
    /// any more.
    fn laid(&mut self, name: &str, rect: [f32; 4]) -> bool {
        let list = self.lists.entry(name.to_owned()).or_default();
        let now = List { rect, ..List::default() };
        let mut cards = self.cards.iter().filter(|((list, _), _)| list == name);
        let changed = cards.any(|(_, card)| list.side(card.edges) != now.side(card.edges));
        list.rect = rect;
        changed
    }

    /// A card was laid out at `rect`, in the frame that was drawn at `at`.
    fn drawn(&mut self, list: &str, id: &str, rect: [f32; 4], at: f64) {
        let (edges, by_hand) = ([rect[1], rect[1] + rect[3]], self.by_hand(list));
        let card = self.cards.entry((list.to_owned(), id.to_owned()));
        card.or_insert_with(|| Card::new(edges, by_hand, at)).laid(edges, by_hand, at);
    }

    fn by_hand(&self, list: &str) -> f32 {
        self.lists.get(list).map_or(0.0, |list| list.by_hand)
    }

    /// A button was laid out at `rect`. What scrolls it can be a list in the list.
    fn button_drawn(&mut self, list: &str, id: &str, rect: [f32; 4], at: f64) {
        let by_hand = self.by_hand(list) + self.by_hand(&inside(list));
        let edges = [rect[1], rect[1] + rect[3]];
        let button = self.buttons.entry((list.to_owned(), id.to_owned()));
        button.or_insert_with(|| Card::new(edges, by_hand, at)).laid(edges, by_hand, at);
    }

    /// Since when a button stands where it is. None before its first layout.
    pub(super) fn button_since(&self, list: &str, id: &str) -> Option<f64> {
        self.buttons.get(&(list.to_owned(), id.to_owned())).map(|button| button.since)
    }

    fn card(&self, list: &str, id: &str) -> Option<&Card> {
        self.cards.get(&(list.to_owned(), id.to_owned()))
    }

    /// Since when a card stands where it is. None while its place is not known.
    pub(super) fn stands_since(&self, list: &str, id: &str) -> Option<f64> {
        self.card(list, id).map(|card| card.since)
    }

    pub(super) fn since(&self) -> impl Iterator<Item = f64> {
        self.cards.values().map(|card| card.since)
    }

    /// Whether a card is so far from what shows that nobody presses it next. Not known is no.
    pub(super) fn is_far(&self, list: &str, id: &str) -> bool {
        self.lists.get(list).zip(self.card(list, id)).is_some_and(|(list, card)| list.is_far(card.edges))
    }

    /// Where a card is that does not show. None when it does, and when that is not known.
    pub(super) fn side(&self, list: &str, id: &str) -> Option<Side> {
        let (list, card) = self.lists.get(list).zip(self.card(list, id))?;
        list.side(card.edges)
    }

    pub(super) fn keep(&mut self, ids: &BTreeSet<String>) {
        self.cards.retain(|(_, id), _| ids.contains(id));
    }

    /// The list is not on screen any more. True when it had a card.
    fn forget(&mut self, list: &str) -> bool {
        let known = self.cards.len();
        self.lists.remove(list);
        self.cards.retain(|(of, _), _| of != list);
        self.cards.len() != known
    }
}

/// `list` scrolls cards that [`stands`] with the same name.
pub(crate) fn scrolls(list: El, name: &str) -> El {
    let (scrolled, laid) = (name.to_owned(), name.to_owned());
    let gone = name.to_owned();
    list.on_scroll_offset_state(move |s: &mut State, at: ScrollPos, tx: &mut Tx| {
        s.crew_ui.approval.stood.places.scrolled(&scrolled, at);
        if !s.crew_ui.talk.steady.scrolled(&scrolled, at) {
            tx.live_only();
        }
    })
    .on_layout_tx(move |s: &mut State, rect: [f32; 4], tx: &mut Tx| {
        if !s.crew_ui.approval.stood.places.laid(&laid, rect) {
            tx.live_only();
        }
    })
    .on_unmount(move |s: &mut State, tx: &mut Tx| {
        s.crew_ui.talk.steady.forget(&gone);
        // The same talk can be on the page that comes now, where its card settles again.
        if !s.crew_ui.approval.stood.places.forget(&gone) {
            tx.live_only();
        }
    })
}

/// The name of a list of its own in the list `list`, for [`scrolls`].
pub(super) fn inside(list: &str) -> String {
    format!("{list}/inside")
}

/// `button`, keyed `id` in the list `list`, with what a press of it does. It can come under the pointer,
/// or move there, just before a press that was meant for something else. So for a moment the pointer and
/// the finger do nothing on it. It looks as always, and the keyboard is at the button that it is at.
pub(super) fn waits_to_stand(button: El, list: &str, id: &str, press: impl Fn(&mut State) + 'static) -> El {
    let name = || (list.to_owned(), id.to_owned());
    let (laid, gone, pressed) = (name(), name(), name());
    button
        .key(id.to_owned())
        .on_layout_tx(move |s: &mut State, rect: [f32; 4], tx: &mut Tx| {
            s.crew_ui.approval.stood.places.button_drawn(&laid.0, &laid.1, rect, tx.clock());
            tx.live_only();
        })
        .on_unmount(move |s: &mut State, tx: &mut Tx| {
            s.crew_ui.approval.stood.places.buttons.remove(&gone);
            tx.live_only();
        })
        .on_press(move |s: &mut State, tx: &mut Tx| {
            let by_pointer = tx.press_point().is_some();
            if by_pointer && !s.crew_button_settled(&pressed.0, &pressed.1, tx.clock()) {
                log::info!("[crew.rooms] a press came before the button had stood long enough");
                return tx.live_only();
            }
            press(s);
        })
}

/// The card of request or question `id`, in the list named `list`.
pub(crate) fn stands(card: El, list: &str, id: &str) -> El {
    let (list, id) = (list.to_owned(), id.to_owned());
    card.on_layout_tx(move |s: &mut State, rect: [f32; 4], tx: &mut Tx| {
        // What of this the page shows: whether the buttons are dim, and whether it is in view.
        let shows = |s: &State| (s.crew_card_settles(&list, &id), s.crew_ui.approval.stood.places.side(&list, &id));
        let before = shows(s);
        s.crew_ui.talk.steady.card(&list, rect[3]);
        let stood = &mut s.crew_ui.approval.stood;
        let at = stood.drawn_at();
        stood.places.drawn(&list, &id, rect, at);
        if shows(s) == before {
            tx.live_only();
        }
    })
}

/// A card that no list scrolls, at the place named `place`.
pub(crate) fn stands_alone(card: El, place: &str, id: &str) -> El {
    let (gone, card_id) = (place.to_owned(), id.to_owned());
    stands(card, place, id).on_unmount(move |s: &mut State, tx: &mut Tx| {
        s.crew_ui.approval.stood.places.cards.remove(&(gone.clone(), card_id.clone()));
        tx.live_only();
    })
}

#[cfg(test)]
#[path = "card_places_tests.rs"]
mod tests;
