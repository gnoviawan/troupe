//! One run of a group's routine: its sentence goes into the group's
//! conversation, and the run ends with the turn that answers it. The clock and
//! the runs are the automation engine's, who answers and when is the queue's
//! ([`RoomsEngine`]).

use tokio_util::sync::CancellationToken;

use super::rooms::model::{ByRoutine, TurnState};
use super::rooms::{NotPosted, RoomsEngine, Stops};
use super::routine_chat::summary_line;
use super::store::CrewStore;
use crate::automation::engine::{
    GroupPost, RoutinePost, RoutinePostError, RoutineTurn, TurnStarted,
};

pub(super) const NO_CREW: RoutinePostError = RoutinePostError::Unavailable("crew_unavailable");

/// What [`MemberChats::post_in_group`] does on this host.
///
/// [`MemberChats::post_in_group`]: crate::automation::engine::MemberChats::post_in_group
pub(super) async fn run(
    rooms: &RoomsEngine,
    crew: &CrewStore,
    to: GroupPost,
    post: RoutinePost,
    started: TurnStarted,
    cancel: CancellationToken,
) -> Result<RoutineTurn, RoutinePostError> {
    tokio::select! {
        () = rooms.until_open() => {}
        () = cancel.cancelled() => return Err(RoutinePostError::Cancelled),
    }
    let by = ByRoutine {
        id: post.routine_id.to_string(),
        name: post.routine_name,
        run_id: post.run_id.to_string(),
    };
    let posted = rooms.post_routine(&to.group_id, to.answers.as_deref(), &post.text, &by);
    let turn = posted.map_err(|why| not_posted(&by.run_id, &why))?;
    let stops = Stops {
        cancel,
        host: to.host_stops,
    };
    let ended = rooms.routine_ended(&turn.id, started, stops).await;
    // Taken back, stopped with its group, or left to the next start.
    let turn = ended.ok_or(RoutinePostError::Cancelled)?;
    match turn.state {
        TurnState::Done => {
            let crew = crew.state();
            // Whatever is said in a group that keeps to itself stays there.
            let is_open = crew
                .group(&to.group_id)
                .is_some_and(|group| !group.keeps_to_itself);
            let said = turn.text.as_deref().filter(|_| is_open);
            Ok(RoutineTurn {
                summary: said.and_then(summary_line),
                chat_id: turn.chat_id.unwrap_or_default(),
            })
        }
        TurnState::Failed => Err(failed(turn.reason)),
        _ => Err(RoutinePostError::Cancelled),
    }
}

fn not_posted(run: &str, why: &NotPosted) -> RoutinePostError {
    match why {
        NotPosted::Archived => RoutinePostError::Archived,
        NotPosted::NobodyAnswers => RoutinePostError::NobodyAnswers,
        NotPosted::Paused => RoutinePostError::Paused,
        // The routine goes with its group, and the message was the person's to
        // take back.
        NotPosted::GroupGone | NotPosted::TakenBack => RoutinePostError::Cancelled,
        NotPosted::Refused(error) => {
            log::warn!(
                "[crew-routines] run {run} could not post in its group: {}",
                error.code()
            );
            NO_CREW
        }
    }
}

/// Why the turn failed, in the words a client knows from a run in a chat.
fn failed(reason: Option<String>) -> RoutinePostError {
    match reason.as_deref() {
        Some("not_in_group") => RoutinePostError::NobodyAnswers,
        Some("group_deleted") => RoutinePostError::Cancelled,
        Some("member_gone") => RoutinePostError::MemberGone,
        Some("still_working") => RoutinePostError::TimedOut,
        // It waited a day. Its message stands there, so it is no skipped run.
        Some("waited_too_long" | "no_free_place") => {
            RoutinePostError::Failed("member_busy".to_string())
        }
        Some(reason) => RoutinePostError::Failed(reason.to_string()),
        None => RoutinePostError::Failed("turn_failed".to_string()),
    }
}
