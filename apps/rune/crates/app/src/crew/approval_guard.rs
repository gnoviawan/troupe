//! A press on a request's card counts once the card has stood there for a moment. The card of the
//! next request comes to stand where the last one's buttons were, so the second click of a double
//! click would answer it unread. The chats' own prompt has the same pause on a phone
//! (`ui::chat::approvals`).

use std::collections::{BTreeMap, BTreeSet};

use model::crew_requests::ApprovalRequest;

use crate::State;

pub(crate) const SETTLE_SECS: f64 = 0.4;

/// Which cards take an answer, and since when each stands where it is.
#[derive(Debug, Default)]
pub struct Stood {
    /// Nothing is held back before the first look.
    looked: bool,
    /// The page they are on; None while nothing waits.
    page: Option<String>,
    since: BTreeMap<String, f64>,
}

impl State {
    /// The requests that wait in the talk `r` is in, itself among them, oldest first. A turn in a
    /// group has its own.
    pub(super) fn crew_queue<'a>(
        &'a self,
        r: &'a ApprovalRequest,
        in_turn: bool,
    ) -> impl Iterator<Item = &'a ApprovalRequest> {
        let same = move |x: &&ApprovalRequest| {
            x.session_id == r.session_id && (!in_turn || x.turn_id == r.turn_id)
        };
        self.crew_ui.approvals.pending().filter(same)
    }

    /// Whether `r` is the one its talk shows: an answer never brings another card into place under
    /// the pointer but the next one, and that one waits for [`SETTLE_SECS`].
    pub(super) fn crew_comes_first(&self, r: &ApprovalRequest, in_turn: bool) -> bool {
        let first = self.crew_queue(r, in_turn).next();
        first.is_none_or(|first| first.request_id == r.request_id)
    }

    /// A card by what it is and which buttons it has.
    fn crew_card_seen(&self, id: &str) -> String {
        let editing = self.crew_ui.approval.editing.contains(id);
        let open = self.crew_today_card().is_some_and(|r| r.request_id == id);
        format!("{id} {editing} {open}")
    }

    fn crew_cards(&self) -> BTreeSet<String> {
        let first = |r: &&ApprovalRequest| {
            self.crew_comes_first(r, false) || self.crew_comes_first(r, true)
        };
        let talks = self.crew_ui.approvals.pending().filter(first);
        talks
            .chain(self.crew_today_card())
            .map(|r| self.crew_card_seen(&r.request_id))
            .collect()
    }

    /// Note when each card came to stand where it is. One that goes moves the others.
    pub(super) fn crew_cards_look(&mut self, now: f64) {
        let cards = self.crew_cards();
        let page = (!cards.is_empty()).then(|| super::page_swap::place(self));
        let stood = &mut self.crew_ui.approval.stood;
        let still = stood.page == page && stood.since.keys().all(|card| cards.contains(card));
        let since = cards
            .into_iter()
            .map(|card| {
                let at = stood.since.get(&card).copied().filter(|_| still);
                (card, at.unwrap_or(now))
            })
            .collect();
        *stood = Stood {
            looked: true,
            page,
            since,
        };
    }

    fn crew_card_settled(&self, id: &str, now: f64) -> bool {
        let stood = &self.crew_ui.approval.stood;
        let since = stood.since.get(&self.crew_card_seen(id));
        !stood.looked || since.is_some_and(|at| !(0.0..SETTLE_SECS).contains(&(now - at)))
    }
}

/// A press on the card of request `id`.
pub(super) fn aimed(
    id: String,
    press: impl Fn(&mut State) + 'static,
) -> impl Fn(&mut State, &mut rune::Tx) + 'static {
    move |s: &mut State, tx: &mut rune::Tx| {
        if s.crew_card_settled(&id, tx.clock()) {
            press(s);
        } else {
            log::info!("[crew.approvals] a press came before the card had stood long enough");
        }
    }
}
