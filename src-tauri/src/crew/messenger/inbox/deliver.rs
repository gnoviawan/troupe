//! One turn with what the person wrote, from the files of the messages to its
//! end.

use std::sync::Arc;
use std::time::Duration;

use tokio_util::sync::CancellationToken;

use super::super::at_work::is_over;
use super::super::files_in::{bring, fetch, Fetched, Missing};
use super::super::letter::{message, Letter};
use super::super::routing::{is_gone, To};
use super::super::store::{Inbound, Say};
use super::super::{now, words, Kind};
use super::replies::{from_own_chat, Asked};
use super::{answers, at_limit, name, say, shown_name, Inbox, LATER, SOON};
use crate::crew::from_phone::{late_line, FromPhone};
use crate::crew::post::{self, StartError};
use crate::crew::rooms::files::RoomFile;
use crate::crew::rooms::model::RoomError;
use crate::crew::rooms::{Limit, Own, PhoneEnd, RoomsEngine, ToGroup};
use crate::crew::skills::SentWords;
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

/// How long a turn that ended at the limit of its AI waits to hear until when.
const LIMIT_IS_TOLD: Duration = Duration::from_millis(if cfg!(test) { 300 } else { 20_000 });

/// What became of it.
enum Ended {
    /// Nothing is left to do, and the person is told this. If they were told
    /// that it takes long, that line now says the second of whoever it is.
    Over(Vec<Say>, fn(&str) -> String),
    /// The group has it, and goes on with it by itself.
    IsThere,
    /// It did not begin, and may after this time.
    NotYet(Duration),
    /// The host goes down. The next start says so.
    HostStopped,
}

impl Delivery {
    pub(super) async fn run(self) {
        let ended = match self.deliver().await {
            // Or it would wait, and begin after the stop.
            Ended::NotYet(_) if self.cancel.is_cancelled() => {
                Ended::Over(Vec::new(), words::has_stopped)
            }
            ended => ended,
        };
        let Ok(store) = self.inbox.messenger.store() else {
            return;
        };
        self.inbox.messenger.queue.at_work.rests(&self.turn_id);
        let (kept, pause) = match ended {
            Ended::Over(mut says, becomes) => {
                let who = shown_name(&self.to, &self.rooms.crew_now());
                let over = is_over(store, &self.turn_id, &becomes(&who)).and_then(|line| {
                    says.extend(line);
                    store.turn_over(&self.turn_id, &says, now())
                });
                (over.map(drop), None)
            }
            Ended::IsThere => (store.taken(&self.turn_id), None),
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
            return Ended::Over(Vec::new(), words::works_no_more);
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
            said: Some(SentWords::typed(letter.said)),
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
            Ok(PhoneEnd::HostStopped) => Ended::HostStopped,
            Ok(PhoneEnd::Said(said)) => {
                let asked = Asked {
                    turn_id: &self.turn_id,
                    to: &self.to,
                    message: answers(&self.messages),
                };
                let says = said.map(|said| from_own_chat(&self.rooms, &asked, &said));
                Ended::Over(says.unwrap_or_default(), words::is_done)
            }
            Ok(PhoneEnd::Stopped) | Err(StartError::Cancelled) => {
                Ended::Over(Vec::new(), words::has_stopped)
            }
            Ok(PhoneEnd::InCircles(times)) => {
                self.over(&words::went_in_circles(&self.name(), times))
            }
            Ok(PhoneEnd::Failed) => self.failed(id).await,
            Err(
                StartError::Busy | StartError::KeepsApp | StartError::NoRoom | StartError::Paused,
            ) => Ended::NotYet(SOON),
            Err(StartError::MemberGone) => self.gone(),
            Err(StartError::CannotAsk(refusal)) if refusal.may_pass() => Ended::NotYet(LATER),
            Err(StartError::CannotAsk(_)) => self.over(&words::cannot_ask(&self.name())),
            Err(StartError::Unavailable(why)) => {
                log::warn!("[crew-messenger] a turn did not begin: {why}");
                self.failed(id).await
            }
        }
    }

    /// The turn of `id` failed, for the limit of its AI when that is so now.
    async fn failed(&self, id: &str) -> Ended {
        let who = self.name();
        let looks = LIMIT_IS_TOLD.as_millis() / SOON.as_millis();
        let mut limit = self.rooms.own_limit(id);
        for _ in 0..looks {
            // The host may still find out until when, or go on with another
            // account.
            if limit != Limit::Reached || self.cancel.is_cancelled() {
                break;
            }
            tokio::time::sleep(SOON).await;
            limit = self.rooms.own_limit(id);
            if limit == Limit::No && self.rooms.own_chat_of(id) == Own::AtWork {
                // What it says then comes by itself.
                return Ended::Over(Vec::new(), words::still_works);
            }
        }
        match limit {
            Limit::Until(at) => {
                let say = at_limit(&self.to, &who, at, now());
                Ended::Over(vec![say], words::works_no_more)
            }
            Limit::Reached => self.over(&words::reached_limit(&who)),
            Limit::No => self.over(&words::did_not_work(&who)),
        }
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
        let to = self.to.clone();
        Arc::new(move || {
            messenger.queue.at_work.begins(&turn, &to);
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
            Ok(true) => {
                log::info!("[crew-messenger] a message went to a group");
                Ended::IsThere
            }
            Ok(false) => Ended::Over(Vec::new(), words::has_stopped),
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
        let words = match is_gone(&self.to, &self.rooms.crew_now()) {
            Some(nobody) => words::nobody(&nobody),
            None => words::did_not_work(&self.name()),
        };
        // It says so to the person who wrote there, so it goes out although it
        // is about a group that keeps to itself by now.
        self.over_for(&words, None)
    }

    fn over(&self, words: &str) -> Ended {
        self.over_for(words, Some(&self.to))
    }

    fn over_for(&self, words: &str, to: Option<&To>) -> Ended {
        let id = format!("end:{}", self.turn_id);
        let say = say(id, words, to, answers(&self.messages));
        Ended::Over(vec![say], words::works_no_more)
    }
}
