//! A crew approval request in plain words: what it asks, what it offers, what is in it, whether all
//! of that is shown, and which of its words are new. The app's card and the host both take them from
//! here, so there is one judge of [`request_words::Missing`] and one of [`changed::Changed`].
//! [`work_words`] does the same for a job that a teammate goes on with, [`quote`] for somebody else's
//! words in a message of a person, and [`notices`] for the notifications about a teammate, which begin
//! like the answer they tell of ([`first_words`]). [`sent_by_app`] has the messages that nobody wrote,
//! [`pass`] finds the word of a teammate who has nothing to add to one, and [`reaction`] the emoji that
//! a teammate puts on it.

pub mod changed;
pub mod emoji;
pub mod files;
pub mod finding_words;
pub mod first_words;
pub mod letters;
pub mod names;
pub mod notices;
pub mod pass;
pub mod programs;
pub mod quote;
pub mod reaction;
pub mod request_words;
pub mod requests;
pub mod secrets;
pub mod sent_by_app;
pub mod shown_files;
pub mod talks;
pub mod work_words;
