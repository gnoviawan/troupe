//! What a messenger has to do for the crew. The one file that knows a messenger
//! implements [`Courier`]; nothing else calls one by name.

use std::time::Duration;

use async_trait::async_trait;

use super::{
    Address, Command, Contact, Failed, FileOut, FileRef, Limits, Mark, MessageRef, News, NotTaken,
    Out, PressId, Reader,
};

/// Carries messages between one contact in a messenger and this computer.
///
/// It holds the key and no other state: it neither saves nor repeats anything,
/// and two calls at once do not wait for each other. When to try again, and how
/// long to leave between two messages ([`Limits::between`]), is the caller's
/// business. Every call ends by itself after a while, and what comes back is
/// bounded in size.
///
/// No method logs, and no [`Failed`] holds, the key, a text, a name or an
/// address.
#[async_trait]
pub trait Courier: Send + Sync {
    fn limits(&self) -> Limits;

    /// Asks the messenger whose key this is, and whether something else is told
    /// already what comes in there. Changes nothing.
    async fn check_key(&self) -> Result<(Contact, Option<Reader>), Failed>;

    /// The link that opens the talk with `contact` and says hello with `code`,
    /// which may be up to 64 letters, digits, `_` and `-`.
    fn hello_link(&self, contact: &Contact, code: &str) -> String;

    /// Tells the messenger what stands in a talk that is still empty, and the
    /// menu of commands with a few words on each.
    async fn introduce(&self, about: &str, menu: &[(Command, &str)]) -> Result<(), Failed>;

    /// What came in after `after`, or from the beginning. When there is nothing
    /// it waits up to `wait` for something, and then answers no news.
    ///
    /// Calling it with a mark promises that everything up to there is saved:
    /// the messenger forgets it then, and gives it again until then. So save
    /// the news first, and call this with their [`News::up_to`] after that. It
    /// may bring something twice.
    ///
    /// Something that cannot be read is left out, and never stops what comes
    /// after it.
    async fn receive(&self, after: Option<Mark>, wait: Duration) -> Result<News, Failed>;

    /// Whether `out` can be sent or be what a message becomes, as far as that
    /// can be told without asking: the words are not too long and the buttons
    /// are ones the messenger has. It is shown whole or not taken; nothing is
    /// ever cut.
    fn fits(&self, out: &Out) -> Result<(), NotTaken>;

    /// Sends one message. After [`Failed::NoLine`] with `maybe_done` it may
    /// have arrived.
    async fn send(&self, to: &Address, out: &Out) -> Result<MessageRef, Failed>;

    /// Makes a message of ours say `out`, buttons included: without any in
    /// `out` those that were there are gone. It makes no sound. Doing it twice
    /// is as good as once.
    async fn change(&self, at: &Address, message: &MessageRef, out: &Out) -> Result<(), Failed>;

    /// Ends the waiting that a press shows on the phone, with a short notice
    /// when there are `words`. A press that is long over is no failure.
    async fn answer_press(&self, press: &PressId, words: Option<&str>) -> Result<(), Failed>;

    /// Shows for a few seconds that somebody is at work on an answer.
    async fn busy(&self, at: &Address) -> Result<(), Failed>;

    async fn send_file(&self, to: &Address, file: FileOut<'_>) -> Result<MessageRef, Failed>;

    /// The bytes of a file that came in: all of them, or
    /// [`NotTaken::TooBig`] when there are more than `up_to`, however many the
    /// messenger said.
    async fn fetch_file(&self, file: &FileRef, up_to: u64) -> Result<Vec<u8>, Failed>;

    /// Leaves a group ([`super::What::InAGroup`]). Not to be in it any more is
    /// no failure.
    async fn leave(&self, group: &Address) -> Result<(), Failed>;
}
