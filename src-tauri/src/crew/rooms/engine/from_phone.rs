//! What the user wrote in a messenger on their phone, as the messenger hands it
//! over (`crate::crew::messenger`): a turn in the member's own chat, or a message
//! to a group.

use std::sync::Arc;

use agent_client_protocol::v1::schema::StopReason;
use base64::Engine as _;
use tokio_util::sync::CancellationToken;
use troupe_protocol::ws::CrewWorkAnswer;

use super::arriving::{Upload, MAX_PART_BYTES};
use super::in_chat::{work_for, WorkFor};
use super::{PhoneEnd, RoomsEngine};
use crate::acp::provider_errors::in_circles;
use crate::crew::from_phone::{late_line, FromPhone};
use crate::crew::messenger::Kind;
use crate::crew::post::{self, StartError};
use crate::crew::rooms::files::RoomFile;
use crate::crew::rooms::model::{Cause, End, Entry, RoomError, Turn, Via, Wrote};
use crate::crew::rooms::works::Press;
use crate::crew::{CrewState, CrewStore, MemberId};
use crate::web::prompt_turn::complete_prompt_turn;
use crate::web::WsRelaySink;

/// What a member's own chat does now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Own {
    Free,
    AtWork,
    /// It asked something, or wants to do something.
    WaitsForUser,
    /// Its AI reached its limit, and goes on by itself at this time (epoch ms).
    AtLimit(u64),
}

/// A message to a group.
pub(crate) struct ToGroup<'a> {
    pub group: &'a str,
    pub text: &'a str,
    pub mentions: &'a [String],
    pub files: &'a [String],
    /// So sending it twice stores it once.
    pub command: &'a str,
    pub kind: Kind,
    pub written_at: i64,
}

impl RoomsEngine {
    pub(crate) fn crew_now(&self) -> CrewState {
        self.crew.state()
    }

    pub(crate) fn crew_store(&self) -> &Arc<CrewStore> {
        &self.crew
    }

    pub(crate) fn screens(&self) -> &Arc<WsRelaySink> {
        &self.relay
    }

    /// Whether a turn from the phone can begin at all: the crew can be changed,
    /// what a stopped host left is over, and the host does not go down.
    pub(crate) fn takes_from_phone(&self) -> bool {
        self.is_open() && self.crew.writable().is_ok() && !self.is_shutting_down()
    }

    /// What the member `id` does in its own chat.
    pub(crate) fn own_chat_of(&self, id: &str) -> Own {
        let crew = self.crew.state();
        let chat = crew.member(id).and_then(|member| member.chat_id.as_deref());
        let Some(chat) = chat else {
            return Own::Free;
        };
        if let Some(at) = self.sink.resumes_at(chat) {
            Own::AtLimit(at)
        } else if self.relay.waits_for_user(chat) {
            Own::WaitsForUser
        } else if self.sink.is_busy(chat) {
            Own::AtWork
        } else {
            Own::Free
        }
    }

    /// Whether the member `id` is at work, wherever that is.
    pub(crate) fn is_at_work(&self, id: &str) -> bool {
        let crew = self.crew.state();
        let own = crew.member(id).and_then(|member| member.chat_id.as_ref());
        let others = crew.place_chats.iter().filter(|chat| chat.member_id == id);
        let mut chats = own.into_iter().chain(others.map(|chat| &chat.chat_id));
        chats.any(|chat| self.sink.is_busy(chat))
    }

    /// Stops what the member `id` does in its own chat for a message from the
    /// phone, a job included. Answers whether there was anything.
    pub(crate) fn stop_own(&self, id: &str) -> bool {
        let crew = self.crew.state();
        let chat = crew.member(id).and_then(|member| member.chat_id.as_deref());
        let Some(chat) = chat else {
            return false;
        };
        let is_from_there = |turn: &str| {
            let whom = work_for(Some(self), Some(self.crew.as_ref()), turn);
            matches!(whom, WorkFor::Phone(_))
        };
        let mut stopped = false;
        for work in self.store.open_works().unwrap_or_default() {
            if work.chat_id == chat && work.is_running() && is_from_there(work.goes_on_from()) {
                let stop = Press {
                    work: &work.id,
                    rev: work.rev,
                    answer: CrewWorkAnswer::Stop,
                    rounds: None,
                    command: None,
                };
                stopped |= self.answer_work(&stop).is_ok();
            }
        }
        if let Some(root) = self.sink.open_root(chat).filter(|root| is_from_there(root)) {
            self.cancel_work(chat, &root);
            stopped = true;
        }
        stopped
    }

    /// Runs `turn` in the own chat that `member` has now, to its end. The error
    /// says why it did not begin. What was already there under its id is not run
    /// again.
    pub(in crate::crew) async fn run_from_phone(
        self: &Arc<Self>,
        member: &MemberId,
        turn: post::Turn,
        cancel: &CancellationToken,
    ) -> Result<PhoneEnd, StartError> {
        let chat = self
            .crew
            .state()
            .member(member.as_str())
            .and_then(|member| member.chat_id.clone());
        // What was there before, the user sees only in Troupe.
        let is_read = chat.is_none_or(|chat| !self.relay.has_unread(&chat));
        let root = turn.turn_id.clone();
        let started = post::start(
            &self.acp,
            &self.relay,
            &self.crew,
            member,
            self.resolve.as_ref(),
            turn,
            cancel,
        )
        .await?;
        let chat = started.chat.0.as_str();
        let Some(running) = started.running else {
            return Ok(PhoneEnd::Said(self.said_in(chat, &root, is_read).await));
        };
        let over = self.sink.end_of(chat, &root);
        // Detached: the turn ends also when nobody waits for it here any more.
        let acp = Arc::clone(&self.acp);
        let mut ending = tokio::spawn(async move { complete_prompt_turn(&acp, running).await });
        let mut asked_to_stop = false;
        let ended = loop {
            tokio::select! {
                biased;
                ended = &mut ending => break ended,
                () = cancel.cancelled(), if !asked_to_stop => {
                    asked_to_stop = true;
                    let turn = root.clone();
                    let chat = started.chat.clone();
                    if self.acp.cancel_turn(&started.agent, chat, turn).await.is_err() {
                        log::warn!("[crew-rooms] a turn from the phone did not take the cancel");
                    }
                }
            }
        };
        let cut_off = !matches!(&ended, Ok(Ok(reason)) if *reason != StopReason::Cancelled);
        if cut_off && !self.is_shutting_down() {
            if let Some((end, last)) = self.after_move(&root, chat, over, cancel).await {
                return Ok(match end {
                    End::Done(_) | End::Passed => {
                        let said = self.said_in(chat, &last, is_read).await;
                        PhoneEnd::Said(said.map(|mut said| {
                            // It may have made some before it was cut off.
                            said.said_in.turns.push(root);
                            said
                        }))
                    }
                    End::Stopped | End::LetGo => PhoneEnd::Stopped,
                    End::Failed(_) if self.is_shutting_down() => PhoneEnd::HostStopped,
                    End::InCircles(times) => PhoneEnd::InCircles(times),
                    End::Failed(_) => PhoneEnd::Failed,
                });
            }
        }
        Ok(match ended {
            Ok(Ok(reason)) if reason != StopReason::Cancelled => {
                PhoneEnd::Said(self.said_in(chat, &root, is_read).await)
            }
            _ if self.is_shutting_down() => PhoneEnd::HostStopped,
            Ok(Ok(_)) => PhoneEnd::Stopped,
            Ok(Err(error)) => in_circles(&error).map_or(PhoneEnd::Failed, PhoneEnd::InCircles),
            Err(_) => PhoneEnd::Failed,
        })
    }

    /// [`Self::send_message`] for what was written on the phone.
    pub(crate) fn send_from_phone(&self, sent: &ToGroup<'_>) -> Result<Vec<Entry>, RoomError> {
        let via = Via {
            messenger: sent.kind.id(),
            written_at: sent.written_at,
        };
        self.send_message(Wrote {
            group: sent.group,
            text: sent.text,
            mentions: sent.mentions,
            files: sent.files,
            command: Some(sent.command),
            via: Some(via),
            new_topic: false,
            of_ai: false,
        })
    }

    /// Keeps a whole file for a message to `group`, under `id`. One that is there
    /// already stays.
    pub(crate) fn take_file(
        &self,
        group: &str,
        id: &str,
        name: &str,
        mime_type: &str,
        bytes: &[u8],
    ) -> Result<Option<RoomFile>, RoomError> {
        let mut offset = 0;
        loop {
            let part = &bytes[offset..bytes.len().min(offset + MAX_PART_BYTES)];
            let received = self.take_part(&Upload {
                group,
                id,
                name,
                mime_type,
                size: bytes.len() as u64,
                offset: offset as u64,
                data: &base64::engine::general_purpose::STANDARD.encode(part),
            })?;
            offset += part.len();
            if received.file.is_some() || offset >= bytes.len() {
                return Ok(received.file);
            }
        }
    }

    /// Stops what the last message from the phone to `group` began. Answers how
    /// many turns were open.
    pub(crate) fn stop_in_group(&self, group: &str) -> Result<usize, RoomError> {
        match self.store.last_from_phone(group)? {
            Some(message) => self.stop_request(&message),
            None => Ok(0),
        }
    }

    /// What the member is told of the message that `turn` answers, when the user
    /// wrote that on their phone.
    pub(super) fn written_on_phone(&self, turn: &Turn) -> rusqlite::Result<Option<FromPhone>> {
        if turn.cause != Cause::Message || turn.group_id.is_none() {
            return Ok(None);
        }
        let Some((messenger, written_at, sent_at)) = self.store.written_in(&turn.request_id)?
        else {
            return Ok(None);
        };
        Ok(Kind::find(&messenger).map(|kind| FromPhone {
            kind,
            written: late_line(written_at, sent_at),
        }))
    }
}
