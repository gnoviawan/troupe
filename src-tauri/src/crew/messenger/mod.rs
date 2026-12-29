//! Writing with the crew from a messenger on the phone.
//!
//! This file is the contract: what comes in, what goes out, and the ways a call
//! can fail, in words no messenger has a part in. A [`Courier`] carries both
//! ways, one file for each messenger. What waits and what was sent is in the
//! [`store`], the key in [`key`].
//!
//! What a person wrote, who they are and where they are reached is [`Quiet`] or
//! an id of its own type: none of it can be read in a log line, however it got
//! there.
//!
//! [`link`] connects the person and ends that, [`reader`] reads what they
//! write, and [`inbox`] brings it to the teammate it is for, whom [`routing`]
//! finds. What the teammates say to it becomes messages in [`text`], with the
//! files of [`files_out`], and [`outbox`] sends all that waits. [`at_work`] shows
//! that somebody works on it. [`asks`] tells what the crew asks and takes the
//! answer. [`news`] tells what nobody asked for there, [`rings`] sees to it that
//! only one thing on the phone rings for it, and [`clock`] says what time it is.
//! [`start`] begins it all, once nothing is missing any more ([`IS_OFFERED`]).
// Some of what is written down here has no user yet.
#![allow(dead_code)]

mod asks;
mod at_work;
mod clock;
pub mod courier;
mod files_in;
mod files_later;
mod files_out;
mod inbox;
pub mod key;
mod letter;
pub(crate) mod link;
mod news;
mod outbox;
mod reader;
mod rings;
mod routing;
pub mod store;
mod telegram;
#[cfg(test)]
pub(crate) mod test_host;
#[cfg(test)]
pub(crate) mod test_server;
mod text;
mod troupe_at;
mod words;

use std::fmt;
use std::ops::Deref;
use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use clock::now;
pub use courier::Courier;
pub(crate) use inbox::said_later;
pub use key::Key;
pub(crate) use link::Messenger;
pub(crate) use rings::rings_for;

use crate::web::WsRelaySink;

/// Whether this Troupe offers it. This line is all that holds it back: with
/// `false` nothing is opened or read, and every request and the watch answer
/// `unsupported`. It becomes `true` when what comes in gets its turn and the
/// answers go out.
const IS_OFFERED: bool = false;

static INSTALLED: OnceLock<Arc<Messenger>> = OnceLock::new();

/// Opens the records in `data_dir`, if somebody connected before, and reads again
/// what the connected person writes. Both hosts call it once the crew can work. One process has a data
/// directory for itself, so nobody else reads with the same records.
pub fn start(data_dir: &Path, relay: Arc<WsRelaySink>, runtime: &tokio::runtime::Handle) {
    if !IS_OFFERED || INSTALLED.get().is_some() {
        return;
    }
    let host = link::Host::of_this_computer(data_dir, relay, runtime.clone());
    let messenger = Messenger::open(data_dir, host);
    if INSTALLED.set(Arc::clone(&messenger)).is_ok() {
        news::listen();
        messenger.go_on();
        if let Some(crew) = super::installed() {
            crew.requests.on_change(|_| look());
        }
    }
}

/// Something that the crew asked may be new or over.
pub(crate) fn look() {
    if let Some(messenger) = installed() {
        messenger.queue.look();
    }
}

/// Ends the reading. Call it before the agents are stopped.
pub async fn stop() {
    if let Some(messenger) = installed() {
        messenger.stop().await;
    }
}

/// The messenger of this host, when it is offered.
#[must_use]
pub(crate) fn installed() -> Option<Arc<Messenger>> {
    #[cfg(test)]
    if let Some(messenger) = test_install::current() {
        return Some(messenger);
    }
    INSTALLED.get().cloned()
}

/// Whether anybody ever connected a messenger with this host, so that something
/// may be for it.
#[must_use]
pub(crate) fn is_used() -> bool {
    installed().is_some_and(|messenger| messenger.has_store())
}

/// An installed messenger for one test, seen only on the test's own thread. Use
/// a current-thread runtime.
#[cfg(test)]
pub(crate) mod test_install {
    use std::cell::RefCell;
    use std::sync::Arc;

    use super::Messenger;

    thread_local! {
        static CURRENT: RefCell<Option<Arc<Messenger>>> = const { RefCell::new(None) };
    }

    pub(super) fn current() -> Option<Arc<Messenger>> {
        CURRENT.with(|current| current.borrow().clone())
    }

    /// Uninstalls when dropped.
    pub(crate) struct Installed;

    impl Drop for Installed {
        fn drop(&mut self) {
            CURRENT.with(|current| current.borrow_mut().take());
        }
    }

    pub(crate) fn install(messenger: Arc<Messenger>) -> Installed {
        super::news::listen();
        CURRENT.with(|current| *current.borrow_mut() = Some(messenger));
        Installed
    }
}

/// The messengers there are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Telegram,
}

impl Kind {
    /// The name that the person knows it by.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Telegram => telegram::NAME,
        }
    }

    /// Its name on the wire.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Self::Telegram => "telegram",
        }
    }

    /// The one with this [`Self::id`].
    #[must_use]
    pub fn find(id: &str) -> Option<Self> {
        [Self::Telegram].into_iter().find(|kind| kind.id() == id)
    }

    /// Where the person makes a contact for their crew.
    #[must_use]
    pub fn contact_maker(self) -> &'static str {
        match self {
            Self::Telegram => telegram::CONTACT_MAKER,
        }
    }

    /// The key in what the person pasted, which may be a whole message with the
    /// key in it. `None` when there is none, or only a part of one. The
    /// messenger is not asked.
    #[must_use]
    pub fn find_key(self, pasted: &str) -> Option<Key> {
        match self {
            Self::Telegram => telegram::find_key(pasted),
        }
    }

    /// The courier that uses `key`. No call is made yet. It fails only when
    /// this computer cannot make secure connections at all.
    pub fn courier(self, key: Key) -> Result<Arc<dyn Courier>, Failed> {
        match self {
            Self::Telegram => Ok(Arc::new(telegram::Telegram::new(key)?)),
        }
    }
}

/// Letters and digits that nobody mixes up when they type them.
const CODE_LETTERS: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// `length` random letters and digits, five bits in each, that no one can
/// guess. `None` when this computer gives no random numbers.
#[must_use]
pub fn random_code(length: usize) -> Option<String> {
    let mut bytes = vec![0_u8; length];
    getrandom::getrandom(&mut bytes).ok()?;
    let letter = |byte: u8| char::from(CODE_LETTERS[usize::from(byte % 32)]);
    Some(bytes.into_iter().map(letter).collect())
}

/// Text of a person or a member, a name, or an address with either in it. Its
/// `Debug` tells only how long it is.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Quiet(String);

impl fmt::Debug for Quiet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "<{} characters>", self.0.chars().count())
    }
}

impl Deref for Quiet {
    type Target = str;
    fn deref(&self) -> &str {
        &self.0
    }
}

impl From<String> for Quiet {
    fn from(text: String) -> Self {
        Self(text)
    }
}

impl From<&str> for Quiet {
    fn from(text: &str) -> Self {
        Self(text.to_string())
    }
}

/// An id that only the courier reads. It is safe to store and to compare, and
/// its `Debug` says nothing.
macro_rules! opaque {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(String);

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(stringify!($name))
            }
        }
    };
}

opaque! {
    /// A talk, where [`Courier::send`] brings something to.
    Address
}
opaque! {
    /// One message in a talk, of either side.
    MessageRef
}
opaque! {
    /// The account of a person. It stays the same when they change their name.
    PersonId
}
opaque! {
    /// A file that came in and was not fetched yet.
    FileRef
}
opaque! {
    /// A press that waits for [`Courier::answer_press`].
    PressId
}

/// The number the messenger gave to something that came in. The same thing
/// always has the same one. They mostly rise, but may begin anew somewhere
/// lower after a quiet week, so a lower one is not an older one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Mark(pub i64);

/// What a look for news brought.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct News {
    /// In the order it was sent.
    pub came: Vec<Came>,
    /// Up to where this look read, what nobody can use included. Given to the
    /// next [`Courier::receive`] it says that all of this is saved. `None` when
    /// there was nothing: then the mark from before stays.
    pub up_to: Option<Mark>,
}

/// One thing that came in, from anybody at all. Whether it is the person who
/// connected the messenger is for the caller to find out.
/// [`What::InAGroup`] does not say who: [`Self::from`] is nobody there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Came {
    pub mark: Mark,
    /// When it was written, in Unix milliseconds. A press has the time it was
    /// fetched, since the messenger does not tell.
    pub at: i64,
    pub from: Person,
    pub talk: Address,
    pub what: What,
}

/// Who wrote or pressed. Always a human's account, never another program.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Person {
    pub id: PersonId,
    pub name: Quiet,
    /// Without the `@`.
    pub username: Option<Quiet>,
}

/// All but [`What::InAGroup`] comes from a talk between one person and the
/// contact.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum What {
    /// They opened the talk, by the link of [`Courier::hello_link`] with its
    /// code. The code may also come as a [`What::Message`] when they typed it.
    Hello(Option<Quiet>),
    Command(Command, MessageRef),
    Message(Written),
    /// They changed a message. It holds the whole new one, under the
    /// [`Written::message`] of the first.
    Changed(Written),
    Pressed(Press),
    /// They do not want to hear from the contact any more.
    Blocked,
    /// They took that back.
    Unblocked,
    /// The contact is in a group, or somebody writes there. Nothing of what is
    /// said there is handed over: the answer is [`Courier::leave`].
    InAGroup,
}

/// The commands in the contact's menu ([`Courier::introduce`]). Anything else
/// that looks like one is a [`What::Message`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Command {
    Stop,
    Crew,
}

/// A message as it was written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Written {
    pub message: MessageRef,
    /// The words, or those under a picture or a file. Empty when there are
    /// none. Not the person's own when it is [`Self::forwarded`].
    pub text: Quiet,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forwarded: Option<Forwarded>,
    /// The part of another message that they picked to answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quoted: Option<Quiet>,
    /// The message that this one answers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answers: Option<MessageRef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<FileCame>,
    /// Messages with the same one were sent as one and come one by one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<Quiet>,
    /// It has something in it that nobody here can read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unreadable: Option<Unreadable>,
}

/// Somebody else wrote it, or another program put it in. By whom, when the
/// messenger tells.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Forwarded {
    pub from: Option<Quiet>,
}

/// What a message had in it that is neither words, a picture nor a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Unreadable {
    Voice,
    Video,
    Other,
}

/// A file of a message. All of it is only what the messenger says: the bytes
/// are looked at after [`Courier::fetch_file`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileCame {
    pub file: FileRef,
    /// `None` for a picture, which has none.
    pub name: Option<Quiet>,
    pub claimed_type: Option<String>,
    pub bytes: Option<u64>,
}

/// A press on a [`Button`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Press {
    pub press: PressId,
    /// The [`Does::Press`] of the button, or anything else: whoever can write
    /// to the contact can make one up.
    pub code: Quiet,
    pub on: Option<MessageRef>,
}

/// One message to send, or what a message is to become.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Out {
    /// Who says it, on a line of its own over the words.
    pub who: Option<Quiet>,
    pub words: Words,
    /// In the order they are read.
    #[serde(default)]
    pub buttons: Vec<Button>,
    /// The message this answers. It is sent also when that one is gone. A
    /// change of a message leaves it as it is.
    #[serde(default)]
    pub answers: Option<MessageRef>,
    /// Arrives without a sound.
    #[serde(default)]
    pub silent: bool,
}

/// The words of an [`Out`]. No link in them is opened by anybody but the
/// person: the courier asks for no preview and has no picture fetched.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Words {
    /// Shown letter for letter: whatever looks like Markdown in it stays as it
    /// is. For all that a yes depends on.
    Exact(Quiet),
    /// What a member wrote, as Markdown. The courier shows tables and code as
    /// well as the messenger can and leaves out the other marks. Nothing in it
    /// can become a button, a picture or a hidden link: an address stands there
    /// in full.
    Markdown(Quiet),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Button {
    pub words: String,
    pub does: Does,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Does {
    /// Comes back as [`Press::code`]. At most [`MAX_PRESS_BYTES`].
    Press(Quiet),
    /// Opens an address that begins with `https://`.
    Open(Quiet),
}

/// What every messenger can carry in a button. The codes of the store are
/// shorter.
pub const MAX_PRESS_BYTES: usize = 64;

/// A file to send.
#[derive(Clone, Copy)]
pub struct FileOut<'a> {
    pub name: &'a str,
    pub bytes: &'a [u8],
    pub answers: Option<&'a MessageRef>,
    pub silent: bool,
}

/// What the person made for their crew in the messenger.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Contact {
    /// Another contact has another one; a new key for the same has the same.
    pub id: PersonId,
    pub name: Quiet,
    /// Without the `@`.
    pub username: Quiet,
}

/// What a messenger allows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// The biggest file that [`Courier::fetch_file`] can get, in bytes.
    pub file_in: u64,
    /// The biggest [`FileOut`], in bytes.
    pub file_out: u64,
    /// How much time to leave between two messages to one talk.
    pub between: Duration,
}

/// Why a call did not do what it is for. It holds a kind and a number, never a
/// text of the messenger or an address, so it may be logged as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failed {
    /// The key is wrong or was taken back. No call will work with it.
    KeyRefused,
    /// Somebody else reads what comes in for this contact. Only from
    /// [`Courier::receive`].
    ReadElsewhere(Reader),
    /// Nothing more before that time is over.
    TooMany(Duration),
    /// The person blocked the contact, or their account is gone.
    Blocked,
    /// No connection, no answer in time, or the messenger has a fault of its
    /// own. The same call may work later.
    NoLine {
        /// It may have done what was asked all the same: the line broke only
        /// after it was sent.
        maybe_done: bool,
    },
    /// The messenger is there and does not take this. It will not take it the
    /// next time either.
    NotTaken(NotTaken),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reader {
    /// Another computer with the same key.
    Computer,
    /// A service that the messenger calls (a webhook).
    Service,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotTaken {
    /// There are no words.
    Empty,
    /// Too many words, parts or buttons.
    TooLong,
    /// The file is too big.
    TooBig,
    /// The message, the file or the press is not there any more.
    Gone,
    /// An address in a button that the messenger does not open.
    BadLink,
    /// The answer could not be read.
    Unclear,
    /// Refused with this HTTP status.
    Refused(u16),
}

impl fmt::Display for Failed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self, f)
    }
}

impl std::error::Error for Failed {}
