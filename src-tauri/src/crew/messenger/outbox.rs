//! Brings what waits in the store to the person, one after the other and in
//! order, as long as they are connected. It runs beside the
//! [`reader`](super::reader) and ends with it.
//!
//! What was sent is noted only after the messenger took it. So a host that is
//! killed in between sends it a second time, and so does a line that breaks
//! before the messenger's answer: nobody can tell then whether it arrived. That
//! is wanted. An answer that comes twice is a small nuisance; one that never
//! comes leaves the person waiting at the market. A request in two messages is
//! still answered once, since its buttons are the same.
//!
//! News get their words only here, when their time has come
//! ([`news`](super::news)): until then they may be read or over. Whatever a
//! phone of the person rang for already comes without a sound
//! ([`rings`](super::rings)), and so does a routine soon after another one.
//!
//! Only a message that breaks the line every time, while the reader gets
//! through, is given up ([`MOST_IN_DOUBT`]): it may have arrived each time, and
//! it holds up all that is behind it.

use std::sync::Arc;
use std::time::Duration;

use tokio::time::Instant;

use super::files_out::{self, Stays};
use super::link::{plain, Messenger};
use super::news::{self, Look};
use super::reader::OFF_FROM_MS;
use super::routing::To;
use super::store::{
    self, About, Happened, Happening, LinkState, MessengerStore, Outbound, Parcel, Say,
    WAITS_FOR_MS,
};
use super::text::beginning;
use super::{
    now, rings, words, Address, Courier, Failed, FileOut, MessageRef, NotTaken, Out, Words,
};
use crate::crew::rooms::{self, RoomsEngine};
use crate::crew::MemberId;

/// Between two tries after the line was lost, and the longest of these times.
const SHORT: Duration = Duration::from_millis(if cfg!(test) { 20 } else { 1_000 });
const LONG: Duration = Duration::from_secs(60);
/// The longest that a time from before the last start is waited for. A clock
/// that was set back since could make it endless.
const LONGEST: Duration = Duration::from_secs(60 * 60);
/// How long the news that the computer was off holds up the rest, at most.
const HOLDS_FOR: Duration = Duration::from_secs(60);
/// So often a message may have arrived without anybody knowing.
const MOST_IN_DOUBT: u32 = 5;
/// So long after a routine that rang the others come without a sound: twenty of
/// them at eight in the morning ring once, and one that runs every five minutes
/// rings every ten.
const ROUTINES_RING_EVERY_MS: i64 = 10 * 60 * 1000;

pub(super) struct Sender {
    messenger: Arc<Messenger>,
    courier: Arc<dyn Courier>,
    /// Nothing goes before that. `None` until the first one that waits said.
    free_at: Option<Instant>,
    /// The id of the last one that may have arrived, and how often that was.
    in_doubt: Option<(String, u32)>,
    /// Since then the news that the computer was off is awaited.
    held_at: Option<Instant>,
    /// When a routine rang last (epoch ms).
    routine_rang_at: Option<i64>,
}

/// A file on its way, without what is in it.
struct Named<'a> {
    name: &'a str,
    answers: Option<&'a MessageRef>,
    silent: bool,
}

/// What became of one.
enum Done {
    /// It is there, as this message if that is known.
    Sent(Option<MessageRef>),
    /// Its beginning is there, and this is the rest.
    GoesOn(MessageRef, Parcel),
    /// It must not go, or there is nothing to do.
    Dropped,
}

impl Sender {
    pub(super) fn new(messenger: Arc<Messenger>, courier: Arc<dyn Courier>) -> Self {
        Self {
            messenger,
            courier,
            free_at: None,
            in_doubt: None,
            held_at: None,
            routine_rang_at: None,
        }
    }

    /// Never ends by itself.
    pub(super) async fn run(mut self) {
        let messenger = Arc::clone(&self.messenger);
        let Ok(store) = messenger.store() else {
            return std::future::pending().await;
        };
        loop {
            let pause = self.step(store).await.unwrap_or_else(|error| {
                log::error!("[crew-messenger] what goes out cannot be read or kept: {error:?}");
                LONG
            });
            if pause.is_zero() {
                continue;
            }
            tokio::select! {
                () = store.has_something() => {}
                () = tokio::time::sleep(pause) => {}
            }
        }
    }

    /// Sends the next one, if it may go now. Answers when to look again at the
    /// latest.
    async fn step(&mut self, store: &MessengerStore) -> store::Result<Duration> {
        let Some(talk) = self.messenger.talk_now()? else {
            return Ok(LONG);
        };
        if self.is_held(store)? {
            return Ok(SHORT);
        }
        let at = now();
        let Some(mut next) = store.next_out(at)? else {
            let left = store.next_at(at)?.map(|next| next - at);
            let left = left.map(|left| Duration::from_millis(left.unsigned_abs()));
            return Ok(left.map_or(LONG, |left| left.min(LONG)));
        };
        if at - next.kept_at > WAITS_FOR_MS {
            log::info!("[crew-messenger] one that waited for a day is not sent");
            store.not_sent(&next.id)?;
            return Ok(Duration::ZERO);
        }
        let free_at = *self.free_at.get_or_insert_with(|| {
            let left = u64::try_from(next.not_before - at).unwrap_or(0);
            Instant::now() + Duration::from_millis(left).min(LONGEST)
        });
        let left = free_at.saturating_duration_since(Instant::now());
        if !left.is_zero() {
            return Ok(left);
        }
        let rooms = rooms::installed();
        match is_hushed(&next.about, rooms.as_deref()) {
            Some(false) => {}
            Some(true) => {
                store.not_sent(&next.id)?;
                return Ok(Duration::ZERO);
            }
            // Nobody knows the crew yet.
            None => return Ok(SHORT),
        }
        let mut others = Vec::new();
        let mut is_routine = false;
        if let Parcel::News(happened) = &next.parcel {
            let Some(rooms) = &rooms else {
                return Ok(SHORT);
            };
            is_routine = matches!(happened.what, Happening::Routine { .. });
            let words = self.words_of(store, rooms, &next, happened, at).await?;
            let Some((first, rest)) = words else {
                return Ok(Duration::ZERO);
            };
            next.parcel = first;
            others = rest;
        }
        let rings = self.lets_ring(store, &mut next, is_routine)?;
        let done = self.bring(store, &talk, &next, rooms.as_deref()).await?;
        match done {
            Ok(done) => {
                store.post_first(&others, now())?;
                if is_routine && rings {
                    self.routine_rang_at = Some(now());
                }
                self.is_done(store, &next, done, rooms.as_deref())?;
            }
            Err(failed) => return self.failed(store, &next, failed),
        }
        Ok(Duration::ZERO)
    }

    /// What `happened` is told with, and what goes right behind it. `None` when
    /// it does not go now, which is noted.
    async fn words_of(
        &self,
        store: &MessengerStore,
        rooms: &RoomsEngine,
        next: &Outbound,
        happened: &Happened,
        at: i64,
    ) -> store::Result<Option<(Parcel, Vec<Say>)>> {
        match news::look(store, rooms, next, happened, at).await? {
            Look::Goes(says) => {
                let mut says = says.into_iter();
                if let Some(first) = says.next() {
                    return Ok(Some((first.parcel, says.collect())));
                }
                store.not_sent(&next.id)?;
            }
            Look::Waits(until) => store.wait_until(&next.id, until)?,
            Look::Not(why) => {
                log::info!("[crew-messenger] news are not told: {why:?}");
                store.not_sent(&next.id)?;
            }
        }
        Ok(None)
    }

    /// Takes the sound from `next` when the person was rung for already. Answers
    /// whether it makes one.
    fn lets_ring(
        &self,
        store: &MessengerStore,
        next: &mut Outbound,
        is_routine: bool,
    ) -> store::Result<bool> {
        let was_rung = match rings::cause(&next.id) {
            Some(cause) => store.was_pushed(cause)?,
            None => false,
        };
        let rang_at = self.routine_rang_at.filter(|_| is_routine);
        let since = rang_at.map(|at| now() - at);
        let is_one_of_many =
            since.is_some_and(|since| (0..ROUTINES_RING_EVERY_MS).contains(&since));
        let Parcel::Message(out) = &mut next.parcel else {
            return Ok(false);
        };
        out.silent |= was_rung || is_one_of_many;
        Ok(!out.silent)
    }

    /// Whether the person has to hear first that this computer was off. That is
    /// known once the messenger has answered the reader, and who has their
    /// messages a moment later.
    fn is_held(&mut self, store: &MessengerStore) -> store::Result<bool> {
        let heard_at = store.link()?.and_then(|link| link.heard_at);
        if heard_at.is_some_and(|at| now() - at >= OFF_FROM_MS) {
            // There is no line yet, so nothing would arrive either.
            return Ok(true);
        }
        if self.messenger.queue.was_off().is_none() {
            self.held_at = None;
            return Ok(false);
        }
        let held_at = *self.held_at.get_or_insert_with(Instant::now);
        Ok(held_at.elapsed() < HOLDS_FOR)
    }

    fn is_done(
        &mut self,
        store: &MessengerStore,
        next: &Outbound,
        done: Done,
        rooms: Option<&RoomsEngine>,
    ) -> store::Result<()> {
        self.in_doubt = None;
        match done {
            Done::Sent(message) => {
                store.sent(&next.id, message.as_ref(), now())?;
                if let Some((rooms, read)) = rooms.zip(next.about.read.as_ref()) {
                    rooms.read_on_phone(read);
                }
            }
            Done::GoesOn(message, rest) => store.goes_on(&next.id, &message, &rest, now())?,
            Done::Dropped => return store.not_sent(&next.id),
        }
        self.free_at = Some(Instant::now() + self.courier.limits().between);
        Ok(())
    }

    /// Answers how long to wait.
    fn failed(
        &mut self,
        store: &MessengerStore,
        next: &Outbound,
        failed: Failed,
    ) -> store::Result<Duration> {
        let state = match failed {
            Failed::KeyRefused => Some(LinkState::KeyRefused),
            Failed::Blocked => Some(LinkState::Blocked),
            _ => None,
        };
        if let Some(state) = state {
            log::warn!("[crew-messenger] stopped sending: {state:?}");
            if store.set_state(state)? {
                self.messenger.publish();
            }
            // It stays: the person may take it back within a day.
            return Ok(LONG);
        }
        let pause = match failed {
            Failed::TooMany(wait) => wait,
            Failed::NotTaken(why) => {
                log::warn!("[crew-messenger] one was not taken: {why:?}");
                store.not_sent(&next.id)?;
                return Ok(Duration::ZERO);
            }
            _ => {
                if self.is_hopeless(store, &next.id, failed)? {
                    log::warn!("[crew-messenger] one breaks the line each time and is left out");
                    store.not_sent(&next.id)?;
                    return Ok(Duration::ZERO);
                }
                (SHORT * 2_u32.pow(next.tries.min(6))).min(LONG)
            }
        };
        let wait = i64::try_from(pause.as_millis()).unwrap_or(i64::MAX);
        store.try_later(&next.id, now().saturating_add(wait))?;
        self.free_at = Some(Instant::now() + pause);
        Ok(pause)
    }

    /// Whether `id` broke the line too often while the messenger answered the
    /// reader in between.
    fn is_hopeless(
        &mut self,
        store: &MessengerStore,
        id: &str,
        failed: Failed,
    ) -> store::Result<bool> {
        let is_in_doubt = matches!(failed, Failed::NoLine { maybe_done: true });
        let heard_at = store.link()?.and_then(|link| link.heard_at);
        let has_line = heard_at.is_some_and(|at| now() - at <= 2 * WAIT_OF_READER_MS);
        if !is_in_doubt || !has_line {
            return Ok(false);
        }
        let before = self.in_doubt.take().filter(|(last, _)| last == id);
        let times = before.map_or(1, |(_, times)| times + 1);
        self.in_doubt = Some((id.to_string(), times));
        Ok(times >= MOST_IN_DOUBT)
    }

    async fn bring(
        &self,
        store: &MessengerStore,
        talk: &Address,
        next: &Outbound,
        rooms: Option<&RoomsEngine>,
    ) -> store::Result<Result<Done, Failed>> {
        Ok(match &next.parcel {
            Parcel::Message(out) => self.say(talk, out).await,
            // It has its words by now.
            Parcel::News(_) => Ok(Done::Dropped),
            Parcel::Change(message, out) => self.change(talk, message, out).await,
            Parcel::ChangeAbout(id, out) => {
                for message in store.shown_for(id)? {
                    if let Err(failed) = self.change(talk, &message, out).await {
                        return Ok(Err(failed));
                    }
                }
                Ok(Done::Sent(None))
            }
            Parcel::File {
                path,
                name,
                answers,
                silent,
            } => {
                let most = self.courier.limits().file_out;
                let bytes = match rooms.zip(whose(&next.about)) {
                    Some((rooms, member)) => {
                        let (store, path) = (Arc::clone(rooms.crew_store()), path.clone());
                        let read = tokio::task::spawn_blocking(move || {
                            if store.made.keeps(&path) {
                                return Err(Stays::NotAllowed);
                            }
                            let crew = store.state();
                            let home = store.homes().checked_home(&member);
                            let home = home.map_err(|_| Stays::NotAllowed)?;
                            files_out::read(&home, &path, &crew, most)
                        });
                        read.await.unwrap_or(Err(Stays::NotAllowed))
                    }
                    None => Err(Stays::NotAllowed),
                };
                let file = Named {
                    name,
                    answers: answers.as_ref(),
                    silent: *silent,
                };
                self.send_file(talk, file, bytes).await
            }
            Parcel::Made {
                file,
                name,
                answers,
                silent,
            } => {
                let most = self.courier.limits().file_out;
                let bytes = match rooms {
                    Some(rooms) => files_out::read_made(rooms.crew_store(), file, most).await,
                    None => Err(Stays::NotAllowed),
                };
                let file = Named {
                    name,
                    answers: answers.as_ref(),
                    silent: *silent,
                };
                self.send_file(talk, file, bytes).await
            }
            Parcel::Text {
                name,
                text,
                answers,
                silent,
            } => {
                let file = FileOut {
                    name,
                    bytes: text.as_bytes(),
                    answers: answers.as_ref(),
                    silent: *silent,
                };
                sent(self.courier.send_file(talk, file).await)
            }
        })
    }

    /// Sends `file` with its `bytes`, or says that it stays here.
    async fn send_file(
        &self,
        talk: &Address,
        file: Named<'_>,
        bytes: Result<Vec<u8>, Stays>,
    ) -> Result<Done, Failed> {
        let Named {
            name,
            answers,
            silent,
        } = file;
        match bytes {
            Ok(bytes) => {
                let file = FileOut {
                    name,
                    bytes: &bytes,
                    answers,
                    silent,
                };
                sent(self.courier.send_file(talk, file).await)
            }
            Err(why) => {
                log::info!("[crew-messenger] a file stays here: {why:?}");
                let words = match why {
                    Stays::Changed => words::file_changed(name),
                    _ => words::file_not_sent(name),
                };
                self.say(talk, &plain(&words)).await
            }
        }
    }

    async fn change(
        &self,
        talk: &Address,
        message: &MessageRef,
        out: &Out,
    ) -> Result<Done, Failed> {
        match self.courier.change(talk, message, out).await {
            // The person deleted it, or it is too old to change.
            Ok(()) | Err(Failed::NotTaken(_)) => Ok(Done::Sent(None)),
            Err(failed) => Err(failed),
        }
    }

    /// Sends `out`. What a teammate said is never lost because the messenger
    /// does not take it: then its beginning goes, and all of it as a file.
    async fn say(&self, talk: &Address, out: &Out) -> Result<Done, Failed> {
        let said = self.try_to_say(talk, out).await;
        let Words::Markdown(text) = &out.words else {
            return said;
        };
        if !matches!(&said, Err(Failed::NotTaken(why)) if *why != NotTaken::Empty) {
            return said;
        }
        let first = beginning(text);
        let words = match first {
            Some(first) => format!("{first}\n\n{}", words::REST_IN_TROUPE),
            None => text.to_string(),
        };
        let mut cut = Out {
            words: Words::Markdown(words.as_str().into()),
            ..out.clone()
        };
        let mut said = self.try_to_say(talk, &cut).await;
        if matches!(said, Err(Failed::NotTaken(_))) {
            // Letter for letter there is nothing in it that it could refuse.
            cut.words = Words::Exact(words.into());
            said = self.try_to_say(talk, &cut).await;
        }
        let rest = Parcel::Text {
            name: words::WHOLE_ANSWER.to_string(),
            text: text.clone(),
            answers: None,
            silent: true,
        };
        match said {
            Ok(Done::Sent(Some(message))) if first.is_some() => Ok(Done::GoesOn(message, rest)),
            said => said,
        }
    }

    async fn try_to_say(&self, talk: &Address, out: &Out) -> Result<Done, Failed> {
        self.courier.fits(out).map_err(Failed::NotTaken)?;
        sent(self.courier.send(talk, out).await)
    }
}

/// The reader asks at least this often when there is a line.
const WAIT_OF_READER_MS: i64 = 60 * 1000;

fn sent(answer: Result<MessageRef, Failed>) -> Result<Done, Failed> {
    match answer {
        Ok(message) => Ok(Done::Sent(Some(message))),
        // It is there, and only its number is not known.
        Err(Failed::NotTaken(NotTaken::Unclear)) => Ok(Done::Sent(None)),
        Err(failed) => Err(failed),
    }
}

/// Whether it is from a group that keeps to itself by now. `None` when that
/// cannot be told yet.
fn is_hushed(about: &About, rooms: Option<&RoomsEngine>) -> Option<bool> {
    let to = about.to.as_deref().map(To::of_key);
    let Some(To::Group { id, .. }) = to else {
        return Some(false);
    };
    let crew = rooms?.crew_now();
    // Of one that is deleted nobody can tell any more.
    Some(crew.group(&id).is_none_or(|group| group.keeps_to_itself))
}

/// The teammate who said it.
fn whose(about: &About) -> Option<MemberId> {
    let member = match To::of_key(about.to.as_deref()?) {
        To::Member(id) => id,
        To::Group { members, .. } => members.into_iter().next()?,
    };
    MemberId::parse(&member).ok()
}

#[cfg(test)]
#[path = "outbox_tests.rs"]
mod tests;
