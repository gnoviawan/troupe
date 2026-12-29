//! `CrewUntilDone` frames: a member offers to go on with a job or says how far
//! it is. Logs hold ids and codes, never what the job is about.

use serde_json::json;
use troupe_protocol::ws::{work_progress, CrewWorkState};

use super::crew::refusal;
use super::HostPlanServer;
use crate::acp::host_mcp::crew_until_done::{UntilDoneInput, UntilDoneNext};
use crate::acp::host_mcp::FrameReply;
use crate::crew::rooms::model::RoomError;
use crate::crew::rooms::works::{Wish, WorkError};
use crate::crew::rooms::{Answered, Quote, UntilDone, UntilDoneError, UntilDonePart};

const OFFERED: &str = "The user now sees a button to let you go on. Finish your reply, and do not \
                       ask in words.";
const GOES_ON: &str = "Finish your reply now. Troupe goes on with the job by itself.";
const RESULT: &str = "Your reply is the result now: write it whole. Troupe may ask you to look at \
                      it once more.";
const ASKS: &str = "Ask it in your reply. The job stands still until the user answers.";
const CANNOT: &str = "Say in your reply what is in the way. The job stands still until the user \
                      lets you go on.";
const LATER: &str = "Finish your reply now. Troupe has you look again later.";
const STANDS_STILL: &str = "Your list is kept. Finish your reply. The job stands still until the \
                            user answers or lets you go on.";
const STOPPED: &str = "The job is stopped. Finish your reply.";
const NOT_SAID: &str = "The words in user_said are not in the user's message, so they count for \
                        nothing.";
const NOT_THERE: &str = "notThere: these files are not in your home folder or are empty, so their \
                         parts are open. Repair it now and call again, or do them in the next \
                         round.";
const NOT_OPENED: &str = "notOpened: Troupe did not see you open the links of these parts. Open \
                          them and call again if you can.";
const LEFT_OUT: &str = "leftOut: you did not list these parts, so they count as open. List them \
                        with the same words.";

impl HostPlanServer {
    /// `crew_until_done` from the chat `session_id`.
    pub(super) async fn until_done(
        &self,
        agent_id: &str,
        session_id: &str,
        input: Option<UntilDoneInput>,
    ) -> FrameReply {
        let Some(input) = input else {
            return FrameReply::err("a frame about a job needs its goal and its parts");
        };
        let told = if self.is_only_one_at_work(agent_id, session_id) {
            until_done(session_id, input).await
        } else {
            Err(UntilDoneError::NoTurn)
        };
        match told {
            Ok(answered) => reply(&answered),
            Err(error) => {
                let session = crate::logging::redact_session_id(session_id);
                let code = error.code();
                log::warn!("[host-mcp] crew_until_done refused for session {session}: {code}");
                if let UntilDoneError::Work(WorkError::Room(RoomError::Store(cause))) = &error {
                    log::warn!("[host-mcp] the crew's store failed: {cause}");
                }
                refusal(code, &error.to_string())
            }
        }
    }
}

async fn until_done(chat: &str, input: UntilDoneInput) -> Result<Answered, UntilDoneError> {
    let is_member =
        crate::crew::installed().is_some_and(|crew| crew.member_working_in(chat).is_some());
    if !is_member {
        return Err(UntilDoneError::NotAMemberChat);
    }
    let rooms = crate::crew::rooms::installed().ok_or(RoomError::Unavailable)?;
    let (chat, call) = (chat.to_string(), call(input));
    // SQLite and the disk may take a while, and this thread serves every chat.
    let told = tokio::task::spawn_blocking(move || rooms.until_done(&chat, call));
    told.await.map_err(|_| {
        // Not the error: a panic's message can hold a text of the job.
        log::error!("[host-mcp] crew_until_done stopped");
        RoomError::Unavailable
    })?
}

fn call(input: UntilDoneInput) -> UntilDone {
    let parts = input.parts.into_iter().map(|part| UntilDonePart {
        text: part.text,
        done: part.done,
        proof: part.proof,
    });
    UntilDone {
        goal: input.goal,
        total: input.total,
        parts: parts.collect(),
        next: match input.next {
            UntilDoneNext::GoOn => Wish::GoOn,
            UntilDoneNext::Done => Wish::Done,
            UntilDoneNext::AskUser => Wish::AskUser,
            UntilDoneNext::Wait => Wish::Wait,
            UntilDoneNext::Cannot => Wish::Cannot,
            UntilDoneNext::UserStopped => Wish::UserStopped,
        },
        why: input.why,
        look_again_in: input.look_again_in,
        user_said: input.user_said,
    }
}

fn reply(answered: &Answered) -> FrameReply {
    let work = &answered.work;
    let (done, total) = work_progress(&work.parts, work.total);
    let next = match (work.state, work.wish) {
        (CrewWorkState::Offered, _) => OFFERED,
        (CrewWorkState::Ended, _) => STOPPED,
        (_, Some(Wish::Done)) if done == total => RESULT,
        (_, Some(Wish::AskUser)) => ASKS,
        (_, Some(Wish::Cannot)) => CANNOT,
        (_, Some(Wish::Wait)) => LATER,
        (CrewWorkState::Halted, None) => STANDS_STILL,
        _ => GOES_ON,
    };
    let notes = [
        (answered.quote == Quote::NotFound, NOT_SAID),
        (!answered.not_there.is_empty(), NOT_THERE),
        (!answered.not_opened.is_empty(), NOT_OPENED),
        (!answered.left_out.is_empty(), LEFT_OUT),
        (true, next),
    ];
    let notes = notes.into_iter().filter(|(is_true, _)| *is_true);
    let notes: Vec<&str> = notes.map(|(_, note)| note).collect();
    FrameReply::ok_with(json!({
        "state": work.state,
        "done": done,
        "total": total,
        "round": work.rounds,
        "rounds": work.rounds_max,
        "notThere": answered.not_there,
        "notOpened": answered.not_opened,
        "leftOut": answered.left_out,
        "note": notes.join(" "),
    }))
}

#[cfg(test)]
#[path = "until_done_tests.rs"]
mod tests;
