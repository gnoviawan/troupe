//! A press on a request's card counts once the card has stood there for a moment. The card of the
//! next request comes to stand where the last one's buttons were, so the second click of a double
//! click would answer it unread. The chats' own prompt has the same pause on a phone
//! (`ui::chat::approvals`), and in a chat of the crew everywhere. A teammate's question has it too:
//! it can come to stand where the buttons of a request were, or of the question before it.

use std::collections::{BTreeMap, BTreeSet};

use super::approval_talk::Ask;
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
    /// A card by what it is and which buttons it has.
    fn crew_card_seen(&self, id: &str) -> String {
        let editing = self.crew_ui.approval.editing.contains(id);
        let open = self.crew_today_card().is_some_and(|r| r.request_id == id);
        format!("{id} {editing} {open}")
    }

    fn crew_cards(&self) -> BTreeSet<String> {
        let approvals = &self.crew_ui.approvals;
        let prompts = &self.session.chat.acp.pending_permissions;
        let chats = approvals.pending().map(|r| &r.session_id);
        let chats: BTreeSet<&String> = chats
            .chain(prompts.values().map(|p| &p.session_id))
            .collect();
        let asked = chats.into_iter().filter_map(|chat| self.crew_ask(chat));
        let in_chats = asked.map(|ask| match ask {
            Ask::Card(r) => &r.request_id,
            Ask::Prompt(p) => &p.request_id,
        });
        let in_turns = approvals.pending().filter(|r| self.crew_turn_shows(r));
        in_chats
            .chain(
                in_turns
                    .chain(self.crew_today_card())
                    .map(|r| &r.request_id),
            )
            .map(|id| self.crew_card_seen(id))
            .chain(self.crew_questions().iter().map(|id| self.crew_card_seen(id)))
            .collect()
    }

    /// The questions that stand as cards, in the teammates' own chats and in the groups on screen.
    fn crew_questions(&self) -> Vec<String> {
        let acp = &self.session.chat.acp;
        let chats: BTreeSet<&String> = acp
            .pending_questions
            .values()
            .map(|q| &q.session_id)
            .chain(acp.pending_elicitations.values().map(|e| &e.session_id))
            .collect();
        let in_chats = chats
            .into_iter()
            .filter_map(|chat| self.crew_question(chat))
            .map(|asked| asked.id().to_owned());
        let groups = self.groups_on_screen();
        let rooms = groups
            .iter()
            .filter_map(|id| self.crew_ui.rooms.group(id));
        let in_groups = rooms
            .flat_map(|room| room.room.turns())
            .filter_map(|turn| self.turn_question(turn))
            .map(|asks| asks.question_id.clone());
        in_chats.chain(in_groups).collect()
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

    /// Whether the chat's own prompt for `id` came to stand here just now.
    pub(super) fn crew_prompt_too_early(&self, id: &str) -> bool {
        self.crew_card_too_early(id, self.now)
    }

    fn crew_card_too_early(&self, id: &str, now: f64) -> bool {
        let since = self
            .crew_ui
            .approval
            .stood
            .since
            .get(&self.crew_card_seen(id));
        since.is_some_and(|at| (0.0..SETTLE_SECS).contains(&(now - at)))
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

/// A press on the card of question `id`.
pub(super) fn aimed_at_question(
    id: String,
    press: impl Fn(&mut State) + 'static,
) -> impl Fn(&mut State, &mut rune::Tx) + 'static {
    move |s: &mut State, tx: &mut rune::Tx| {
        if s.crew_card_too_early(&id, tx.clock()) {
            log::info!("[crew.approvals] a press came before the question had stood long enough");
        } else {
            press(s);
        }
    }
}
