//! How a turn ends in the store, and whether anything of it belongs in the talk.

use rusqlite::{params, Connection};

use super::{cut, hand_offs, hearing, wire_name, Result, RoomStore, STILL_WORKING};
use crate::acp::provider_errors::WENT_IN_CIRCLES;
use crate::crew::rooms::model::{Cause, End, Turn, TurnState, MAX_REPLY_BYTES};

/// What keeps a turn that ends in the talk although it has no words: it left
/// something a person should see ([`RoomStore::did_more`]), handed work on, or
/// began a job.
const DID_MORE: &str = "(did_more
     OR EXISTS (SELECT 1 FROM entry AS handed WHERE handed.from_turn_id = entry.id
         AND handed.state <> 'refused')
     OR EXISTS (SELECT 1 FROM work WHERE work.group_id = entry.group_id
         AND json_extract(work.work_json, '$.turnId') = entry.chat_turn_id))";

/// When a turn that ends with `end` is quiet, as SQL over its row.
fn quiet(end: &End) -> String {
    match end {
        // Late work passes too: a sub-agent reported and its member has nothing
        // to add. The run of a routine is told of in any case.
        End::Passed => format!(
            "((may_pass OR (follows IS NOT NULL AND routine_json IS NULL)) AND NOT {DID_MORE})"
        ),
        // A person's Stop is shown, and a member that works on past the time a
        // group waits has taken the message.
        End::Done(Some(_)) | End::Stopped | End::Failed(STILL_WORKING) => "0".to_string(),
        End::Done(None) | End::Failed(_) | End::InCircles(_) | End::LetGo => {
            format!("(may_pass AND NOT spoke AND NOT {DID_MORE})")
        }
    }
}

/// Whether the reaction of a turn that ends with `end` stays, as SQL over its row.
/// Who broke off before a word has taken nothing and said nothing.
fn keeps_reaction(end: &End) -> &'static str {
    match end {
        End::Done(_) | End::Passed | End::Failed(STILL_WORKING) => "1",
        End::Failed(_) | End::InCircles(_) | End::Stopped | End::LetGo => "spoke",
    }
}

/// The time of what comes into the talk of `group` at `now`, as SQL with both as SQL:
/// the `finished_at` of a turn, and the `created_at` of a message. Every one has it
/// from here: `now`, and after all that came before it in its group. Clients put the
/// talk in this order, so what comes later must never stand over what is there. Two
/// can come in the same millisecond, and an end that could not be saved at once is
/// saved again. A clock that was set back by more than a minute is believed.
pub(super) fn ended_at(group: &str, now: &str) -> String {
    format!(
        "MAX({now}, COALESCE((SELECT MAX(finished_at) + 1 FROM entry AS other
             WHERE other.group_id = {group} AND other.finished_at < {now} + 60000), 0),
         COALESCE((SELECT said.created_at + 1 FROM entry AS said
             WHERE said.group_id = {group} AND said.kind = 'message'
                 AND said.created_at < {now} + 60000 ORDER BY said.seq DESC LIMIT 1), 0))"
    )
}

/// [`ended_at`] for a message, and for turns that are deleted instead.
pub(super) fn ends_at(db: &Connection, group: Option<&str>, now: i64) -> Result<i64> {
    let sql = format!("SELECT {}", ended_at("?1", "?2"));
    db.query_row(&sql, params![group, now], |row| row.get(0))
}

impl RoomStore {
    /// Ends a turn that is in `from`. `None` when it already left it.
    pub fn finish(&self, id: &str, from: TurnState, end: End, now: i64) -> Result<Option<Turn>> {
        let quiet = quiet(&end);
        let keeps_reaction = keeps_reaction(&end);
        let is_by_person = end == End::Stopped;
        let times = match end {
            End::InCircles(times) => Some(times),
            _ => None,
        };
        let (state, text, reason) = match end {
            End::Done(text) => (TurnState::Done, text, None),
            End::Passed => (TurnState::Done, None, None),
            End::Failed(reason) => (TurnState::Failed, None, Some(reason)),
            End::InCircles(_) => (TurnState::Failed, None, Some(WENT_IN_CIRCLES)),
            End::Stopped | End::LetGo => (TurnState::Stopped, None, None),
        };
        // No agent got anything of a turn that no chat took.
        let started_at = if matches!(state, TurnState::Stopped) && !is_by_person {
            "CASE WHEN chat_turn_id IS NULL THEN NULL ELSE started_at END"
        } else {
            "started_at"
        };
        let ended_at = ended_at("entry.group_id", "?7");
        let whole = text.as_deref();
        let kept = whole.map(|text| cut(text, MAX_REPLY_BYTES));
        self.change_and(
            id,
            &format!(
                "state = ?3, text = ?4, truncated = ?5, reason = COALESCE(?6, reason),
                 finished_at = {ended_at}, reaction = CASE WHEN {keeps_reaction} THEN reaction END,
                 times = ?9, waiting = NULL, waits_for = NULL, question_json = NULL,
                 started_at = {started_at}, quiet = {quiet},
                 posted_rev = CASE WHEN ?3 IN ('done', 'failed') AND NOT {quiet} THEN ?2 END"
            ),
            "state = ?8",
            &[
                &wire_name(&state),
                &kept,
                &(kept != whole),
                &reason,
                &now,
                &wire_name(&from),
                &times,
            ],
            |tx, turn| match (from, turn.cause) {
                // A replies turn that ends before it began is not queued again.
                (TurnState::Queued, Cause::Replies) => hand_offs::take(tx, turn).map(|_| ()),
                _ if is_by_person && turn.may_pass => hearing::is_let_be(tx, &turn.request_id),
                _ => Ok(()),
            },
        )
    }
}
