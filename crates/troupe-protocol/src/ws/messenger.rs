//! Writing with the crew from a messenger on the phone: what the page "Your
//! phone" shows, and the commands behind its buttons.

use std::fmt;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// How the connection stands. `none`: nothing is connected. `hello`: the key is
/// good, and nobody said hello with the code yet. `on`: it works. `refused`:
/// the messenger does not take the key any more. `elsewhere`: another computer
/// or a service reads what comes in. `blocked`: the person blocked the contact
/// in the messenger. `no_key`: this computer cannot read the key it kept.
/// `no_line`: there was no connection for 10 minutes; it goes on by itself.
/// `turned_off`: an administrator turned remote access off, so nothing is read
/// there, whether something is connected or not. A client shows `unknown` as a
/// connection that does not work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CrewMessengerState {
    None,
    Hello,
    On,
    Refused,
    Elsewhere,
    Blocked,
    NoKey,
    NoLine,
    TurnedOff,
    #[serde(other)]
    Unknown,
}

/// What somebody is called in the messenger.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CrewMessengerName {
    pub name: String,
    /// Without the `@`. A person may have none, a contact always has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
}

/// The connection with the messenger, for every device that may look. Neither
/// the key nor the code of a hello is ever in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CrewMessenger {
    /// Higher for each later change, also after the host was started again. Of
    /// two the higher one counts.
    pub rev: u64,
    pub state: CrewMessengerState,
    /// The messenger, as in [`CrewMessengerConnectPayload`]. Absent when
    /// nothing is connected, like `contact`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// What the person made for their crew in the messenger.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contact: Option<CrewMessengerName>,
    /// The one who may write. Absent until somebody said hello.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub person: Option<CrewMessengerName>,
    /// Epoch ms. With `no_line` it says when the connection was lost, else
    /// since when `person` is connected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<u64>,
    /// Whether the crew tells there what nobody asked for there: that somebody
    /// needs the person, or that a routine is done.
    pub tells: bool,
}

/// State and every delta of the `messenger` scope of the `crew` watch: all of
/// it each time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CrewMessengerWatchState {
    pub messenger: CrewMessenger,
}

/// Payload of `crew_messenger_connect`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CrewMessengerConnectPayload {
    /// `telegram`.
    pub kind: String,
    /// What the person pasted: the key, or a whole message with the key in it.
    /// Without it the key that is kept is used again: for a new code, to take
    /// the contact back from another computer, or to try once more after a
    /// block.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
}

/// How a person says hello. Whoever sends it first is the one who may write.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CrewMessengerCode {
    /// Opens the talk with the contact, with the code in it.
    pub link: String,
    /// The code itself, to type into that talk.
    pub typed: String,
    /// It works until then (epoch ms), and once.
    pub until: u64,
}

/// The reply to `crew_messenger_connect`, `crew_messenger_set` and
/// `crew_messenger_disconnect`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewMessengerReply {
    pub messenger: CrewMessenger,
    /// Only after `crew_messenger_connect`, and only while nobody is
    /// connected. It is in no other answer: whoever lost it asks for a new one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<CrewMessengerCode>,
    /// Only after `crew_messenger_disconnect`: this computer's keychain did not
    /// give the key up. Only a new key made in the messenger ends the old one
    /// for sure then.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub key_left: bool,
    /// Only after `crew_messenger_disconnect`: work that was begun from the
    /// messenger is not over. It goes on, and is stopped in its chat.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub goes_on: bool,
}

/// Payload of `crew_messenger_set`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CrewMessengerSetPayload {
    /// See [`CrewMessenger::tells`].
    pub tells: bool,
}

impl fmt::Debug for CrewMessengerName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("CrewMessengerName")
    }
}

impl fmt::Debug for CrewMessengerConnectPayload {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CrewMessengerConnectPayload")
            .field("has_key", &self.key.is_some())
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for CrewMessengerCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CrewMessengerCode")
            .field("until", &self.until)
            .finish_non_exhaustive()
    }
}
