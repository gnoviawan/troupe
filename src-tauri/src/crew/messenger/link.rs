//! The connection with the messenger: how it is made and ended, and what the
//! page "Your phone" shows of it.
//!
//! It is made in two steps. The person pastes the key of a contact that they
//! made in the messenger, and then says hello there with a code. Whoever says
//! hello first is the one who may write, by the number of their account and not
//! by a name, which can be given away. The code is only in the answer to the
//! device that connected, and in memory here.
//!
//! What comes in is read by the [`reader`](super::reader), one at a time, and
//! goes to whom it is for by the [`inbox`](super::inbox).

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde_json::{json, Value};
use tokio::runtime::Handle;
use tokio::task::JoinHandle;
use troupe_protocol::ws::{
    CrewMessenger, CrewMessengerCode, CrewMessengerName, CrewMessengerState,
    CrewMessengerWatchState,
};

use super::asks::ended;
use super::at_work::line_of;
use super::inbox::Queue;
use super::key::{KeyError, KeyPlace};
use super::reader::Reader;
use super::rings::Rings;
use super::store::{self, Link, LinkState, MessengerStore, StoreError};
use super::troupe_at::troupe_at;
use super::{
    now, random_code, words, Address, Contact, Courier, Failed, Key, Kind, Mark, MessageRef, Out,
    Reader as By, Words,
};
use crate::automation::mcp::McpServerEntry;
use crate::secrets::ProjectSecretStore;
use crate::web::host_policy::RemotePolicy;
use crate::web::watch::WatchKind;
use crate::web::WsRelaySink;

/// The scope of the `crew` watch that shows the connection.
pub const SCOPE: &str = "messenger";

/// 40 bits: a hundred tries a second for all of the ten minutes would hit it
/// once in 18 million times.
const CODE_LENGTH: usize = 8;
pub(super) const CODE_WORKS_FOR_MS: i64 = 10 * 60 * 1000;
/// So long the messages that wait for an answer are told that it is over, after
/// a disconnect. Nobody knows of those that are left then.
const ENDS_WITHIN: Duration = Duration::from_secs(10);
/// How long one look for news stays open.
const LOOK_FOR: Duration = Duration::from_secs(50);

pub(super) type CourierMaker = dyn Fn(Kind, Key) -> Result<Arc<dyn Courier>, Failed> + Send + Sync;

/// What the connection uses of this host.
pub(crate) struct Host {
    pub keychain: Arc<dyn ProjectSecretStore>,
    pub policy: RemotePolicy,
    pub relay: Arc<WsRelaySink>,
    /// The names of everybody on the crew.
    pub crew: Box<dyn Fn() -> Vec<String> + Send + Sync>,
    pub courier: Box<CourierMaker>,
    pub runtime: Handle,
    /// The apps that can be given to a teammate.
    pub apps: Box<dyn Fn() -> Vec<McpServerEntry> + Send + Sync>,
    /// See [`troupe_at`].
    pub opens_at: Box<dyn Fn() -> Option<String> + Send + Sync>,
}

impl Host {
    pub(super) fn of_this_computer(
        data_dir: &std::path::Path,
        relay: Arc<WsRelaySink>,
        runtime: Handle,
    ) -> Self {
        let data_dir = data_dir.to_path_buf();
        let crew = || -> Vec<String> {
            let members = crate::crew::installed().map(|crew| crew.view().state.members);
            let members = members.unwrap_or_default().into_iter();
            members.map(|member| member.name).collect()
        };
        Self {
            keychain: crate::secrets::os_store(),
            policy: crate::web::host_policy::current(),
            relay,
            crew: Box::new(crew),
            courier: Box::new(Kind::courier),
            runtime,
            apps: Box::new(crate::crew::offers::known_apps),
            opens_at: Box::new(move || troupe_at(&data_dir)),
        }
    }
}

/// Why a command did nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refused {
    /// There is no key in what was pasted. The messenger was not asked.
    NotAKey,
    /// The messenger does not know the key.
    WrongKey,
    /// A service is told what comes in for this contact.
    InUse,
    /// The messenger could not be asked.
    NoLine,
    NotConnected,
    /// The key that was kept cannot be read.
    NoKey,
    /// The records cannot be read.
    Unavailable,
    /// The records or the key could not be written.
    NotSaved,
    /// The administrator allows no writing from outside.
    Policy(RemotePolicy),
}

impl From<Failed> for Refused {
    fn from(failed: Failed) -> Self {
        match failed {
            Failed::KeyRefused => Self::WrongKey,
            Failed::ReadElsewhere(By::Service) => Self::InUse,
            _ => Self::NoLine,
        }
    }
}

fn unread(error: StoreError) -> Refused {
    log::error!("[crew-messenger] the records cannot be read: {error:?}");
    Refused::Unavailable
}

fn unsaved(error: StoreError) -> Refused {
    log::error!("[crew-messenger] the records cannot be written: {error:?}");
    Refused::NotSaved
}

/// What a person has to send to be the one who may write.
struct Hello {
    code: String,
    until: i64,
    /// The same, whatever is done to the clock. It may stand still while the
    /// computer sleeps, so the earlier of the two counts.
    ends: Instant,
}

impl Hello {
    /// `None` when it works no more.
    fn left(&self, now: i64) -> Option<Duration> {
        let by_clock = u64::try_from(self.until - now).ok()?;
        let left = self.ends.saturating_duration_since(Instant::now());
        let left = left.min(Duration::from_millis(by_clock));
        (!left.is_zero()).then_some(left)
    }
}

/// A connection that was ended.
#[derive(Debug)]
pub(crate) struct LetGo {
    pub view: CrewMessenger,
    /// The key may still be in the keychain.
    pub is_key_left: bool,
    /// Something that was begun from there is not over.
    pub goes_on: bool,
}

/// What is wrong right now. It is not kept: it is found out anew.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Trouble {
    /// No connection since then.
    NoLine { since: i64 },
    /// The key that was kept is not to be had.
    NoKey,
}

/// A key that the messenger knows, and whose it is.
struct Checked {
    kind: Kind,
    contact: Contact,
    key: Key,
    courier: Arc<dyn Courier>,
    /// It was pasted. If not, it is the one that is kept.
    is_new: bool,
}

pub(crate) struct Messenger {
    pub(super) host: Host,
    data_dir: PathBuf,
    /// Empty until somebody connects for the first time: before that there is no
    /// file, and nothing to ask one.
    store: OnceLock<store::Result<MessengerStore>>,
    keys: Arc<KeyPlace>,
    hello: Mutex<Option<Hello>>,
    trouble: Mutex<Option<Trouble>>,
    /// The one task that reads. Whoever holds this is the only one who connects,
    /// disconnects or stops.
    reading: tokio::sync::Mutex<Option<JoinHandle<()>>>,
    /// Of the newest view, see [`CrewMessenger::rev`].
    rev: Mutex<u64>,
    pub(super) queue: Queue,
    pub(super) rings: Rings,
}

impl Messenger {
    /// Nothing is read before [`Self::go_on`].
    pub(crate) fn open(data_dir: &std::path::Path, host: Host) -> Arc<Self> {
        let store = OnceLock::new();
        if MessengerStore::is_in(data_dir) {
            let found = MessengerStore::open(data_dir);
            if let Err(error) = &found {
                log::error!("[crew-messenger] unavailable: {error:?}");
            }
            let _ = store.set(found);
        }
        Arc::new(Self {
            data_dir: data_dir.to_path_buf(),
            keys: Arc::new(KeyPlace::new(data_dir, Arc::clone(&host.keychain))),
            host,
            store,
            hello: Mutex::new(None),
            trouble: Mutex::new(None),
            reading: tokio::sync::Mutex::new(None),
            rev: Mutex::new(0),
            queue: Queue::default(),
            rings: Rings::default(),
        })
    }

    /// [`Refused::NotConnected`] as long as nobody ever connected.
    pub(super) fn store(&self) -> Result<&MessengerStore, Refused> {
        let store = self.store.get().ok_or(Refused::NotConnected)?;
        store.as_ref().map_err(|_| Refused::Unavailable)
    }

    /// [`Self::store`], which is made when there is none. Only whoever holds
    /// `reading` calls it.
    fn store_to_connect(&self) -> Result<&MessengerStore, Refused> {
        if self.store.get().is_none() {
            // One that cannot be made is tried again the next time.
            let made = MessengerStore::open(&self.data_dir).map_err(unsaved)?;
            let _ = self.store.set(Ok(made));
        }
        self.store()
    }

    /// Whether anybody ever connected here. Asks no file.
    pub(super) fn has_store(&self) -> bool {
        self.store.get().is_some()
    }

    /// Reads again what the person writes, after this host was started.
    pub(crate) fn go_on(self: &Arc<Self>) {
        let messenger = Arc::clone(self);
        self.host.runtime.spawn(async move {
            let mut reading = messenger.reading.lock().await;
            messenger.read_with(&mut reading, None);
        });
    }

    /// Ends the reading. What the messenger was not told to forget it gives
    /// again the next time.
    pub(crate) async fn stop(&self) {
        let mut reading = self.reading.lock().await;
        stop(&mut reading).await;
        self.rings.release();
    }

    /// Connects the contact whose key was `pasted`, or the one that is kept,
    /// and answers the code of the hello when nobody is connected yet. Nothing
    /// is changed before the messenger took the key.
    pub(crate) async fn connect(
        self: &Arc<Self>,
        kind: Kind,
        pasted: Option<&str>,
    ) -> Result<(CrewMessenger, Option<CrewMessengerCode>), Refused> {
        if self.host.policy.forces_view_only() {
            return Err(Refused::Policy(self.host.policy));
        }
        let store = match self.store() {
            Err(Refused::NotConnected) => None,
            store => Some(store?),
        };
        let key = match pasted {
            Some(pasted) => kind.find_key(pasted).ok_or(Refused::NotAKey)?,
            None => {
                let store = store.ok_or(Refused::NotConnected)?;
                let link = store.link().map_err(unread)?;
                let link = link.ok_or(Refused::NotConnected)?;
                let key = self.kept_key(&link.contact).await;
                key.ok().flatten().ok_or(Refused::NoKey)?
            }
        };
        let courier = (self.host.courier)(kind, key.clone())?;
        let (contact, reader) = courier.check_key().await?;
        if reader.is_some() {
            return Err(Refused::InUse);
        }
        let checked = Checked {
            kind,
            contact,
            key,
            courier,
            is_new: pasted.is_some(),
        };
        // Its own task: a phone that loses its line does not end it halfway.
        let messenger = Arc::clone(self);
        let done = self
            .host
            .runtime
            .spawn(async move { messenger.take_over(checked).await });
        done.await.map_err(|_| Refused::NotSaved)?
    }

    async fn take_over(
        self: Arc<Self>,
        checked: Checked,
    ) -> Result<(CrewMessenger, Option<CrewMessengerCode>), Refused> {
        let mut reading = self.reading.lock().await;
        let store = self.store_to_connect()?;
        let before = store.link().map_err(unread)?;
        let is_same = |link: &Link| link.contact.id == checked.contact.id;
        if !checked.is_new && !before.as_ref().is_some_and(is_same) {
            // Somebody disconnected it, or connected another one meanwhile.
            return Err(Refused::NotConnected);
        }
        let code = random_code(CODE_LENGTH).ok_or(Refused::NotSaved)?;

        stop(&mut reading).await;
        let connected = match self
            .keep_key(&checked, before.map(|link| link.contact))
            .await
        {
            Ok(()) => store
                .connect(checked.kind, &checked.contact, now())
                .map_err(unsaved),
            Err(error) => {
                log::error!("[crew-messenger] the key cannot be kept: {error:?}");
                Err(Refused::NotSaved)
            }
        };
        let has_person = match connected {
            Ok(link) => link.person.is_some(),
            Err(refused) => {
                self.read_with(&mut reading, None);
                return Err(refused);
            }
        };
        let hello = (!has_person).then(|| Hello {
            code,
            until: now() + CODE_WORKS_FOR_MS,
            ends: Instant::now() + Duration::from_millis(CODE_WORKS_FOR_MS.unsigned_abs()),
        });
        let shown = hello.as_ref().map(|hello| CrewMessengerCode {
            link: checked.courier.hello_link(&checked.contact, &hello.code),
            typed: hello.code.clone(),
            until: unsigned(hello.until),
        });
        *self.hello.lock() = hello;
        *self.trouble.lock() = None;
        self.read_with(&mut reading, Some(checked.courier));
        log::info!("[crew-messenger] connected, with a person: {has_person}");
        self.publish();
        Ok((self.view()?, shown))
    }

    /// Ends the connection and takes out all that was kept of it.
    pub(crate) async fn disconnect(self: &Arc<Self>) -> Result<LetGo, Refused> {
        let messenger = Arc::clone(self);
        let done = self
            .host
            .runtime
            .spawn(async move { messenger.let_go().await });
        done.await.map_err(|_| Refused::NotSaved)?
    }

    async fn let_go(self: Arc<Self>) -> Result<LetGo, Refused> {
        let mut reading = self.reading.lock().await;
        let store = match self.store() {
            Err(Refused::NotConnected) => {
                return Ok(LetGo {
                    view: self.view()?,
                    is_key_left: false,
                    goes_on: false,
                })
            }
            store => store?,
        };
        stop(&mut reading).await;
        self.rings.release();
        *self.hello.lock() = None;
        *self.trouble.lock() = None;
        // Also what cannot be read any more has to go, but then nobody knows
        // under which name the key is.
        let link = store.link().map_err(unread);
        let is_key_left = match &link {
            Ok(Some(link)) => {
                self.say_farewell(link).await;
                self.forget_key(&link.contact).await.is_err()
            }
            Ok(None) => false,
            Err(_) => true,
        };
        // A turn that has its messages is not stopped by this.
        let turns = store.begun().unwrap_or_default();
        let goes_on = turns.iter().any(|turn| turn.messages.is_empty());
        if let Err(error) = store.disconnect() {
            // The key is gone, so nothing is read, and the page has to say so.
            *self.trouble.lock() = Some(Trouble::NoKey);
            self.publish();
            return Err(unsaved(error));
        }
        log::info!("[crew-messenger] disconnected, with the key left: {is_key_left}");
        self.publish();
        Ok(LetGo {
            view: self.view()?,
            is_key_left,
            goes_on,
        })
    }

    /// Tells the person there that it is over, if that works at once. After that
    /// the messages that wait for an answer say so too.
    async fn say_farewell(&self, link: &Link) {
        let Some((_, talk)) = &link.person else {
            return;
        };
        if link.state != LinkState::On || self.host.policy.is_off() {
            return;
        }
        let Ok(Some(key)) = self.kept_key(&link.contact).await else {
            return;
        };
        let Ok(courier) = (self.host.courier)(link.kind, key) else {
            return;
        };
        let talk = talk.clone();
        let open = self.open_messages(&*courier).unwrap_or_else(|error| {
            log::error!("[crew-messenger] what waits cannot be read: {error:?}");
            Vec::new()
        });
        self.host.runtime.spawn(async move {
            if let Err(failed) = courier.send(&talk, &plain(words::FAREWELL)).await {
                log::info!("[crew-messenger] no farewell was said: {failed}");
            }
            let count = open.len();
            let changes = async {
                for (message, last) in open {
                    tokio::time::sleep(courier.limits().between).await;
                    if let Err(failed) = courier.change(&talk, &message, &last).await {
                        log::info!("[crew-messenger] a message keeps its buttons: {failed}");
                    }
                }
            };
            if tokio::time::timeout(ENDS_WITHIN, changes).await.is_err() {
                log::info!("[crew-messenger] of {count} messages some keep their buttons");
            }
        });
    }

    /// Our messages with a button that does something, and what each is to say
    /// without it: first what was asked, the newest before the others.
    fn open_messages(&self, courier: &dyn Courier) -> store::Result<Vec<(MessageRef, Out)>> {
        let Ok(store) = self.store() else {
            return Ok(Vec::new());
        };
        let mut all = Vec::new();
        for told in store.open_asks()?.iter().rev() {
            let last = ended(courier, told, words::NOT_WAITING);
            let shown = store.shown_for(&told.id)?.into_iter();
            all.extend(shown.map(|message| (message, last.clone())));
        }
        for turn in store.begun()? {
            let line = plain(words::FAREWELL);
            let shown = store.shown_for(&line_of(&turn.turn_id))?.into_iter();
            all.extend(shown.map(|message| (message, line.clone())));
        }
        Ok(all)
    }

    /// See [`Link::tells`].
    pub(crate) fn set_tells(&self, tells: bool) -> Result<CrewMessenger, Refused> {
        if tells && self.host.policy.forces_view_only() {
            return Err(Refused::Policy(self.host.policy));
        }
        let store = self.store()?;
        let link = store.link().map_err(unread)?;
        let link = link.ok_or(Refused::NotConnected)?;
        if link.tells != tells {
            store.set_tells(tells).map_err(unsaved)?;
            self.publish();
        }
        self.view()
    }

    /// The connection as it is now. A later one has a higher `rev`.
    pub(crate) fn view(&self) -> Result<CrewMessenger, Refused> {
        // Held while the rest is read, so that a higher one is never older.
        let mut rev = self.rev.lock();
        let link = match self.store() {
            Err(Refused::NotConnected) => None,
            store => store?.link().map_err(unread)?,
        };
        *rev = unsigned(now()).max(*rev + 1);
        let trouble = *self.trouble.lock();
        let state = match &link {
            _ if self.host.policy.is_off() => CrewMessengerState::TurnedOff,
            None => CrewMessengerState::None,
            Some(link) => state_of(link.state, trouble),
        };
        let mut view = CrewMessenger {
            rev: *rev,
            state,
            kind: None,
            contact: None,
            person: None,
            since: None,
            tells: true,
        };
        if let Some(link) = link {
            view.kind = Some(link.kind.id().to_string());
            view.contact = Some(name(&link.contact.name, Some(&link.contact.username)));
            view.since = link.person.is_some().then(|| unsigned(link.since));
            view.person = link
                .person
                .map(|(person, _)| name(&person.name, person.username.as_deref()));
            view.tells = link.tells;
        }
        if let (CrewMessengerState::NoLine, Some(Trouble::NoLine { since })) = (state, trouble) {
            view.since = Some(unsigned(since));
        }
        Ok(view)
    }

    /// The state and every delta of the watch.
    pub(crate) fn watched(&self) -> Result<Value, Refused> {
        let messenger = self.view()?;
        Ok(json!(CrewMessengerWatchState { messenger }))
    }

    /// The talk with the person, while something may go there.
    pub(super) fn talk_now(&self) -> store::Result<Option<Address>> {
        let Ok(store) = self.store() else {
            return Ok(None);
        };
        let link = store.link()?;
        let link = link.filter(|link| link.state == LinkState::On && !self.host.policy.is_off());
        Ok(link.and_then(|link| link.person).map(|(_, talk)| talk))
    }

    /// Whether somebody is connected, whatever is wrong right now.
    pub(super) fn has_person(&self) -> store::Result<bool> {
        let Ok(store) = self.store() else {
            return Ok(false);
        };
        let link = store.link()?.filter(|_| !self.host.policy.is_off());
        Ok(link.is_some_and(|link| link.person.is_some()))
    }

    /// Whether what goes out arrives, as far as anybody can tell.
    pub(super) fn is_on(&self) -> store::Result<bool> {
        let has_trouble = self.trouble.lock().is_some();
        Ok(!has_trouble && self.talk_now()?.is_some())
    }

    pub(super) fn publish(&self) {
        let hub = self.host.relay.watches();
        let told = hub.try_publish(WatchKind::Crew, SCOPE, || self.watched());
        if let Err(refused) = told {
            log::warn!("[crew-messenger] a change was not sent: {refused:?}");
        }
    }

    pub(super) fn set_trouble(&self, trouble: Option<Trouble>) {
        let before = std::mem::replace(&mut *self.trouble.lock(), trouble);
        if before != trouble {
            log::info!("[crew-messenger] trouble: {trouble:?}");
            self.publish();
        }
    }

    /// The code of the hello, as long as it works.
    pub(super) fn code(&self, now: i64) -> Option<String> {
        let hello = self.hello.lock();
        let hello = hello.as_ref().filter(|hello| hello.left(now).is_some());
        hello.map(|hello| hello.code.clone())
    }

    /// Somebody said it.
    pub(super) fn code_is_used(&self) {
        *self.hello.lock() = None;
    }

    /// After what and for how long to look for news now. `None` when nobody may
    /// write, and nobody can say hello either.
    pub(super) fn next_look(&self, now: i64) -> store::Result<Option<(Option<Mark>, Duration)>> {
        let Ok(store) = self.store() else {
            return Ok(None);
        };
        let Some(link) = store.link()?.filter(|_| !self.host.policy.is_off()) else {
            return Ok(None);
        };
        let wait = match (link.state, &link.person) {
            (LinkState::On | LinkState::Blocked, Some(_)) => LOOK_FOR,
            (LinkState::Hello, None) => {
                let left = self.hello.lock().as_ref().and_then(|hello| hello.left(now));
                let Some(left) = left else {
                    return Ok(None);
                };
                // Whole seconds are asked for, and none would not wait at all.
                left.clamp(Duration::from_secs(1), LOOK_FOR)
            }
            _ => return Ok(None),
        };
        Ok(Some((link.looks_after(now), wait)))
    }

    /// Starts the one reader, if there is something to read. With `courier` it
    /// has just been connected; without, the key that is kept is used.
    fn read_with(
        self: &Arc<Self>,
        reading: &mut Option<JoinHandle<()>>,
        courier: Option<Arc<dyn Courier>>,
    ) {
        if matches!(self.next_look(now()), Ok(None)) {
            return;
        }
        let reader = Reader::new(Arc::clone(self), courier, now());
        *reading = Some(self.host.runtime.spawn(reader.run()));
    }

    /// The key that is kept for `contact`.
    pub(super) async fn kept_key(&self, contact: &Contact) -> Result<Option<Key>, KeyError> {
        let contact = contact.clone();
        self.with_keys(move |keys| keys.read(&contact)).await
    }

    async fn keep_key(&self, checked: &Checked, before: Option<Contact>) -> Result<(), KeyError> {
        if !checked.is_new {
            return Ok(());
        }
        let (contact, key) = (checked.contact.clone(), checked.key.clone());
        self.with_keys(move |keys| keys.save(&contact, &key, before.as_ref()))
            .await
    }

    async fn forget_key(&self, contact: &Contact) -> Result<(), KeyError> {
        let contact = contact.clone();
        self.with_keys(move |keys| keys.forget(&contact)).await
    }

    /// The keychain may ask the person something, so it has a thread of its own.
    async fn with_keys<T: Send + 'static>(
        &self,
        work: impl FnOnce(&KeyPlace) -> Result<T, KeyError> + Send + 'static,
    ) -> Result<T, KeyError> {
        let keys = Arc::clone(&self.keys);
        let done = self.host.runtime.spawn_blocking(move || work(&keys));
        done.await.map_err(|_| KeyError::Keychain)?
    }
}

/// Ends the reading for sure: the messenger takes only one reader at a time.
async fn stop(reading: &mut Option<JoinHandle<()>>) {
    if let Some(task) = reading.take() {
        task.abort();
        let _ = task.await;
    }
}

fn state_of(state: LinkState, trouble: Option<Trouble>) -> CrewMessengerState {
    match (state, trouble) {
        (_, Some(Trouble::NoKey)) => CrewMessengerState::NoKey,
        (LinkState::On, Some(Trouble::NoLine { .. })) => CrewMessengerState::NoLine,
        (LinkState::On, None) => CrewMessengerState::On,
        (LinkState::Hello, _) => CrewMessengerState::Hello,
        (LinkState::KeyRefused, _) => CrewMessengerState::Refused,
        (LinkState::ReadElsewhere, _) => CrewMessengerState::Elsewhere,
        (LinkState::Blocked, _) => CrewMessengerState::Blocked,
    }
}

fn name(name: &str, username: Option<&str>) -> CrewMessengerName {
    CrewMessengerName {
        name: name.to_string(),
        username: username.map(str::to_string),
    }
}

fn unsigned(ms: i64) -> u64 {
    u64::try_from(ms).unwrap_or(0)
}

/// A message of only these words.
pub(super) fn plain(words: &str) -> Out {
    Out {
        who: None,
        words: Words::Exact(words.into()),
        buttons: Vec::new(),
        answers: None,
        silent: false,
    }
}

#[cfg(test)]
#[path = "link_tests.rs"]
mod tests;
