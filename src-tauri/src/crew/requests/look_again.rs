//! A member is asked to look again at what the host found in its request: the
//! request is refused, and the chat gets one more turn that says what to look
//! at.
//!
//! That the user wants this is saved first, then the agent gets the no, and
//! then the turn goes out. So whatever ends the wait after the first step,
//! another device's no, a dead agent or a stopped host, is the no of a check,
//! and only a yes is not. The turn goes the way of an edited draft
//! (`super::super::follow_up`), which sends it once.
//!
//! The file says only what kind of thing to look at. After a restart the turn
//! says no more either.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{now_ms, ApprovalRequest, FollowUp, Ledger, RequestAnswer, RequestState, RequestStore};
use crate::crew::check::Again;
use crate::crew::follow_up::FollowUpPrompt;
use crate::crew::CrewError;

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Check {
    /// It is part of the turn's id, so it stays the same until it is tried
    /// again.
    at: u64,
    what: Again,
}

/// What is left to do after [`RequestStore::look_again`].
pub(crate) struct ToLookAgain {
    pub(crate) chat: String,
    /// The answer to give. `None` when it was given.
    pub(crate) no: Option<No>,
}

pub(crate) struct No {
    pub(crate) agent: String,
    pub(crate) option: String,
}

impl ApprovalRequest {
    pub(super) fn can_look_again(&self) -> bool {
        self.state == RequestState::Pending
            && self.member_id.is_some()
            && !self.found.again().is_empty()
            && self.option("reject_once").is_some()
    }

    fn asked_to_look_at(&self) -> Option<u64> {
        self.answer.as_ref()?.check_at
    }

    /// Whether both have the same edit or check to send.
    pub(super) fn is_same_follow_up(&self, other: &Self) -> bool {
        self.request_id == other.request_id && self.asked_to_look_at() == other.asked_to_look_at()
    }

    /// The text of a check is needed until the chat took it.
    pub(super) fn keeps_check(&self) -> bool {
        let follow_up = self.answer.as_ref().and_then(|answer| answer.follow_up);
        self.state == RequestState::Pending
            || (self.asked_to_look_at().is_some() && follow_up != Some(FollowUp::Delivered))
    }

    pub(super) fn take_answer(&mut self, option: Option<String>, check: Option<&Check>) {
        let at = now_ms();
        self.state = RequestState::Answered;
        self.resolved_at = Some(at);
        self.answer = Some(RequestAnswer {
            option_id: option,
            at,
            device_id: None,
            device_name: None,
            edited: false,
            check_at: check.map(|check| check.at),
            follow_up: check.map(|_| FollowUp::Queued),
        });
    }

    /// Nobody can answer it any more. With a check wanted it is a no.
    pub(super) fn run_out(&mut self, checks: &BTreeMap<String, Check>) {
        let check = checks.get(&self.request_id);
        if let Some(check) = check.filter(|_| self.state == RequestState::Pending) {
            self.take_answer(self.option("reject_once"), Some(check));
        } else {
            self.state = RequestState::Expired;
            self.resolved_at = Some(now_ms());
        }
    }
}

impl Ledger {
    /// What to send for the queued edit or check of `request`.
    pub(super) fn prompt_of(&self, request: &ApprovalRequest) -> Option<FollowUpPrompt> {
        let id = &request.request_id;
        if request.asked_to_look_at().is_some() {
            let what = &self.checks.get(id)?.what;
            return Some(FollowUpPrompt {
                told: what.prompt(),
                shown: what.shown(),
            });
        }
        Some(FollowUpPrompt::of_edit(self.edits.get(id)?))
    }

    fn look_again(&mut self, id: &str, now: u64) -> Result<ToLookAgain, CrewError> {
        let Self {
            requests, checks, ..
        } = self;
        let request = requests.iter_mut().find(|r| r.request_id == id);
        let refused = |why: &str| CrewError::Invalid(why.into());
        let Some(request) = request else {
            return Err(refused("unknown or non-pending requestId"));
        };
        let mut left = ToLookAgain {
            chat: request.session_id.clone(),
            no: None,
        };
        if request.can_look_again() {
            let what = request.found.again();
            checks.entry(id.to_string()).or_insert_with(|| Check {
                at: now,
                what: what.clone(),
            });
            left.no = request.option("reject_once").map(|option| No {
                agent: request.agent_id.clone(),
                option,
            });
            return Ok(left);
        }
        if request.state == RequestState::Pending {
            return Err(refused("nothing in the request to look at again"));
        }
        let answer = request.answer.as_mut();
        let Some(answer) = answer.filter(|answer| answer.check_at.is_some()) else {
            return Err(refused("unknown or non-pending requestId"));
        };
        if answer.follow_up == Some(FollowUp::NotDelivered) {
            let check = checks.get_mut(id);
            let check = check.ok_or_else(|| refused("too old to ask again"))?;
            // Always another turn: a chat takes a stopped one no more.
            check.at = now.max(check.at + 1);
            answer.check_at = Some(check.at);
            answer.follow_up = Some(FollowUp::Queued);
        }
        Ok(left)
    }
}

impl RequestStore {
    /// Whether what `entry` had queued is queued still, and not something newer.
    pub(in crate::crew) fn is_still_queued(&self, entry: &ApprovalRequest) -> bool {
        let is_queued =
            |r: &ApprovalRequest| r.is_same_follow_up(entry) && r.edit_deadline().is_some();
        self.ledger.lock().requests.iter().any(is_queued)
    }

    /// The user wants the member to look again at what is strange in the
    /// waiting request `id`. For one that was answered so already, nothing is
    /// left, unless its chat could not be asked: then it is asked again.
    pub(crate) fn look_again(&self, id: &str) -> Result<ToLookAgain, CrewError> {
        let now = now_ms();
        let left = self.ledger.lock().clone().look_again(id, now)?;
        // A second time it changes nothing, also after a write that landed.
        let apply = |ledger: &mut Ledger| {
            ledger.look_again(id, now).ok();
        };
        let saved = self.change(|ledger| {
            apply(ledger);
            Ok(())
        });
        if saved.is_err() {
            self.apply_live(apply);
            log::warn!("[crew-approvals] a check is kept in memory only; ledger write failed");
        }
        Ok(left)
    }

    /// Who made the request `id`.
    pub(crate) fn member_of(&self, id: &str) -> Option<String> {
        let ledger = self.ledger.lock();
        let request = ledger.requests.iter().find(|r| r.request_id == id)?;
        request.member_id.clone()
    }

    /// The request `id` was refused to have it looked at again.
    pub(crate) fn is_looked_at_again(&self, id: &str) -> bool {
        let ledger = self.ledger.lock();
        let request = ledger.requests.iter().find(|r| r.request_id == id);
        request.is_some_and(|r| r.asked_to_look_at().is_some())
    }

    /// The no could not be given, and the request waits on.
    pub(crate) fn drop_check(&self, id: &str) {
        let forget = |ledger: &mut Ledger| {
            let is_open =
                |r: &ApprovalRequest| r.request_id == id && r.asked_to_look_at().is_none();
            if ledger.requests.iter().any(is_open) {
                ledger.checks.remove(id);
            }
        };
        let saved = self.change(|ledger| {
            forget(ledger);
            Ok(())
        });
        if saved.is_err() {
            self.apply_live(forget);
        }
    }

    /// What the member is asked to look at with the turn of the request `id`.
    pub(in crate::crew) fn looked_at_with(&self, id: &str) -> Vec<u64> {
        let ledger = self.ledger.lock();
        let check = ledger.checks.get(id);
        check
            .map(|check| check.what.ids().to_vec())
            .unwrap_or_default()
    }
}

#[cfg(test)]
#[path = "look_again_tests.rs"]
mod tests;
