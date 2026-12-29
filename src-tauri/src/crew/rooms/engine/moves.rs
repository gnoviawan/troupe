//! Turns the host starts to go on with a member's work. It cuts a turn off
//! to move the chat to another account and goes on in a new turn, which is
//! still the same row here.

use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

use super::RoomsEngine;
use crate::acp::chat_turn::live_owner;
use crate::acp::provider_errors::WENT_IN_CIRCLES;
use crate::acp::SessionId;
use crate::crew::rooms::model::End;
use crate::crew::rooms::sink::{How, Over};

/// Why a turn failed that the host cut off and could not go on with.
pub(super) const MOVE_FAILED: &str = "account_move_failed";

impl RoomsEngine {
    /// Whether the host moves `chat` to another agent now.
    pub(in crate::crew::rooms) fn is_moving(&self, chat: &str) -> bool {
        self.acp.is_host_moving(chat)
    }

    /// Ends the work that `turn` was cut off from when the move of `chat` is
    /// over and nothing went on with it.
    pub(in crate::crew::rooms) fn watch_move(&self, chat: &str, turn: &str) {
        let Some(runtime) = self.runtime.get() else {
            self.sink.move_over(chat, turn);
            return;
        };
        let (acp, sink) = (self.acp.clone(), self.sink.clone());
        let (chat, turn) = (chat.to_string(), turn.to_string());
        runtime.spawn(async move {
            // A move ends after its next turn was accepted.
            acp.host_move_over(&chat).await;
            sink.move_over(&chat, &turn);
        });
    }

    /// How the turn `root` of `chat` ended after the host cut it off to move the
    /// chat. `None` when the host did not.
    pub(super) async fn after_move(
        &self,
        root: &str,
        chat: &str,
        mut end: oneshot::Receiver<Over>,
        cancel: &CancellationToken,
    ) -> Option<(End, String)> {
        let over = match end.try_recv() {
            Ok(over) => over,
            Err(oneshot::error::TryRecvError::Closed) => return None,
            Err(oneshot::error::TryRecvError::Empty) => {
                if !self.sink.goes_on(chat, root) {
                    // The chat may hear of the cut later than this.
                    if !self.is_moving(chat) {
                        return None;
                    }
                    self.watch_move(chat, root);
                }
                log::info!("[crew-rooms] a turn goes on after its chat moved");
                let mut stopped = false;
                loop {
                    tokio::select! {
                        biased;
                        over = &mut end => break over.ok()?,
                        () = cancel.cancelled(), if !stopped => {
                            stopped = true;
                            self.cancel_work(chat, root);
                        }
                    }
                }
            }
        };
        if over.turn == root && over.how != How::MoveFailed {
            return None;
        }
        let end = match over.how {
            How::Done => End::Done(self.reply(chat, over.turn.clone()).await),
            How::Cancelled => End::Stopped,
            How::MoveFailed => End::Failed(MOVE_FAILED),
            How::Failed if self.is_shutting_down() => End::Failed("host_stopped"),
            How::Failed => End::Failed("turn_failed"),
            How::InCircles => End::Failed(WENT_IN_CIRCLES),
        };
        Some((end, over.turn))
    }

    /// Cancels what goes on with the turn `root` in `chat`: the turn that
    /// runs now, or the next one while the chat is moved.
    pub(in crate::crew::rooms) fn cancel_work(&self, chat: &str, root: &str) {
        let runs = self.sink.stop(chat, root).is_some();
        let Some(runtime) = self.runtime.get().filter(|_| runs) else {
            return;
        };
        let (acp, sink) = (self.acp.clone(), self.sink.clone());
        let (chat, root) = (SessionId(chat.to_string()), root.to_string());
        runtime.spawn(async move {
            let Some(agent) = live_owner(&acp, &chat).await else {
                return;
            };
            // The chat may be on other work by now, and the driver compares
            // the turn once more.
            let Some(turn) = sink.stop(&chat.0, &root) else {
                return;
            };
            // Work an agent does by itself is no turn that could be cancelled.
            let alone = sink.late(&chat.0).is_some_and(|late| late.unprompted);
            let cancelled = if alone {
                acp.cancel_prompt(&agent, chat).await
            } else {
                acp.cancel_turn(&agent, chat, turn).await.map(|_| ())
            };
            if cancelled.is_err() {
                log::warn!("[crew-rooms] a turn did not take the cancel");
            }
        });
    }
}
