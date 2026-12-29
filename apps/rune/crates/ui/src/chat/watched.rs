//! Tells the app where the chat, and those of its messages that the app asks about, stand in the
//! window.

use std::rc::Rc;

use rune::El;

use super::Ctx;
use super::timeline::{Row, RowKind};

pub struct Watched<S> {
    /// What scrolls the messages.
    pub list: Rc<dyn Fn(El) -> El>,
    /// The row of the person's message with this id.
    pub row: Rc<dyn Fn(&S, El, &str) -> El>,
    /// What that message says, without its pictures and files.
    pub words: Rc<dyn Fn(&S, El, &str) -> El>,
}

impl<S> Clone for Watched<S> {
    fn clone(&self) -> Self {
        Watched { list: self.list.clone(), row: self.row.clone(), words: self.words.clone() }
    }
}

/// `drawn` is `row`.
pub(super) fn row<S>(ctx: &Ctx<S>, s: &S, row: &Row, drawn: El) -> El {
    let (Some(watched), RowKind::User(index)) = (&ctx.hooks.watched, &row.kind) else { return drawn };
    match ctx.messages(s).get(*index) {
        Some(message) => (watched.row)(s, drawn, &message.id),
        None => drawn,
    }
}

/// `drawn` is the bubble of the person's message `id`.
pub(super) fn words<S>(ctx: &Ctx<S>, s: &S, id: &str, drawn: El) -> El {
    match &ctx.hooks.watched {
        Some(watched) => (watched.words)(s, drawn, id),
        None => drawn,
    }
}
