//! A crew approval request in plain words: what it asks, what it offers, what is in it, and whether
//! all of that is shown. The app's card and the host both take them from here, so there is one judge
//! of [`request_words::Missing`].

pub mod files;
pub mod finding_words;
pub mod names;
pub mod request_words;
pub mod requests;
pub mod shown_files;
