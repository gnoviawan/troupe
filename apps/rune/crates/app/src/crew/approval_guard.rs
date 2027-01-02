//! A press on a request's card counts once the card has stood there for a moment. The card of the
//! next request comes to stand where the last one's buttons were, so the second click of a double
//! click would answer it unread. The chats' own prompt has the same pause on a phone
//! (`ui::chat::approvals`), and in a chat of the crew everywhere. A teammate's question has it too:
//! it can come to stand where the buttons of a request were, or of the question before it.
//!
//! The pause begins again when the card comes to stand somewhere else (`card_places`): what stood
//! above it grew, a strip came over the message box, the keyboard opened. It does so too when a file
//! on the card is another one than before. Scrolling is no move. Two
//! lists can show the same card, and each has its own pause.
//!
//! While it lasts the buttons are dim and do not answer the pointer ([`Aim`]). That begins with the
//! first frame that has the card, or the one after it moved, so a card that stays never flickers.

use std::collections::{BTreeMap, BTreeSet};

use super::approval_talk::Ask;
use super::card_places::Places;
use crate::State;

pub(crate) const SETTLE_SECS: f64 = 0.4;

/// Which cards take an answer, and since when each stands where it is.
#[derive(Debug, Default)]
pub struct Stood {
    /// Since when each card is there, with the buttons it has.
    since: BTreeMap<String, f64>,
    /// The last two looks. The places that are told now are those of the frame before. None until
    /// the first, and nothing is held back before that.
    looks: Option<[f64; 2]>,
    /// The talks on screen that a card holds still.
    pub(super) talks: BTreeSet<String>,
    pub(super) places: Places,
}

/// Whether what is there since `at` has stood long enough. A clock that went back holds nothing.
fn is_over(at: f64, now: f64) -> bool {
    now < at || now >= at + SETTLE_SECS
}

impl Stood {
    /// The card of `id` holds its buttons back for another moment: a press on it did not count.
    pub(super) fn again(&mut self, id: &str) {
        let card = format!("{id} ");
        self.since.retain(|seen, _| !seen.starts_with(&card));
    }

    /// When the frame was drawn whose places are told now.
    pub(super) fn drawn_at(&self) -> f64 {
        self.looks.map_or(0.0, |[before, _]| before)
    }
}

impl State {
    /// A card by what it is, which buttons it has and which files a yes of it is for.
    fn crew_card_seen(&self, id: &str) -> String {
        let editing = self.crew_ui.approval.editing.contains(id);
        let open = self.crew_today_card().is_some_and(|r| r.request_id == id);
        let files = self.crew_ui.approvals.get(id).map(|r| super::approval_picture::stands_for(self, r));
        format!("{id} {editing} {open}{}", files.unwrap_or_default())
    }

    /// The ids of the requests and the questions that stand as cards.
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
            .cloned()
            .chain(self.crew_questions())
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

    /// Note when each card came. True when the pause of one is over, which shows on its buttons.
    pub(super) fn crew_cards_look(&mut self, now: f64, tx: &mut rune::Tx) -> bool {
        let ids = self.crew_cards();
        let cards: Vec<String> = ids.iter().map(|id| self.crew_card_seen(id)).collect();
        let stood = &mut self.crew_ui.approval.stood;
        let since = cards.into_iter().map(|card| {
            let at = stood.since.get(&card).copied();
            (card, at.unwrap_or(now))
        });
        stood.since = since.collect();
        stood.places.keep(&ids);
        let before = stood.looks.map_or(now, |[_, last]| last);
        stood.looks = Some([before, now]);
        let mut settled = false;
        for at in stood.since.values().copied().chain(stood.places.since()) {
            if is_over(at, now) {
                settled |= !is_over(at, before);
            } else {
                tx.wake_at(at + SETTLE_SECS);
            }
        }
        settled
    }

    /// Whether the card of `id` was seen and has stood where it is in `list` for a moment.
    pub(super) fn crew_card_settled(&self, list: &str, id: &str, now: f64) -> bool {
        let stood = &self.crew_ui.approval.stood;
        if stood.looks.is_none() {
            return true;
        }
        let since = stood.since.get(&self.crew_card_seen(id));
        since.is_some_and(|at| is_over(*at, now)) && stood.places.stands_since(list, id).is_none_or(|at| is_over(at, now))
    }

    /// The same for a button that is on no card (`card_places::waits_to_stand`).
    pub(super) fn crew_button_settled(&self, list: &str, id: &str, now: f64) -> bool {
        let stood = &self.crew_ui.approval.stood;
        stood.looks.is_none() || stood.places.button_since(list, id).is_some_and(|at| is_over(at, now))
    }

    /// Whether the buttons of a card say that it is too early. One whose place is not known yet was
    /// not drawn before. What the very first look finds is no news to anybody.
    pub(super) fn crew_card_settles(&self, list: &str, id: &str) -> bool {
        let stood = &self.crew_ui.approval.stood;
        stood.looks.is_some_and(|[before, now]| {
            before < now && (stood.places.stands_since(list, id).is_none() || !self.crew_card_settled(list, id, now))
        })
    }
}

/// The buttons of one card: which request or question it is, in which list, and whether it still
/// settles there.
#[derive(Clone, Debug)]
pub(super) struct Aim {
    pub list: String,
    id: String,
    pub settles: bool,
}

impl Aim {
    pub fn at(s: &State, list: &str, id: &str) -> Self {
        Self { list: list.to_owned(), id: id.to_owned(), settles: s.crew_card_settles(list, id) }
    }

    /// `press`, once the card has stood for a moment.
    pub fn press<F: Fn(&mut State) + 'static>(&self, press: F) -> impl Fn(&mut State, &mut rune::Tx) + 'static + use<F> {
        let Self { list, id, .. } = self.clone();
        move |s: &mut State, tx: &mut rune::Tx| {
            if s.crew_card_settled(&list, &id, tx.clock()) {
                press(s);
            } else {
                log::info!("[crew.approvals] a press came before the card had stood long enough");
            }
        }
    }

    /// How a control looks that is no `ui::Button`.
    pub fn opacity(&self) -> f32 {
        if self.settles { ui::base::button::SETTLING_OPACITY } else { 1.0 }
    }
}
