//! Writing with the crew from a messenger on the phone, pure: what the host tells of the connection,
//! what in a pasted text is the key, and the words for a connection that does not work.
//!
//! No key, code or name of a person is in an error or a log: [`Trouble`] has a kind only.

use serde_json::Value;
use troupe_protocol::ws::{CrewMessenger, CrewMessengerName, CrewMessengerReply, CrewMessengerState as Is, CrewMessengerWatchState};

/// The scope of the `crew` watch that tells of the connection.
pub const SCOPE: &str = "messenger";
/// The one messenger there is.
pub const TELEGRAM: &str = "telegram";
/// How long a code works, by the host's word (ms).
const CODE_MS: u64 = 10 * 60 * 1000;

/// The connection a frame of the watch tells of. None from a host that has no such scope: an older
/// one answers with its Crew view.
#[must_use]
pub fn watched(frame: &Value) -> Option<CrewMessenger> {
    frame.get("messenger")?;
    serde_json::from_value::<CrewMessengerWatchState>(frame.clone()).ok().map(|frame| frame.messenger)
}

/// The answer to a command.
#[must_use]
pub fn reply(value: Value) -> Option<CrewMessengerReply> {
    serde_json::from_value(value).ok()
}

/// The key in what a person pasted: the key alone, or a whole message with the key in it. The same
/// rule as the host's, so what is taken here is taken there.
#[must_use]
pub fn find_key(pasted: &str) -> Option<&str> {
    pasted.split_whitespace().find(|word| {
        let Some((number, rest)) = word.split_once(':') else { return false };
        let is_letter = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'-';
        (5..=20).contains(&number.len())
            && number.bytes().all(|b| b.is_ascii_digit())
            && (30..=100).contains(&rest.len())
            && rest.bytes().all(is_letter)
    })
}

/// When a code ends by the clock of this device, which can be minutes off the host's: then the code
/// has its whole time from now.
#[must_use]
pub fn code_ends(until: u64, now: u64) -> u64 {
    let left = until.checked_sub(now).filter(|left| *left <= CODE_MS);
    now + left.unwrap_or(CODE_MS)
}

/// "Dina (@dina_kopi)", or only the name.
#[must_use]
pub fn who(name: &CrewMessengerName) -> String {
    match &name.username {
        Some(username) => format!("{} (@{username})", name.name),
        None => name.name.clone(),
    }
}

/// "@kopi_arunika_crew_bot": what a person looks for in the messenger.
#[must_use]
pub fn contact(messenger: &CrewMessenger) -> String {
    match &messenger.contact {
        Some(CrewMessengerName { username: Some(username), .. }) => format!("@{username}"),
        Some(contact) => contact.name.clone(),
        None => "your contact".to_owned(),
    }
}

/// Whether a key is what the person needs next. Of a contact that went to another computer before
/// anybody said hello, a new one for this computer is as good.
#[must_use]
pub fn needs_key(now: &CrewMessenger) -> bool {
    matches!(now.state, Is::None | Is::Refused | Is::NoKey) || now.state == Is::Elsewhere && now.person.is_none()
}

/// What the page says of a connection that does not work. `since` is the time of day the line went.
#[must_use]
pub fn broken(messenger: &CrewMessenger, since: Option<&str>) -> Option<String> {
    let words = match messenger.state {
        Is::None | Is::Hello | Is::On => return None,
        Is::Refused => "Telegram doesn't take the key any more. Paste a new one.",
        // Somebody who never said hello can as well begin with a contact of their own.
        Is::Elsewhere if messenger.person.is_none() => {
            "Another computer uses this contact. Disconnect it there, or make a new one for this computer."
        }
        Is::Elsewhere => "Another computer uses this contact.",
        Is::Blocked => "You blocked your crew in Telegram. Unblock it there, then press Try again.",
        Is::NoKey => "Your computer can't read the key it kept. Send BotFather /token and paste the new one.",
        Is::NoLine => {
            return Some(match since {
                Some(since) => format!("No connection to Telegram since {since}. It goes on by itself."),
                None => "No connection to Telegram right now. It goes on by itself.".to_owned(),
            });
        }
        Is::TurnedOff => TURNED_OFF,
        Is::Unknown => "Telegram doesn't work right now.",
    };
    Some(words.to_owned())
}

const TURNED_OFF: &str = "Your administrator turned this off.";

/// Why a press did nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// What was pasted has no key in it. Nothing was sent.
    NotAKey,
    KeyRefused,
    InUse,
    NoLine,
    /// The computer has no key to go on with.
    KeyGone,
    MayNot,
    TurnedOff,
    /// The administrator lets other devices look only.
    LooksOnly,
    NotSaved,
    /// The computer can't read what it wrote down about the connection.
    Unreadable,
    /// No answer came: whether it was done, the watch tells.
    Lost,
    Other,
}

impl Trouble {
    /// `code` is the one of the host's error, or the client's own `closed`.
    #[must_use]
    pub fn of(code: &str) -> Trouble {
        match code {
            "VALIDATION_ERROR" => Trouble::NotAKey,
            "CREW_MESSENGER_KEY_REFUSED" => Trouble::KeyRefused,
            "CREW_MESSENGER_IN_USE" => Trouble::InUse,
            "CREW_MESSENGER_NO_LINE" => Trouble::NoLine,
            "CREW_MESSENGER_NOT_CONNECTED" | "CREW_MESSENGER_NO_KEY" => Trouble::KeyGone,
            "CREW_MESSENGER_UNAVAILABLE" => Trouble::Unreadable,
            "CREW_WRITE_FAILED" => Trouble::NotSaved,
            "APPROVE_NOT_ALLOWED" => Trouble::MayNot,
            "REMOTE_POLICY_OFF" => Trouble::TurnedOff,
            "REMOTE_POLICY_VIEW_ONLY" => Trouble::LooksOnly,
            "closed" => Trouble::Lost,
            _ => Trouble::Other,
        }
    }

    #[must_use]
    pub fn words(self) -> &'static str {
        match self {
            Trouble::NotAKey => {
                "That is not the whole key. It looks like 123456789:AAF... and stands in BotFather's last message."
            }
            Trouble::KeyRefused => "Telegram doesn't know this key. Copy it again, or send BotFather /token for a new one.",
            Trouble::InUse => "Another service already uses this contact. Make a new one with /newbot.",
            Trouble::NoLine => "No connection right now.",
            Trouble::KeyGone => "Your computer has no key any more. Send BotFather /token and paste the new one.",
            Trouble::MayNot => "This device may not connect a phone. Do it on your computer.",
            Trouble::TurnedOff => TURNED_OFF,
            Trouble::LooksOnly => "Your administrator lets other devices only look.",
            Trouble::NotSaved => "Your computer couldn't save it. Its disk may be full.",
            Trouble::Unreadable => "Your computer can't read what it knows about Telegram.",
            Trouble::Lost => "The connection dropped before this finished. Try again.",
            Trouble::Other => "That didn't work. Try again.",
        }
    }

    /// Whether the same press can work a moment later, so the line has **Try again** beside it.
    #[must_use]
    pub fn passes(self) -> bool {
        matches!(self, Trouble::NoLine | Trouble::NotSaved | Trouble::Lost | Trouble::Other)
    }
}

/// Today's line about a connection that stopped, and the name of its reason: a line that was put
/// away stays away for the same one. None while it works, and while it repairs itself.
#[must_use]
pub fn on_today(state: Is) -> Option<(&'static str, &'static str)> {
    match state {
        Is::Refused => Some(("refused", "Telegram stopped working. The key is not valid any more.")),
        Is::NoKey => Some(("no_key", "Telegram stopped working. Your computer can't read the key.")),
        Is::Elsewhere => Some(("elsewhere", "Telegram goes to another computer now.")),
        Is::Blocked => Some(("blocked", "Your crew can't reach you in Telegram.")),
        Is::None | Is::Hello | Is::On | Is::NoLine | Is::TurnedOff | Is::Unknown => None,
    }
}

/// Whether the connection is whole again, so the next trouble is a new one.
#[must_use]
pub fn repaired(state: Is) -> bool {
    matches!(state, Is::None | Is::Hello | Is::On)
}

/// Whether somebody who types `query` into the search of Apps looks for this page.
#[must_use]
pub fn found(query: &str) -> bool {
    let query = query.trim().to_lowercase();
    query.len() >= 3 && TELEGRAM.starts_with(&query)
}

#[cfg(test)]
#[path = "crew_messenger_tests.rs"]
mod tests;
