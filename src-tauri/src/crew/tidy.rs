//! A person asks a member to tidy its notes: "Ask Mia to tidy up". The press
//! starts an ordinary turn in the member's own chat, and the member does it with
//! `crew_note_change`, which holds it to what the notes say
//! ([`super::remembered`]).

use std::sync::Arc;
use std::time::Duration;

use tokio_util::sync::CancellationToken;
use troupe_crew_words::sent_by_app::TIDY_UP;

use super::chat::AgentResolver;
use super::model::MemberId;
use super::post::{start, StartError, Turn};
use super::store::CrewStore;
use crate::acp::AcpManager;
use crate::web::prompt_turn::{complete_prompt_turn, TurnOrigin};
use crate::web::WsRelaySink;

/// From how many notes on there is something to tidy.
const FEWEST_NOTES: usize = 60;
/// Or from how many bytes of them.
const FEWEST_BYTES: usize = 16 * 1024;

/// Starts the id of the turn. Not "crew-": that is a turn in a group.
const TIDY_TURN: &str = "notes-tidy-";

/// What the member reads before it.
const HOW: &str = "The user pressed a button that asks you to tidy up your notes in MEMORY.md. Do \
it with the crew_note_change tool, one note at a time, and do not write the file yourself. Put \
notes that say the same into one of them and drop the others: change the note that stays before \
you drop another. When two notes contradict each other, keep the newer one. Drop what is over or \
what only one task needed. Leave every other note alone, and when you are not sure, leave the \
note. New words may only have numbers, dates and addresses that stand in your notes, so write \
with the words that the notes have. Notes that the user wrote stay: go on with the next one when \
a call is refused. Do no other work. At the end say in one or two sentences what you did, in the \
language you speak with the user. The user sees each change and can take it back, and does not \
see this block.";

/// Whether there is so much in the notes that a person is offered this.
pub(super) fn is_worth_it(notes: usize, bytes: usize) -> bool {
    notes >= FEWEST_NOTES || bytes >= FEWEST_BYTES
}

/// Whether the member tidies its notes in `turn`.
pub(super) fn is_tidy_turn(turn: &str) -> bool {
    turn.starts_with(TIDY_TURN)
}

/// Asks `member` to tidy its notes and answers its chat once its agent accepted
/// it. A member at work, in this chat or in another, is busy: this waits for
/// nobody.
pub async fn ask(
    acp: &Arc<AcpManager>,
    relay: &Arc<WsRelaySink>,
    store: &Arc<CrewStore>,
    member: &MemberId,
    resolve: AgentResolver<'_>,
) -> Result<String, StartError> {
    let hire = store.hire_of(member).ok_or(StartError::MemberGone)?;
    if store.is_at_work(&hire) {
        return Err(StartError::Busy);
    }
    let turn = Turn {
        content: format!("<troupe-tidy>\n{HOW}\n</troupe-tidy>\n{TIDY_UP}"),
        pictures: Vec::new(),
        record: TIDY_UP.to_string(),
        turn_id: format!("{TIDY_TURN}{}", uuid::Uuid::new_v4()),
        origin: TurnOrigin::User,
        sent_for: None,
        // The person pressed a button. None of these words are theirs.
        said: None,
        max_wait: Duration::ZERO,
        still_wanted: None,
        from_phone: None,
        on_taken: None,
    };
    let never = CancellationToken::new();
    let started = start(acp, relay, store, member, resolve, turn, &never).await?;
    if let Some(running) = started.running {
        let acp = Arc::clone(acp);
        tokio::spawn(async move {
            if complete_prompt_turn(&acp, running).await.is_err() {
                log::warn!("[crew] a turn that tidies notes failed");
            }
        });
    }
    log::info!("[crew] {member} was asked to tidy its notes");
    Ok(started.chat.0)
}

#[cfg(test)]
#[path = "tidy_tests.rs"]
mod tests;
