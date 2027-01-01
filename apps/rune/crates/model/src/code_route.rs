//! The address of what Code shows of Crew. A group is at `#/g/<id>` and its settings at
//! `#/g/<id>/about`; Crew's own page is at `#/t`, and the ones it leads to under it.
//! [`chat_route`](crate::chat_route) has the ones of Code's chats and
//! [`crew_route`](crate::crew_route) the ones of the Crew workspace. Every other tab of Code is at
//! the root, `#/`: this device's panes bring it back after a reload.

use crate::chat_route::{Write, decode, encode, hash_path};
use crate::crew_route::same;
use crate::workspace::CrewTab;

/// Something of Crew that Code shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CrewAt {
    Group {
        id: String,
        /// Its settings are open over the conversation.
        about: bool,
    },
    Page(CrewTab),
}

impl CrewAt {
    #[must_use]
    pub fn hash(&self) -> String {
        match self {
            Self::Group { id, about } => format!("#/g/{}{}", encode(id), if *about { "/about" } else { "" }),
            Self::Page(CrewTab::Home) => "#/t".to_owned(),
            Self::Page(CrewTab::Activity) => "#/t/activity".to_owned(),
            Self::Page(CrewTab::Hire) => "#/t/hire".to_owned(),
            Self::Page(CrewTab::About { member }) => format!("#/t/m/{}", encode(member)),
        }
    }

    /// What a hash names, or None when it is no address of Crew in Code.
    #[must_use]
    pub fn of(hash: &str) -> Option<Self> {
        let path = hash_path(hash).strip_prefix('/')?;
        let parts: Vec<&str> = path.trim_end_matches('/').split('/').collect();
        Some(match parts[..] {
            ["g", id] if !id.is_empty() => Self::Group { id: decode(id), about: false },
            ["g", id, "about"] if !id.is_empty() => Self::Group { id: decode(id), about: true },
            ["t"] => Self::Page(CrewTab::Home),
            ["t", "activity"] => Self::Page(CrewTab::Activity),
            ["t", "hire"] => Self::Page(CrewTab::Hire),
            ["t", "m", id] if !id.is_empty() => Self::Page(CrewTab::About { member: decode(id) }),
            _ => return None,
        })
    }
}

/// How the address follows Code from what was in front at `from` to what is in front at `to`.
/// `last` is the address of the entry before this one, and `left` is true when the thing at `from`
/// was closed or left by its arrow. That adds no entry, and neither does closing a group's
/// settings: Back must not lead to what the user just closed.
#[must_use]
pub fn step(from: &str, to: &str, last: Option<&str>, left: bool) -> Write {
    let closed = match (CrewAt::of(from), CrewAt::of(to)) {
        (Some(CrewAt::Group { id, about: true }), Some(CrewAt::Group { id: to, about: false })) => id == to,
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
