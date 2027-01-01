//! The word with which a member says that it has nothing to add. The app reads
//! it by the same rule, [`troupe_crew_words::pass`].

pub(super) use troupe_crew_words::pass::{may_show, read, shows_nothing, Reply, WORD};

/// What a person may read of `reply`, when the member could not pass with it.
pub(super) fn without_word(reply: Option<String>) -> Option<String> {
    reply.and_then(|reply| read(&reply).text)
}
