//! The word with which a member says that it has nothing to add, and the sign of
//! its reaction. The app reads both by the same rule, [`troupe_crew_words::pass`].

pub(super) use troupe_crew_words::pass::{read, shows_nothing, so_far, Reply, WORD};
pub(super) use troupe_crew_words::reaction::SIGN;

/// What a person may read of `reply`, when the member could not pass with it.
pub(super) fn without_word(reply: Option<String>) -> Option<String> {
    reply.and_then(|reply| read(&reply).text)
}
