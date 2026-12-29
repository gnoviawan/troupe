//! A crew approval request in plain words: what it asks, what it offers, what is in it, whether all
//! of that is shown, and which of its words are new. The app's card and the host both take them from
//! here, so there is one judge of [`request_words::Missing`] and one of [`changed::Changed`].
//! [`work_words`] does the same for a job that a teammate goes on with, and [`first_words`] says how an
//! answer begins.

pub mod changed;
pub mod files;
pub mod finding_words;
pub mod first_words;
pub mod letters;
pub mod names;
pub mod programs;
pub mod request_words;
pub mod requests;
pub mod secrets;
pub mod shown_files;
pub mod talks;
pub mod work_words;
