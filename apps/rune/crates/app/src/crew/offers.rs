//! "Should Leo do it without asking from now on?", in the app: what a yes or a "keep asking" sends, and what
//! the row says after it. The offers come with the crew's `initiative` view. A yes makes a
//! standing rule, so an answered row stays where it is until Today is left: no other question
//! comes under a press that was meant for it. Drawing is in `today_offers`.

use model::crew_offers::RuleOffer;
use model::crew_requests::{APPROVE_NOT_ALLOWED, READ_ONLY_COPY};
use serde_json::{Value, json};
use troupe_protocol::ws::{DeviceAccess, WsError};

use super::idea_places::IdeaPlaces;
use super::initiative::NOT_ANSWERED;
use super::members::Call;
use crate::State;
use crate::sync::{CLOSED, Pending};

const NOT_SAVED: &str = "Could not save this. Try again.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Answer {
    /// The member does it without asking from now on.
    Accept,
    KeepAsking,
}

impl Answer {
    fn wire(self) -> &'static str {
        match self {
            Answer::Accept => "accept",
            Answer::KeepAsking => "keep_asking",
        }
    }
}

/// Where a row stands between the question and its answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Stand {
    Open {
        /// An answer the link lost, which may have arrived, with its command id.
        lost: Option<(Answer, String)>,
        error: Option<String>,
    },
    /// On the wire, with its command id.
    Sending(Answer, String),
    /// The member does it without asking now.
    Allowed,
    /// The member goes on asking.
    Asking,
    /// The host does not offer it any more: answered elsewhere, or a no came in between.
    Gone,
}

const OPEN: Stand = Stand::Open { lost: None, error: None };

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct OfferRow {
    pub offer: RuleOffer,
    pub stand: Stand,
}

#[derive(Default)]
pub(crate) struct OffersUi {
    /// The rows on Today, in the order they came to it.
    pub rows: Vec<OfferRow>,
    pub places: IdeaPlaces,
}

impl OffersUi {
    /// An answer is on the wire, or the link lost it.
    pub fn unanswered(&self) -> bool {
        self.rows.iter().any(|row| matches!(row.stand, Stand::Sending(..) | Stand::Open { lost: Some(_), .. }))
    }

    fn row(&mut self, id: &str) -> Option<&mut OfferRow> {
        self.rows.iter_mut().find(|row| row.offer.id == id)
    }

    /// Take what the host offers now. Rows keep their places, and new ones go below them.
    fn take(&mut self, offers: &[RuleOffer], today: bool) -> bool {
        if offers.is_empty() && self.rows.is_empty() {
            return false;
        }
        let before = self.rows.clone();
        for row in &mut self.rows {
            let Some(now) = offers.iter().find(|offer| offer.id == row.offer.id) else {
                if matches!(row.stand, Stand::Open { .. }) {
                    row.stand = Stand::Gone;
                }
                continue;
            };
            match row.stand {
                Stand::Open { .. } => row.offer = now.clone(),
                Stand::Sending(..) => {}
                // One answered here comes back only after more yeses.
                Stand::Allowed | Stand::Asking if now.last_at <= row.offer.last_at => {}
                Stand::Allowed | Stand::Asking | Stand::Gone => {
                    *row = OfferRow { offer: now.clone(), stand: OPEN };
                }
            }
        }
        if today {
            for offer in offers {
                if !self.rows.iter().any(|row| row.offer.id == offer.id) {
                    self.rows.push(OfferRow { offer: offer.clone(), stand: OPEN });
                }
            }
        } else {
            // What is on the wire or got lost there keeps its command id for the next visit.
            self.rows.retain(|row| matches!(row.stand, Stand::Sending(..) | Stand::Open { lost: Some(_), .. }));
            self.places = IdeaPlaces::default();
        }
        before != self.rows
    }
}

impl State {
    /// Why this device has no Yes, in the words of the approval card.
    pub(super) fn may_not_approve(&self) -> Option<&'static str> {
        let looks = self.crew_ui.initiative.view_only
            || self.device_trust.list.current_device_access == Some(DeviceAccess::ViewOnly);
        (looks || self.crew_ui.approvals.view_only).then_some(READ_ONLY_COPY)
    }

    pub(super) fn offers_tick(&mut self) -> bool {
        let today = self.on_today();
        self.crew_ui.offers.take(self.crew_ui.initiative.list.offers(), today)
    }

    /// A press on one of an offer's buttons. One that went down on a row that has only just come
    /// to its place was meant for something else.
    pub(crate) fn press_offer(&mut self, id: &str, answer: Answer, tx: &rune::Tx) {
        if tx.press_point().is_some() && self.crew_ui.offers.places.just_moved(id) {
            log::info!("[crew.offers] press on offer {id} ignored: its row just moved");
            return;
        }
        self.answer_offer(id, answer);
    }

    pub(crate) fn answer_offer(&mut self, id: &str, answer: Answer) {
        if self.ideas_locked() || (answer == Answer::Accept && self.may_not_approve().is_some()) {
            return;
        }
        let Some(row) = self.crew_ui.offers.row(id) else { return };
        let Stand::Open { lost, .. } = &row.stand else { return };
        // The same answer after a dropped link is the same command, so it counts once.
        let again = lost.as_ref().filter(|(before, _)| *before == answer);
        let command = again.map_or_else(crate::ids::uuid, |(_, command)| command.clone());
        row.stand = Stand::Sending(answer, command.clone());
        log::info!("[crew.offers] {} offer {id}", answer.wire());
        let payload = json!({"offerId": id, "answer": answer.wire()});
        let call = Call::Offer(id.to_owned());
        self.raw_call_with_command_id("crew_rule_offer_answer", payload, command, |_| Pending::Crew(call));
    }

    pub(crate) fn crew_offer_reply(&mut self, id: &str, result: Result<Option<Value>, WsError>) {
        let Some(row) = self.crew_ui.offers.row(id) else { return };
        let Stand::Sending(answer, command) = row.stand.clone() else { return };
        let member = row.offer.member_id.clone();
        let (stand, why) = match &result {
            Ok(_) => (if answer == Answer::Accept { Stand::Allowed } else { Stand::Asking }, None),
            Err(e) => {
                log::warn!("[crew.offers] {} refused for offer {id}: {}", answer.wire(), e.code);
                match e.code.as_str() {
                    CLOSED => {
                        let error = Some(NOT_ANSWERED.to_owned());
                        (Stand::Open { lost: Some((answer, command)), error }, Some(NOT_ANSWERED))
                    }
                    "not_found" => (Stand::Gone, Some("That question isn't open any more.")),
                    // The row says why it has no Yes.
                    APPROVE_NOT_ALLOWED | "forbidden" => (OPEN, Some("This device can't approve.")),
                    _ => (Stand::Open { lost: None, error: Some(NOT_SAVED.to_owned()) }, Some(NOT_SAVED)),
                }
            }
        };
        let closed = !matches!(stand, Stand::Open { .. });
        row.stand = stand;
        if closed {
            // Ahead of the watch: a view from before the answer still has it.
            self.crew_ui.initiative.list.remove_offer(id);
        }
        match result {
            Ok(value) => {
                if let Some(value) = value {
                    self.crew_rules_learned(&value);
                }
            }
            Err(e) if e.code == APPROVE_NOT_ALLOWED => self.crew_ui.approvals.view_only = true,
            Err(e) if e.code == "forbidden" => self.crew_ui.initiative.view_only = true,
            Err(_) => {}
        }
        if let Some(why) = why.filter(|_| !self.on_today()) {
            let title = format!("Could not save your answer about {}", self.crew_name(&member));
            self.toast_error(&title, why);
        }
        self.offers_tick();
    }
}
