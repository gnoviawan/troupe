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

/// A talk with such words. The host gives them a higher `rev` with each that comes, so a look that
/// names an older one has not seen the newest.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct UnseenTalk {
    #[serde(flatten)]
    pub talk: Talk,
    pub rev: i64,
}

/// The line on a request that waits only because of such words.
#[must_use]
pub fn asks_because_unseen(member: &str) -> String {
    format!("{member} asks because you haven't seen what was written in Telegram.")
}

#[cfg(test)]
#[path = "talks_tests.rs"]
mod tests;
