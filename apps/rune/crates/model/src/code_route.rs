//! The address of a group that is open in Code, `#/g/<id>`, and of its settings there,
//! `#/g/<id>/about`. [`chat_route`](crate::chat_route) has the ones of Code's chats and
//! [`crew_route`](crate::crew_route) the ones of the Crew workspace. Every other tab of Code is at
//! the root, `#/`: this device's panes bring it back after a reload.

use crate::chat_route::{Write, decode, encode, hash_path};
use crate::crew_route::same;

/// A group in Code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupAt {
    pub id: String,
    /// Its settings are open over the conversation.
    pub about: bool,
}

impl GroupAt {
    #[must_use]
    pub fn hash(&self) -> String {
        format!("#/g/{}{}", encode(&self.id), if self.about { "/about" } else { "" })
    }

    /// The group a hash names, or None when it is no address of a group in Code.
    #[must_use]
    pub fn of(hash: &str) -> Option<GroupAt> {
        let rest = hash_path(hash).strip_prefix("/g/")?;
        let (id, about) = match rest.trim_end_matches('/').split_once('/') {
            Some((id, "about")) => (id, true),
            Some(_) => return None,
            None => (rest.trim_end_matches('/'), false),
        };
        (!id.is_empty()).then(|| GroupAt { id: decode(id), about })
    }
}

/// How the address follows Code from what was in front at `from` to what is in front at `to`.
/// `last` is the address of the entry before this one, and `left` is true when the thing at `from`
/// was closed or left by its arrow. That adds no entry, and neither does closing a group's
/// settings: Back must not lead to what the user just closed.
#[must_use]
pub fn step(from: &str, to: &str, last: Option<&str>, left: bool) -> Write {
    let closed = match (GroupAt::of(from), GroupAt::of(to)) {
        (Some(from), Some(to)) => from.id == to.id && from.about && !to.about,
        _ => false,
    };
    if !left && !closed {
        return Write::Push(to.to_owned());
    }
    if last.is_some_and(|last| same(last, to)) { Write::Back(to.to_owned()) } else { Write::Replace(to.to_owned()) }
}

#[cfg(test)]
#[path = "code_route_tests.rs"]
mod tests;
