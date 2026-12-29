//! What the person had before them of a message already, so that a new draft of
//! it can show which words are new.
//!
//! Somebody who reads only those trusts that they read the others before. So a
//! request gets an earlier text only when it is certain that it is the same
//! message, to the same place, and that the person had that text before them:
//! they refused it on its card, or wrote it themselves. One that nobody answered
//! was perhaps never read. In doubt there is none, and the card is as it always
//! was.
//!
//! The texts are in memory only. A restart forgets them.

use std::collections::VecDeque;

use serde_json::{json, Map, Value};
use troupe_crew_words::changed::{changed, Changed};

use super::{now_ms, ApprovalRequest, Ledger, RequestState, RequestStore};
use crate::crew::check::Around;
use crate::crew::draft::{DraftText, MAX_DRAFT_BYTES};
use crate::crew::follow_up::request_of;

/// How many of the last requests are remembered, for the whole crew.
const MOST_KEPT: usize = 50;
/// How long after its answer an earlier one still counts.
const LASTS_MS: u64 = 24 * 60 * 60 * 1000;
/// Most that one new request is compared with, the newest.
const MOST_COMPARED: usize = 8;
/// Most text that all waiting requests have here together, as JSON. Every
/// change sends all of it to every watcher, next to the drafts.
const MAX_BEFORE_BYTES: usize = 4 * MAX_DRAFT_BYTES;

/// The earlier text of a request that waits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Before {
    words: DraftText,
    /// Something else of the call is another one too.
    also_changed: bool,
}

impl Before {
    /// Adds to what clients get of a request.
    pub(in crate::crew) fn add_to(&self, view: &mut Map<String, Value>) {
        view.insert("before".into(), json!(self.words.as_str()));
        if self.also_changed {
            view.insert("alsoChanged".into(), json!(true));
        }
    }
}

/// One of the last requests that waited for the person.
#[derive(Clone)]
pub(super) struct Earlier {
    request: String,
    chat: String,
    tool: Option<String>,
    around: Option<Around>,
    asked_at: u64,
    /// As the member wrote it.
    draft: Option<DraftText>,
    /// What the person last had before them: the draft, or what they wrote
    /// instead. `None` when they saw no text, or not here.
    seen: Option<DraftText>,
    /// The request that this one was a new version of.
    follows: Option<String>,
}

/// How a request ended, for one that may come after it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum End {
    Waits,
    /// It went out, whoever let it.
    Went,
    /// The person said no, wrote it anew, or asked for another look.
    Refused(u64),
    /// Nobody answered it.
    Unread,
}

impl ApprovalRequest {
    fn end(&self) -> End {
        match (&self.state, &self.answer) {
            (RequestState::Pending, _) => End::Waits,
            (RequestState::AutoAllowed, _) => End::Went,
            (RequestState::Answered, Some(_)) if self.is_allowed() => End::Went,
            (RequestState::Answered, Some(answer)) => {
                let chosen = answer.option_id.as_deref();
                let chosen =
                    chosen.and_then(|id| self.options.iter().find(|o| o["optionId"] == id));
                let kind = chosen.and_then(|option| option["kind"].as_str());
                let is_no = kind.is_some_and(|kind| kind.starts_with("reject"));
                if is_no || answer.edited {
                    End::Refused(answer.at)
                } else {
                    End::Unread
                }
            }
            (RequestState::Answered, None) | (RequestState::Expired, _) => End::Unread,
        }
    }
}

/// An earlier one that a new request may be about.
struct Open {
    earlier: Earlier,
    /// The new request was asked in the turn that this one led to.
    is_named: bool,
}

impl RequestStore {
    /// Gives `request`, which will wait, the earlier text of its message.
    /// Answers with the request it is a new version of.
    pub(super) fn follow(&self, request: &mut ApprovalRequest) -> Option<String> {
        let around = request.found.around?;
        // Compared without a lock: it can take some milliseconds.
        let open = self.open_for(request, around);
        let earlier = pick(open, request.draft.as_ref())?;
        if let Some(words) = earlier.seen.filter(|_| request.draft.is_some()) {
            let is_same = earlier.around.is_some_and(|one| one.is_same_rest(&around));
            let before = Before {
                words,
                also_changed: !is_same,
            };
            request.found.before = Some(before).filter(|before| self.has_room(before));
        }
        Some(earlier.request)
    }

    /// Keeps the request `id`, which waits now, for the ones after it.
    pub(super) fn remember(&self, id: &str, follows: Option<String>) {
        let ledger = self.ledger.lock();
        let waits = |r: &&ApprovalRequest| r.request_id == id && r.state == RequestState::Pending;
        let Some(request) = ledger.requests.iter().find(waits) else {
            return;
        };
        let (draft, around) = (request.draft.clone(), request.found.around);
        if draft.is_none() && around.is_none() {
            return;
        }
        let mut all = self.earlier.lock();
        all.push_back(Earlier {
            request: request.request_id.clone(),
            chat: request.session_id.clone(),
            tool: request.tool_name.clone(),
            around,
            asked_at: request.created_at,
            seen: draft.clone(),
            draft,
            follows,
        });
        while all.len() > MOST_KEPT {
            all.pop_front();
        }
    }

    /// The person sent `text` instead of what the request `id` had.
    pub(super) fn note_edit(&self, id: &str, text: &str) {
        self.change_earlier(id, |earlier| earlier.seen = DraftText::exact(text));
    }

    /// The request `id` was answered where its text may not be seen, or not all
    /// of it.
    pub fn was_not_read(&self, id: &str) {
        self.change_earlier(id, |earlier| earlier.seen = None);
    }

    /// What the member wrote in the request `id`, while that is remembered.
    pub(in crate::crew) fn draft_of(&self, id: &str) -> Option<DraftText> {
        let all = self.earlier.lock();
        all.iter().find(|one| one.request == id)?.draft.clone()
    }

    /// Chat `session` was deleted, and its texts with it.
    pub(super) fn forget_texts(&self, session: &str) {
        self.earlier.lock().retain(|one| one.chat != session);
    }

    fn change_earlier(&self, id: &str, change: impl FnOnce(&mut Earlier)) {
        let mut all = self.earlier.lock();
        if let Some(earlier) = all.iter_mut().find(|one| one.request == id) {
            change(earlier);
        }
    }

    fn has_room(&self, before: &Before) -> bool {
        let ledger = self.ledger.lock();
        let held = ledger
            .requests
            .iter()
            .filter_map(|r| r.found.before.as_ref());
        let held = held.map(|before| before.words.wire_bytes());
        let held = held.fold(before.words.wire_bytes(), usize::saturating_add);
        let has_room = held <= MAX_BEFORE_BYTES;
        if !has_room {
            log::info!("[crew-approvals] earlier draft left out; they are at their size limit");
        }
        has_room
    }

    /// The earlier ones from the same chat with the same tool to the same place
    /// that the person refused and nothing came after yet, newest first.
    fn open_for(&self, request: &ApprovalRequest, around: Around) -> Vec<Open> {
        let named = request.turn_id.as_deref().and_then(request_of);
        let ledger = self.ledger.lock();
        let all = self.earlier.lock();
        let is_alike = |one: &Earlier| {
            one.chat == request.session_id
                && one.tool.is_some()
                && one.tool == request.tool_name
                && one.around.is_some_and(|other| {
                    around.is_same_place(&other, named == Some(one.request.as_str()))
                })
        };
        let alike: Vec<&Earlier> = all.iter().filter(|one| is_alike(one)).collect();
        let is_fresh = |one: &&&Earlier| match end_of(&ledger, &one.request) {
            Some(End::Refused(at)) => now_ms().saturating_sub(at) <= LASTS_MS,
            _ => false,
        };
        // A new version that nobody read does not take the place of what was
        // read.
        let has_next = |one: &Earlier| {
            all.iter().any(|next| {
                next.follows.as_ref() == Some(&one.request)
                    && end_of(&ledger, &next.request).is_some_and(|end| end != End::Unread)
            })
        };
        // What went out to the same place later was perhaps this one, unless it
        // was a new version of another.
        let may_have_gone = |one: &Earlier| {
            ledger.requests.iter().any(|later| {
                later.session_id == one.chat
                    && later.tool_name == one.tool
                    && later.request_id != one.request
                    && later.created_at >= one.asked_at
                    && later.end() == End::Went
                    && match all.iter().find(|it| it.request == later.request_id) {
                        Some(it) => it.follows.is_none() && is_alike(it),
                        None => true,
                    }
            })
        };
        let open = alike.iter().rev().filter(is_fresh);
        let open = open.filter(|one| !has_next(one) && !may_have_gone(one));
        let open = open.take(MOST_COMPARED).map(|one| Open {
            is_named: named == Some(one.request.as_str()),
            earlier: (**one).clone(),
        });
        open.collect()
    }
}

fn end_of(ledger: &Ledger, id: &str) -> Option<End> {
    let request = ledger.requests.iter().find(|r| r.request_id == id);
    request.map(ApprovalRequest::end)
}

/// The one of `open` that `draft` is a new version of. The turn says it, or the
/// words do: at least half of them are the same. `None` when two may be it.
fn pick(open: Vec<Open>, draft: Option<&DraftText>) -> Option<Earlier> {
    let may_be_it = |one: &Open| {
        let Some(draft) = draft else { return false };
        // Nobody can say it of a text that is not known.
        one.earlier
            .seen
            .as_ref()
            .is_none_or(|seen| changed(seen.as_str(), draft.as_str()) != Some(Changed::NewText))
    };
    let (mut named, others): (Vec<Open>, Vec<Open>) =
        open.into_iter().partition(|one| one.is_named);
    if let Some(one) = named.pop() {
        return Some(one.earlier);
    }
    let mut those = others.into_iter().filter(may_be_it);
    let one = those.next()?;
    those.next().is_none().then_some(one.earlier)
}

#[cfg(test)]
#[path = "before_tests.rs"]
mod tests;
