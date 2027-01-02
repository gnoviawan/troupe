//! "Edit from here" on a user message: a fork of the chat that ends before it.

use std::any::Any;
use std::cell::RefCell;
use std::fmt;
use std::rc::Rc;

use model::acp::fork::ForkPoints;
use model::acp::types::ChatMessage;
use rune::El;

use super::{Ctx, Reader};
use crate::{IconActionButton, IconActionSize};

pub const EDIT_FROM_HERE: &str = "Edit from here";
pub const FORK_CHAT: &str = "Fork chat";
/// The glyph of both.
pub static FORK_ICON: &rune::Icon = &theme::icons::GIT_BRANCH;

/// What the app offers for one chat.
pub struct ForkOffer<S> {
    pub points: ForkPoints,
    /// A fork is being made.
    pub busy: bool,
    /// Forks the session before the message.
    pub start: fn(&mut S, &str, &str),
}

/// The offers of the chats drawn last, kept on the [`Reader`].
#[derive(Clone, Default)]
pub(super) struct Offers(Rc<RefCell<std::collections::BTreeMap<String, Rc<dyn Any>>>>);

impl fmt::Debug for Offers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.0.borrow().keys()).finish()
    }
}

impl PartialEq for Offers {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Reader {
    /// What the transcript of `session` offers from its next build on. The view says it
    /// before it builds the transcript.
    pub fn offer_fork<S: 'static>(&self, session: &str, offer: Option<ForkOffer<S>>) {
        let mut offers = self.forks.0.borrow_mut();
        match offer {
            Some(offer) => {
                offers.insert(session.to_owned(), Rc::new(offer));
            }
            None => {
                offers.remove(session);
            }
        }
    }
}

fn offer<S: 'static>(ctx: &Ctx<S>, s: &S) -> Option<Rc<ForkOffer<S>>> {
    let offer = (ctx.lenses.reader)(s).forks.0.borrow().get(&ctx.session)?.clone();
    offer.downcast().ok()
}

/// Whether the message offers the action, and if so whether a fork is being made.
pub(super) fn offered<S: 'static>(ctx: &Ctx<S>, s: &S, index: usize, message: &ChatMessage) -> Option<bool> {
    // The phone has it in the message's sheet.
    if ctx.phone {
        return None;
    }
    let offer = offer(ctx, s)?;
    offer.points.offers(index, message).then_some(offer.busy)
}

pub(super) fn button<S: 'static>(ctx: &Ctx<S>, s: &S, id: &str, busy: bool) -> Option<El> {
    let start = offer(ctx, s)?.start;
    let button = IconActionButton::new(FORK_ICON, EDIT_FROM_HERE).size(IconActionSize::Sm).disabled(busy).build(ctx.t);
    let button = button.key(format!("message-fork-{id}"));
    if busy {
        return Some(button);
    }
    let (session, id) = (ctx.session.clone(), id.to_owned());
    Some(
        button
            .help("Edit from here in a new chat")
            .on_press(move |s: &mut S| start(s, &session, &id)),
    )
}

#[cfg(test)]
#[path = "fork_tests.rs"]
mod tests;
