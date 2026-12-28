//! Where the cards that wait for an answer stand, for the pause in `approval_guard`.
//!
//! What counts is where the card is in the window, its top and its bottom, with what the person
//! scrolled put back. The place in the window alone would call every scroll a move, and the place in
//! the list alone would miss a strip over the message box, the keyboard, and a talk that follows its
//! end. The person knows where a card goes that they scroll; they do not know it of the others.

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
}

impl List {
    /// A whole viewport away from what shows.
    fn is_far(&self, [top, bottom]: [f32; 2]) -> bool {
        let [_, y, _, height] = self.rect;
        height > 0.0 && (bottom < y - height || top > y + 2.0 * height)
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

    /// A card was laid out at `rect`. True when it stands somewhere else now.
    fn drawn(&mut self, list: &str, id: &str, rect: [f32; 4]) -> bool {
        let by_hand = self.lists.get(list).map_or(0.0, |list| list.by_hand);
        let [_, y, _, height] = rect;
        let edges = [y, y + height];
        let stands = edges.map(|edge| edge + by_hand);
        let Some(card) = self.cards.get_mut(&(list.to_owned(), id.to_owned())) else {
            self.cards.insert((list.to_owned(), id.to_owned()), Card { edges, stood: stands });
            return false;
        };
        card.edges = edges;
        let moved = stands.iter().zip(card.stood).any(|(now, before)| (now - before).abs() > SLACK);
        if moved {
            card.stood = stands;
        }
        moved
    }

    /// Whether the card is so far from what shows that nobody presses it next. Not known is no.
    pub(super) fn is_far(&self, id: &str) -> bool {
        let mut places = self.cards.iter().filter(|((_, card), _)| card == id).peekable();
        places.peek().is_some()
            && places.all(|((list, _), card)| self.lists.get(list).is_some_and(|list| list.is_far(card.edges)))
    }

    pub(super) fn keep(&mut self, ids: &BTreeSet<String>) {
        self.cards.retain(|(_, id), _| ids.contains(id));
    }
}

/// `list` scrolls cards that [`stands`] with the same name.
pub(crate) fn scrolls(list: El, name: &str) -> El {
    let (scrolled, laid) = (name.to_owned(), name.to_owned());
    list.on_scroll_offset_state(move |s: &mut State, at: ScrollPos, tx: &mut Tx| {
        s.crew_ui.approval.stood.places.scrolled(&scrolled, at);
        tx.live_only();
    })
    .on_layout_tx(move |s: &mut State, rect: [f32; 4], tx: &mut Tx| {
        s.crew_ui.approval.stood.places.lists.entry(laid.clone()).or_default().rect = rect;
        tx.live_only();
    })
}

/// The card of request or question `id`, in the list named `list`.
pub(crate) fn stands(card: El, list: &str, id: &str) -> El {
    let (list, id) = (list.to_owned(), id.to_owned());
    card.on_layout_tx(move |s: &mut State, rect: [f32; 4], tx: &mut Tx| {
        if s.crew_ui.approval.stood.places.drawn(&list, &id, rect) {
            s.crew_card_moved(&id);
        }
        tx.live_only();
    })
}
