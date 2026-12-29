//! One turn with what the person wrote, from the files of the messages to its
//! end.

use std::sync::Arc;
use std::time::Duration;

use tokio_util::sync::CancellationToken;

use super::super::files_in::{bring, fetch, Fetched, Missing};
use super::super::letter::{message, Letter};
use super::super::routing::{is_gone, To};
use super::super::store::{Inbound, Say};
use super::super::{now, words, Kind};
use super::{answers, at_limit, name, say, Inbox, LATER, SOON};
use crate::crew::from_phone::{late_line, FromPhone};
use crate::crew::post::{self, StartError};
use crate::crew::rooms::files::RoomFile;
use crate::crew::rooms::model::{End, RoomError};
use crate::crew::rooms::{Own, RoomsEngine, ToGroup, HOST_STOPPED};
use crate::crew::MemberId;
use crate::web::prompt_turn::TurnOrigin;

pub(super) struct Delivery {
    pub inbox: Inbox,
    pub rooms: Arc<RoomsEngine>,
    pub kind: Kind,
    pub to: To,
    pub turn_id: String,
    pub messages: Vec<Inbound>,
    pub cancel: CancellationToken,
}

/// What became of it.
enum Ended {
    /// Nothing is left to do, and the person is told this, if anything.
    Over(Option<Box<Say>>),
    /// It did not begin, and may after this time.
    NotYet(Duration),
    /// The host goes down. The next start says so.
    HostStopped,
}

impl Delivery {
    pub(super) async fn run(self) {
        let ended = match self.deliver().await {
            // Or it would wait, and begin after the stop.
            Ended::NotYet(_) if self.cancel.is_cancelled() => Ended::Over(None),
            ended => ended,
        };
        let Ok(store) = self.inbox.messenger.store() else {
            return;
        };
        let (kept, pause) = match ended {
            Ended::Over(say) => {
                let over = store.turn_over(&self.turn_id, say.as_deref(), now());
                (over.map(drop), None)
            }
            Ended::NotYet(pause) => (store.wait_again(&self.turn_id), Some(pause)),
            Ended::HostStopped => return,
        };
        if let Err(error) = kept {
            log::error!("[crew-messenger] the end of a turn was not kept: {error:?}");
        }
        if let Some(pause) = pause {
            tokio::select! {
                () = tokio::time::sleep(pause) => {}
                () = self.cancel.cancelled() => {}
            }
        }
    }

    async fn deliver(&self) -> Ended {
        let Ok(files) = self.fetch_files().await else {
            return Ended::NotYet(LATER);
        };
        let letter = Letter::of(self.messages.iter().filter_map(|one| message(&one.what)));
        if letter.text.is_empty() && files.is_empty() {
            // Its files did not come, and the person was told why.
            return Ended::Over(None);
        }
        match &self.to {
            To::Member(id) => self.to_member(id, letter, files).await,
            To::Group { id, members } => self.to_group(id, members, letter, files).await,
        }
    }

    /// All files that can be had. The person is told of each that cannot.
    async fn fetch_files(&self) -> Result<Vec<Fetched>, Missing> {
        let mut files = Vec::new();
        for one in &self.messages {
            let Some(written) = message(&one.what) else {
                continue;
            };
            for (at, came) in written.files.iter().enumerate() {
                let known_as = format!("{}/{}/{at}", self.turn_id, one.mark.0);
                let words = match fetch(&*self.inbox.courier, came, &known_as).await {
                    Ok(file) => {
                        files.push(file);
                        continue;
                    }
                    Err(Missing::TooBig) => words::FILE_TOO_BIG,
                    Err(Missing::Gone) => words::FILE_IS_GONE,
                    Err(Missing::NoLine) => return Err(Missing::NoLine),
                };
                let id = format!("file:{}:{at}", one.mark.0);
                let say = say(id, words, Some(&self.to), Some(&written.message));
                // Not when the connection was ended meanwhile.
                if let Ok(store) = self.inbox.messenger.store() {
                    if store.is_to_start(&self.turn_id).unwrap_or(false) {
                        let _ = store.post(&say.id, &say.parcel, &say.about, now());
                    }
                }
            }
        }
        Ok(files)
    }

    async fn to_member(&self, id: &str, letter: Letter, files: Vec<Fetched>) -> Ended {
        let Ok(member) = MemberId::parse(id) else {
            return self.gone();
        };
        let (crew, whose) = (Arc::clone(self.rooms.crew_store()), member.clone());
        let brought = tokio::task::spawn_blocking(move || bring(&crew, &whose, &files));
        let Ok(brought) = brought.await else {
            return Ended::NotYet(LATER);
        };
        let shown = [letter.text.as_str(), brought.names.as_str()];
        let shown: Vec<&str> = shown.into_iter().filter(|part| !part.is_empty()).collect();
        let record = shown.join("\n\n");
        let content = match brought.block.as_str() {
            "" => record.clone(),
            block => format!("{}\n{block}", shown[0]),
        };
        let written = self.messages.first();
        let turn = post::Turn {
            content,
            pictures: brought.pictures,
            record,
            turn_id: self.turn_id.clone(),
            origin: TurnOrigin::User,
            sent_for: None,
            said: Some(letter.said),
            max_wait: Duration::ZERO,
            still_wanted: Some(self.still_wanted()),
            from_phone: Some(FromPhone {
                kind: self.kind,
                written: written.and_then(|first| late_line(first.at, first.kept_at)),
            }),
            on_taken: Some(self.on_taken()),
        };
        let ended = self.rooms.run_from_phone(&member, turn, &self.cancel).await;
        match ended {
            Ok(End::Failed(HOST_STOPPED)) => Ended::HostStopped,
            Ok(End::Done(_) | End::Stopped) | Err(StartError::Cancelled) => Ended::Over(None),
            Ok(End::Failed(_)) => self.failed(id),
            Err(
                StartError::Busy | StartError::KeepsApp | StartError::NoRoom | StartError::Paused,
            ) => Ended::NotYet(SOON),
            Err(StartError::MemberGone) => self.gone(),
            Err(StartError::CannotAsk(refusal)) if refusal.may_pass() => Ended::NotYet(LATER),
            Err(StartError::CannotAsk(_)) => self.over(&words::cannot_ask(&self.name())),
            Err(StartError::Unavailable(why)) => {
                log::warn!("[crew-messenger] a turn did not begin: {why}");
                self.failed(id)
            }
        }
    }

    /// The turn of `id` failed, for its limit when it has one now.
    fn failed(&self, id: &str) -> Ended {
        let who = self.name();
        if let Own::AtLimit(at) = self.rooms.own_chat_of(id) {
            return Ended::Over(Some(Box::new(at_limit(&self.to, &who, at, now()))));
        }
        self.over(&words::did_not_work(&who))
    }

    /// Whether it still is to begin: not when the connection was ended while it
    /// got ready.
    fn still_wanted(&self) -> Arc<dyn Fn() -> bool + Send + Sync> {
        let (messenger, turn) = (Arc::clone(&self.inbox.messenger), self.turn_id.clone());
        Arc::new(move || {
            let store = messenger.store();
            store.is_ok_and(|store| store.is_to_start(&turn).unwrap_or(false))
        })
    }

    /// The agent has the messages, so they are never given again.
    fn on_taken(&self) -> post::OnTaken {
        let (messenger, turn) = (Arc::clone(&self.inbox.messenger), self.turn_id.clone());
        Arc::new(move || {
            let taken = messenger.store().map(|store| store.taken(&turn));
            if let Ok(Err(error)) = taken {
                log::error!("[crew-messenger] a turn that began was not kept: {error:?}");
            }
        })
    }

    async fn to_group(
        &self,
        group: &str,
        members: &[String],
        letter: Letter,
        files: Vec<Fetched>,
    ) -> Ended {
        let taken = {
            let (rooms, group) = (Arc::clone(&self.rooms), group.to_string());
            tokio::task::spawn_blocking(move || {
                let take = |Fetched { file, bytes }: &Fetched| {
                    let RoomFile {
                        id,
                        name,
                        mime_type,
                        ..
                    } = file;
                    rooms.take_file(&group, id, name, mime_type, bytes)?;
                    Ok::<_, RoomError>(id.clone())
                };
                files
                    .iter()
                    .map(take)
                    .collect::<Result<Vec<_>, RoomError>>()
            })
        };
        let sent = match taken.await {
            Ok(Ok(files)) => self.send_to(group, members, &letter.text, &files),
            Ok(Err(error)) => Err(error),
            Err(_) => return Ended::NotYet(LATER),
        };
        match sent {
            Ok(is_sent) => {
                if is_sent {
                    log::info!("[crew-messenger] a message went to a group");
                }
                Ended::Over(None)
            }
            Err(RoomError::Unavailable) => Ended::NotYet(SOON),
            Err(error) => {
                log::warn!(
                    "[crew-messenger] a group did not take a message: {}",
                    error.code()
                );
                if is_gone(&self.to, &self.rooms.crew_now()).is_some() {
                    return self.gone();
                }
                self.over(&words::did_not_work_in(&self.name()))
            }
        }
    }

    /// Hands the message to the group, which queues the turns itself. `false`
    /// when it is not to go there any more.
    fn send_to(
        &self,
        group: &str,
        members: &[String],
        text: &str,
        files: &[String],
    ) -> Result<bool, RoomError> {
        // Whatever took time before: the group may keep to itself by now.
        if is_gone(&self.to, &self.rooms.crew_now()).is_some() {
            return Err(RoomError::Archived);
        }
        if self.cancel.is_cancelled() || !(self.still_wanted())() {
            return Ok(false);
        }
        let first = self.messages.first();
        self.rooms.send_from_phone(&ToGroup {
            group,
            text,
            mentions: members,
            files,
            command: &self.turn_id,
            kind: self.kind,
            written_at: first.map_or_else(now, |first| first.at),
        })?;
        Ok(true)
    }

    fn name(&self) -> String {
        name(&self.to, &self.rooms.crew_now())
    }

    /// Whom it is for is not there any more.
    fn gone(&self) -> Ended {
        match is_gone(&self.to, &self.rooms.crew_now()) {
            Some(nobody) => self.over(&words::nobody(&nobody)),
            None => self.over(&words::did_not_work(&self.name())),
        }
    }

    fn over(&self, words: &str) -> Ended {
        let id = format!("end:{}", self.turn_id);
        let say = say(id, words, Some(&self.to), answers(&self.messages));
        Ended::Over(Some(Box::new(say)))
    }
}
