//! The talks of the crew, and the ones with words from the phone that nobody looked at in Troupe yet.

use serde::{Deserialize, Serialize};

/// `{"memberId": ..}` or `{"groupId": ..}`.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
pub enum Talk {
    /// The own chat of this teammate, whichever chat that is now.
    #[serde(rename = "memberId")]
    Member(String),
    #[serde(rename = "groupId")]
    Group(String),
}

/// A talk with such words. Each gets a higher `rev` than those before, so a look that names an
/// older one has not seen the newest.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct UnseenTalk {
    #[serde(flatten)]
    pub talk: Talk,
    pub rev: i64,
    /// The messages up to `rev` that nobody looked at, the oldest first, by their ids in the talk.
    /// A look has seen each of them. A long list comes in parts, each with the `rev` of its last.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub messages: Vec<String>,
}

impl UnseenTalk {
    /// What a look names that saw all the messages of `talk` up to `rev`.
    #[must_use]
    pub fn up_to(talk: Talk, rev: i64) -> Self {
        Self { talk, rev, messages: Vec::new() }
    }
}

/// The line on a request that waits only because of such words.
#[must_use]
pub fn asks_because_unseen(member: &str) -> String {
    format!("{member} asks because you haven't seen what was written in Telegram.")
}

/// The same on a request that still waits when somebody has looked since.
#[must_use]
pub fn asked_because_unseen(member: &str) -> String {
    format!("{member} asked because you hadn't seen what was written in Telegram.")
}

#[cfg(test)]
#[path = "talks_tests.rs"]
mod tests;
