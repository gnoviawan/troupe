//! One turn, from the free member to the answer in the group.
//!
//! What happens, in this order. "Told" is what the store keeps of it, and what
//! a host that stops there finds at its next start.
//!
//! | # | What | Told | A host that stops here |
//! |---|------|------|------------------------|
//! | 1 | Take: the chat for this place is free, and so is a place of the member and of the host ([`super::places`]) | `running`, `start_rev`: up to there it hears what was posted | Queues the turn again: no agent got anything of it |
//! | 2 | Hold a place for the agent of that chat ([`crate::crew::open_agents`]) | `started_at` | Fails the turn (`host_stopped`). It is never sent twice; the user tries again |
//! | 3 | Open the chat for the place, a new one when there is none, its session is gone or a new topic began ([`super::topic`]) | The crew record gets the chat before anybody writes in it | As 2. The next turn finds the chat, still empty, and opens another |
//! | 4 | Write the texts and put the files in the member's home. They go by what this very chat holds | `ends_it` when they say that the member's reaction ends the matter | As 2 |
//! | 5 | Prompt. The agent takes it | `chat_id`, `chat_turn_id`: from here on the chat has heard what was posted up to `start_rev` | As 2, and Try again says in the same chat that it is a second try |
//! | 5 | The agent says that it had lost the chat before the prompt, and the chat has nothing of it ([`super::lost_session`]) | `chat_id` and `chat_turn_id` go; 2 to 5 once more, under another `chat_turn_id`, and no third time | As 2 |
//! | 6 | The member works. It hands off, asks, and waits for answers | `worked` with its first tool, hand-offs, `question`; requests in their own ledger | As 2. What it asked is over |
//! | 7 | The turn ends, also after the host moved the chat to another account | `done` and the last words, or `failed` or `stopped` | The answer is in the chat only; as 2 |
//! | 8 | The chat goes on: a sub-agent reports, an edited draft goes out | An entry of its own ([`super::late`]), from its first words or question on | Fails that entry. An owed report comes again and gets a new one |
//!
//! A message that names nobody is heard by everyone in the group, and each member
//! may pass ([`super::hearing`]). For such a turn (`may_pass`) the steps are the
//! same, with these besides:
//!
//! | # | What | Told | A host that stops here |
//! |---|------|------|------------------------|
//! | 0 | The message is posted with a turn for each who hears it | `answer_due` on the message, `may_pass` on the turns, all at once | Starts the turns that are queued |
//! | 1 | The member is paused or has no place for it: it is let go and reads the message later. Work in one other place is no reason, and neither is the message before it, as long as the member decides on that. Then it waits, as for a place on the host | `stopped` and `quiet`, without `started_at` | As 0 for the others |
//! | 6 | A person can read its first words, or it does something a person should see: asks, suggests a skill or a routine, changes something without asking | `spoke`, `did_more` | As 2. The turn is `quiet` when it has neither, handed nothing on and began no job |
//! | 7 | It ends without words. What it made and noted is looked for, for a moment | `did_more` when there is something | As 6. Files that are found only at the next start leave it `quiet` |
//! | 7 | It passed, or ended before it said or did anything | `quiet`, with no text and no `posted_rev` | - |
//! | 9 | All of them are over and nobody took the message, also not the lead with a reaction alone: one ordinary turn for the lead | `answer_due` goes as that turn is queued, in one transaction | Queues it at its next start. It runs as in the table above and is queued once |
//!
//! Each of them, and who is asked by name, may put an emoji on the message. It is
//! `reaction` on the turn from the moment its sign is whole in 6, before the words
//! after it show. It goes with a turn that is stopped or fails before it said
//! anything.
//!
//! A person's Stop on one of them, or on the message, takes `answer_due` away with
//! the end of the turn, and so does taking the message back.
//!
//! How many of these run at once is in [`crate::crew::rooms::who_first`]: one per
//! chat, two per member, and as many on the host as its memory allows. The
//! member's personal chat takes no part in it and answers meanwhile. A taken
//! turn that finds no place for its agent, or whose chat turns out to be busy,
//! goes back to the queue, with everything of 1 and 2 undone. From 5 on what
//! its chat works on holds the place of 1; it lends it while the member waits
//! for the user, and takes it back with the answer.

use std::sync::Arc;
use std::time::Duration;

use agent_client_protocol::v1::schema::StopReason;
use tokio_util::sync::CancellationToken;

use super::{log_turn, now, Outcome, RoomsEngine, MAX_RUN};
use crate::acp::host_mcp::chat_reader::turn_reply;
use crate::acp::provider_errors::in_circles;
use crate::acp::{AgentId, SessionId};
use crate::crew::asking::CannotAsk;
use crate::crew::picks;
use crate::crew::place::Place;
use crate::crew::post::{self, StartError, Started};
use crate::crew::rooms::model::{chat_turn_id, Cause, End, Turn, Wait, Waiting};
use crate::crew::rooms::store::STILL_WORKING;
use crate::crew::skills::own_words;
use crate::crew::MemberId;
use crate::web::prompt_turn::complete_prompt_turn;

/// What became of a turn that a chat got.
pub(super) enum Went {
    Over(Outcome),
    /// See [`super::lost_session`].
    NeverRan,
}

impl RoomsEngine {
    pub(super) async fn deliver(
        self: &Arc<Self>,
        turn: &Turn,
        cancel: &CancellationToken,
    ) -> Outcome {
        let chat_turn = chat_turn_id(&turn.id);
        match self.try_in_chat(turn, &chat_turn, cancel).await {
            Went::Over(outcome) => outcome,
            Went::NeverRan => self.once_more(turn, cancel).await,
        }
    }

    /// Runs `turn` in the member's chat, which has it as `root`.
    pub(super) async fn try_in_chat(
        self: &Arc<Self>,
        turn: &Turn,
        root: &str,
        cancel: &CancellationToken,
    ) -> Went {
        let started = match self.post(turn, root, cancel).await {
            Ok(started) => started,
            Err(outcome) => return Went::Over(outcome),
        };
        let Some(running) = started.running else {
            log::warn!("[crew-rooms] the chat already had turn {}", turn.id);
            return Went::Over(Outcome::Ended(End::Failed("turn_failed")));
        };
        let chat = &started.chat.0;
        self.keep_ran_on(turn, &started.agent, &started.chat).await;
        match self.store.accepted_as(&turn.id, chat, root) {
            Ok(Some(turn)) => {
                log_turn("started", &turn);
                self.send_changes(&[turn]);
            }
            Ok(None) => {}
            Err(error) => {
                log::warn!(
                    "[crew-rooms] the chat of turn {} was not saved: {error}",
                    turn.id
                );
                // Saved with the end instead.
                if let Some(active) = self.active.lock().get_mut(&turn.id) {
                    active.unsaved = Some((chat.clone(), root.to_string()));
                }
            }
        }
        let end = self.sink.end_of(chat, root);
        // Detached: a turn that outlives the wait still ends and frees the
        // chat.
        let acp = Arc::clone(&self.acp);
        let mut ending = tokio::spawn(async move { complete_prompt_turn(&acp, running).await });
        let time_limit = tokio::time::sleep(MAX_RUN);
        tokio::pin!(time_limit);
        let out_of_time = || {
            // The group still gets what the member says from now on.
            if turn.group_id.is_some() {
                self.sink.outlives_its_turn(chat, root);
            }
            self.sink.lets_others_go(chat, root);
            Went::Over(Outcome::Ended(End::Failed(STILL_WORKING)))
        };
        let mut asked_to_stop = false;
        let ended = loop {
            tokio::select! {
                // A turn that ended is not cancelled: the chat may already
                // run the next one.
                biased;
                ended = &mut ending => break ended,
                () = cancel.cancelled(), if !asked_to_stop => {
                    asked_to_stop = true;
                    self.stop_chat(root, &started.agent, &started.chat).await;
                }
                () = &mut time_limit => return out_of_time(),
            }
        };
        if let Ok(Err(error)) = &ended {
            if self.never_ran(turn, (chat, root), error, cancel).await {
                return Went::NeverRan;
            }
        }
        let cut_off = !matches!(&ended, Ok(Ok(reason)) if *reason != StopReason::Cancelled);
        if cut_off && !self.is_shutting_down() {
            let moved = tokio::select! {
                moved = self.after_move(root, chat, end, cancel) => moved,
                () = &mut time_limit => return out_of_time(),
            };
            if let Some((end, _)) = moved {
                return Went::Over(Outcome::Ended(end));
            }
        }
        Went::Over(Outcome::Ended(match ended {
            Ok(Ok(reason)) if reason != StopReason::Cancelled => {
                End::Done(self.reply(chat, root.to_string()).await)
            }
            _ if self.is_shutting_down() => End::Failed("host_stopped"),
            // Someone stopped it, here or in the chat itself.
            Ok(Ok(_)) => End::Stopped,
            Ok(Err(error)) => in_circles(&error).map_or(End::Failed("turn_failed"), End::InCircles),
            Err(_) => End::Failed("turn_failed"),
        }))
    }

    /// Keeps which AI and model give the answer. The member may get another one
    /// later, and this answer still came from this one.
    async fn keep_ran_on(&self, turn: &Turn, agent: &AgentId, chat: &SessionId) {
        let Some(ran_on) = picks::runs_on(&self.acp, agent, chat).await else {
            return;
        };
        if let Err(error) = self.store.set_ran_on(&turn.id, &ran_on) {
            log::warn!(
                "[crew-rooms] what turn {} runs on was not saved: {error}",
                turn.id
            );
        }
    }

    /// Hands the turn to the member's chat as `chat_turn`, with one try at a busy
    /// one.
    async fn post(
        self: &Arc<Self>,
        turn: &Turn,
        chat_turn: &str,
        cancel: &CancellationToken,
    ) -> Result<Started, Outcome> {
        let failed = |reason| Outcome::Ended(End::Failed(reason));
        let member = MemberId::parse(&turn.member_id).map_err(|_| failed("member_gone"))?;
        let place = self.place_for(turn).map_err(|error| {
            log::warn!(
                "[crew-rooms] where turn {} runs is not known: {error}",
                turn.id
            );
            Outcome::Wait(Waiting::Busy.into())
        })?;
        let before_topic = self.leaves_for_topic(turn, &place).await?;
        let refused = |error| self.not_started(turn, &place, error);
        let _agent = post::hold_place(&self.acp, &self.crew, &member, &place)
            .await
            .map_err(refused)?;
        self.begin(turn)?;
        // First, because the text depends on what the chat holds.
        let opened = post::open(
            &self.acp,
            &self.crew,
            &member,
            &place,
            self.resolve.as_ref(),
            turn.origin(),
            before_topic.as_ref().map(|before| &before.chat),
        )
        .await
        .map_err(refused)?;
        if opened.is_new {
            log::info!("[crew-rooms] turn {} begins a new chat", turn.id);
            // The member's job goes on there, and it may report at once.
            self.end_works_left();
            if before_topic.is_some_and(|before| before.runs_command) {
                match self.store.stopped_commands(&turn.id) {
                    Ok(changed) => self.send_changes(changed.as_slice()),
                    Err(error) => log::warn!(
                        "[crew-rooms] that turn {} stopped a command was not saved: {error}",
                        turn.id
                    ),
                }
            }
        }
        if opened.replaces_lost {
            match self.store.began_new_chat(&turn.id) {
                Ok(changed) => self.send_changes(changed.as_slice()),
                Err(error) => log::warn!(
                    "[crew-rooms] that turn {} begins a new chat was not saved: {error}",
                    turn.id
                ),
            }
        }
        let (mut content, mut record) = self.texts(turn, &opened.chat.0).map_err(failed)?;
        let files = self.bring_files(turn, &opened.chat.0).await;
        let files = files.map_err(|error| {
            log::warn!("[crew-rooms] files of turn {} not read: {error}", turn.id);
            failed("turn_failed")
        })?;
        if !files.names.is_empty() {
            record.push_str(&format!("\n\n{}", files.names));
        }
        if !files.block.is_empty() {
            content.push_str(&format!("\n{}", files.block));
        }
        let from_phone = self.written_on_phone(turn).map_err(|error| {
            log::warn!(
                "[crew-rooms] where turn {} was written is not known: {error}",
                turn.id
            );
            failed("turn_failed")
        })?;
        let request = post::Turn {
            content,
            pictures: files.pictures,
            record,
            turn_id: chat_turn.to_string(),
            origin: turn.origin(),
            sent_for: Some(turn.sent_for()),
            said: self.said(turn),
            max_wait: Duration::ZERO,
            still_wanted: None,
            from_phone,
            on_taken: None,
        };
        post::send(
            &self.acp,
            &self.relay,
            &self.crew,
            &member,
            opened,
            request,
            cancel,
        )
        .await
        .map_err(refused)
    }

    /// What the user wrote for `turn`, when it answers a message of the user.
    fn said(&self, turn: &Turn) -> Option<String> {
        if turn.cause != Cause::Message || turn.group_id.is_none() {
            return None;
        }
        let written = self.store.typed_text(&turn.request_id);
        let written = written.unwrap_or_else(|error| {
            log::warn!(
                "[crew-rooms] who wrote turn {} is not known: {error}",
                turn.id
            );
            None
        });
        written.as_deref().map(own_words)
    }

    /// Saves that `turn` begins, before any agent starts for it. When that
    /// cannot be saved it waits: a host that stops then would send it twice.
    fn begin(&self, turn: &Turn) -> Result<(), Outcome> {
        match self.store.begin(&turn.id, now()) {
            Ok(Some(begun)) => {
                self.send_changes(&[begun]);
                Ok(())
            }
            // Stopped meanwhile, which is saved already.
            Ok(None) => Err(Outcome::Ended(End::Stopped)),
            Err(error) => {
                log::warn!("[crew-rooms] turn {} could not begin: {error}", turn.id);
                Err(Outcome::Wait(Waiting::Busy.into()))
            }
        }
    }

    /// What becomes of a turn that did not start.
    fn not_started(&self, turn: &Turn, place: &Place, error: StartError) -> Outcome {
        let failed = |reason| Outcome::Ended(End::Failed(reason));
        match error {
            StartError::Busy => Outcome::Wait(Wait::for_place(Some(place.clone()))),
            StartError::KeepsApp => Outcome::Wait(Wait::for_apps(place.clone())),
            StartError::NoRoom => Outcome::Wait(Wait::for_the_host(
                self.at_work_beside(&turn.member_id, place),
            )),
            StartError::Paused => Outcome::Wait(Waiting::Paused.into()),
            StartError::Cancelled => Outcome::Ended(End::Stopped),
            StartError::MemberGone => failed("member_gone"),
            // The agent went down with the host.
            StartError::Unavailable(_) | StartError::CannotAsk(_) if self.is_shutting_down() => {
                failed("host_stopped")
            }
            StartError::CannotAsk(_) => failed(CannotAsk::REASON),
            StartError::Unavailable(reason) => failed(reason),
        }
    }

    /// Cancels the turn `chat_turn` in its chat, when that is what the chat runs.
    /// The chat's driver compares the turn again as it cancels.
    pub(super) async fn stop_chat(&self, chat_turn: &str, agent: &AgentId, chat: &SessionId) {
        if self.sink.running_turn(&chat.0).as_deref() != Some(chat_turn) {
            return;
        }
        let turn_id = chat_turn.to_string();
        let cancelled = self.acp.cancel_turn(agent, chat.clone(), turn_id).await;
        if cancelled.is_err() {
            log::warn!("[crew-rooms] {chat_turn} did not take the cancel");
        }
    }

    /// What the member said in the turn `chat_turn` of `chat`, not in an earlier
    /// one.
    pub(super) async fn reply(&self, chat: &str, chat_turn: String) -> Option<String> {
        let persistence = self.acp.persistence()?;
        match turn_reply(&persistence, chat, chat_turn.clone()).await {
            Ok(reply) => reply.filter(|text| !text.trim().is_empty()),
            Err(_) => {
                log::warn!("[crew-rooms] the reply of {chat_turn} could not be read");
                None
            }
        }
    }
}
