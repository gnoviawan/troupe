//! `Modal` (React's `NewGroupModal`, `NewProjectModal`, `NewWorktreeModal` card): a form in the
//! one dialog shell ([`Dialog`]), 400 px wide unless told otherwise.

use rune::El;
use theme::Tokens;

use super::Dialog;

/// `Modal::new("new-group", "Create new group").child(body).footer(buttons).open(..)
/// .on_close(..).build(t, &mut layer)`. The card is keyed `{key}-dialog`.
pub struct Modal(Dialog);

impl Modal {
    pub fn new(key: impl Into<String>, title: impl Into<String>) -> Modal {
        Modal(Dialog::new(key, title).width(400.0))
    }
    pub fn child(self, e: El) -> Self {
        Modal(self.0.child(e))
    }
    pub fn footer(self, e: El) -> Self {
        Modal(self.0.footer(e))
    }
    /// The card's widest (`max-w-lg` is 512).
    pub fn width(self, w: f32) -> Self {
        Modal(self.0.width(w))
    }
    /// As [`Dialog::max_height`].
    pub fn max_height(self, window_h: f32) -> Self {
        Modal(self.0.max_height(window_h))
    }
    pub fn open(self, o: bool) -> Self {
        Modal(self.0.open(o))
    }
    /// As [`Dialog::keep_typed`].
    pub fn keep_typed(self, typed: bool) -> Self {
        Modal(self.0.keep_typed(typed))
    }
    pub fn on_close<S: 'static>(self, f: impl Fn(&mut S) + Clone + 'static) -> Self {
        Modal(self.0.on_close(f))
    }
    pub fn build(self, t: &Tokens, layer: &mut Vec<El>) {
        self.0.build(t, layer);
    }
}
