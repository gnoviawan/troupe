//! An answer in a talk that draws all its rows on every commit, as Crew's do. Code keeps a whole row
//! ([`probe::cached`]). A row of Crew also has faces, requests and presses that read the app's state,
//! so there only the words are kept, and they are what costs.

use std::hash::Hash;

use rune::El;
use theme::Tokens;

use super::{Hooks, probe, reply_prose};

/// [`Hooks`] whose answers are noted while words are drawn, so that the words are drawn again when one
/// of them changes.
pub struct Kept<S>(Hooks<S>);

impl<S: 'static> Kept<S> {
    #[must_use]
    pub fn new(hooks: &Hooks<S>) -> Self {
        Self(probe::recording(hooks))
    }

    /// [`Hooks::for_message`].
    #[must_use]
    pub fn for_message(&self, message_id: &str) -> Self {
        Self(self.0.for_message(message_id))
    }

    #[must_use]
    pub fn hooks(&self) -> &Hooks<S> {
        &self.0
    }
}

/// [`prose`](super::prose) that is kept while it would show the same. `words` are its Markdown, and it
/// is called only when `of`, which is all they are made from, changed, or the look, or an answer of
/// `hooks`. While more words come, only the part that is still written is drawn again.
pub fn kept_prose<S: 'static>(
    t: &'static Tokens,
    key: &str,
    of: impl Hash,
    streaming: bool,
    hooks: &Kept<S>,
    words: impl FnOnce() -> String,
) -> El {
    let hooks = &hooks.0;
    // The probes cover what the hooks answer and the scope what their handlers name. The chips of
    // members and the font are neither.
    let names = hooks.mentions.as_ref().map(|names| names.key);
    let look = (probe::tokens_id(t), hooks.body_font, names, hooks.formulas, hooks.href_as_written);
    probe::cached(key.to_owned(), key.to_owned(), (of, streaming, look), hooks, || reply_prose(t, key, &words(), streaming, hooks))
}
