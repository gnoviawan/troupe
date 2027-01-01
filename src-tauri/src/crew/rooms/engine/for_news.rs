//! What the messenger on the phone (`crate::crew::messenger::news`) finds out of
//! work that the person did not ask for there: how a job stands, what a routine
//! brought, and whether they have read it in Troupe since.

use super::for_phone::said_in;
use super::RoomsEngine;
use crate::acp::host_mcp::chat_reader::{talks, turn_records};
use crate::acp::session_persistence::PersistedEventRecord;
use crate::crew::circles::ended_so;
use crate::crew::made::TurnsOf;
use crate::crew::messenger::store::ReadUpTo;
use crate::crew::rooms::model::{Turn, TurnState};
use crate::crew::rooms::pass::without_word;
use crate::crew::rooms::works::Work;
use crate::crew::routine_chat::{is_routine_turn, routine_line, routine_title};

/// What a turn of a routine brought.
pub(crate) struct RoutineSaid {
    /// The routine's name on its line: "Routine · Prices".
    pub title: Option<String>,
    pub text: Option<String>,
    pub end: RoutineEnd,
    /// The same routine has said something after it.
    pub has_newer: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RoutineEnd {
    Well,
    /// With an error, or it was cut off.
    Failed,
    /// Troupe stopped it: the member did the same step again and again.
    InCircles(u32),
}

impl RoomsEngine {
    /// The job `id` as it stands now.
    pub(crate) fn job(&self, id: &str) -> Option<Work> {
        self.store.work(id).unwrap_or_else(|error| {
            log::warn!("[crew-rooms] a job cannot be read: {error}");
            None
        })
    }

    /// The job whose news has the id `notice` ([`Work::notice_id`]).
    pub(crate) fn job_told(&self, notice: &str) -> Option<Work> {
        let (id, rev) = notice.rsplit_once(':')?;
        rev.parse::<u64>().ok()?;
        self.job(id)
    }

    /// How far whoever reads all that `chat` says up to now has read it, or the
    /// `group` it works for. A turn may be told of a moment before its end is
    /// recorded, so that counts as well.
    pub(crate) fn told_up_to(&self, chat: &str, group: Option<&str>) -> Option<ReadUpTo> {
        if let Some(group) = group {
            let mark = self.store.read_mark(group).ok()?;
            return Some(ReadUpTo::Group {
                group: group.to_string(),
                rev: mark.said_rev,
            });
        }
        let head = self.relay.log_head(chat)?;
        Some(ReadUpTo::Chat {
            chat: chat.to_string(),
            log_epoch: head.log_epoch,
            seq: head.head_seq + 1,
        })
    }

    /// Whether the user has read as far as [`Self::told_up_to`] said, on any
    /// device. What was read before this host started it does not know.
    pub(crate) fn has_read(&self, up_to: &ReadUpTo) -> bool {
        match up_to {
            ReadUpTo::Chat {
                chat,
                log_epoch,
                seq,
            } => {
                let mark = self.relay.chat_reads().get(chat);
                mark.is_some_and(|mark| mark.log_epoch == *log_epoch && mark.seq + 1 >= *seq)
            }
            ReadUpTo::Group { group, rev } => {
                let mark = self.store.read_mark(group);
                mark.is_ok_and(|mark| mark.read_rev >= *rev)
            }
        }
    }

    /// What was said in the turn `turn` of a job in `chat`.
    pub(crate) async fn said_in_job(&self, chat: &str, turn: &str) -> Option<String> {
        let said = self.reply(chat, turn.to_string()).await;
        if let Some(said) = without_word(said) {
            return Some(said);
        }
        // The member may have another chat for the group by now.
        let row = self.turn_of(chat, turn).ok().flatten()?;
        row.text.filter(|text| !text.trim().is_empty())
    }

    /// What `turn` of `chat` brought, which goes on with the turn `root` that a
    /// routine began. `None` when the chat has no such turn or cannot be read. Of a
    /// routine in a group the queue knows it.
    pub(crate) async fn routine_said(
        &self,
        chat: &str,
        turn: &str,
        root: &str,
    ) -> Option<RoutineSaid> {
        let row = self.turn_of(chat, turn).ok().flatten();
        if let Some(row) = row.filter(|row| row.routine.is_some()) {
            return self.said_in_group(row);
        }
        let history = self.acp.persistence()?;
        let all = talks(&history, chat).await.ok()?;
        let find = |id: &str| {
            all.iter()
                .rposition(|talk| talk.turn.as_deref() == Some(id))
        };
        let at = find(turn)?;
        let title = find(root).and_then(|at| routine_line(&all[at].asked));
        let has_newer = title.is_some()
            && all[at + 1..].iter().any(|talk| {
                let is_run = talk.turn.as_deref().is_some_and(is_routine_turn);
                is_run && talk.said.is_some() && routine_line(&talk.asked) == title
            });
        let seq = Some(all[at].seq);
        let (records, _) = turn_records(&history, chat, turn, seq).await.ok()?;
        Some(RoutineSaid {
            title: title.map(str::to_string),
            text: all[at].said.clone(),
            end: end_of(&records),
            has_newer,
        })
    }
}

impl RoomsEngine {
    /// The turns that made the files of what a routine brought in `turn` of `chat`.
    pub(crate) fn routine_made_in(&self, chat: &str, turn: &str) -> TurnsOf {
        let row = self.turn_of(chat, turn).ok().flatten();
        let row = row.filter(|row| row.routine.is_some());
        row.map_or_else(|| TurnsOf::one(chat, turn), |row| said_in(&row))
    }

    fn said_in_group(&self, turn: Turn) -> Option<RoutineSaid> {
        let has_newer = self.store.ran_since(&turn).ok()?;
        Some(RoutineSaid {
            title: turn.routine.map(|by| routine_title(&by.name)),
            end: match (turn.state, turn.times) {
                (TurnState::Failed, Some(times)) => RoutineEnd::InCircles(times),
                (TurnState::Failed, None) => RoutineEnd::Failed,
                _ => RoutineEnd::Well,
            },
            text: turn.text.filter(|text| !text.trim().is_empty()),
            has_newer,
        })
    }
}

/// How the turn that `records` begin with ended.
fn end_of(records: &[PersistedEventRecord]) -> RoutineEnd {
    let end = records.iter().find(|one| one.type_ == "prompt_complete");
    if let Some(times) = end.and_then(|end| ended_so(&end.payload)) {
        return RoutineEnd::InCircles(times);
    }
    match end.and_then(|end| end.payload["stopReason"].as_str()) {
        Some("error" | "timeout" | "crashed" | "interrupted") => RoutineEnd::Failed,
        _ => RoutineEnd::Well,
    }
}
