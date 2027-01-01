//! The addresses of the Crew workspace, `#/crew/…`: a page's address survives a reload, can be
//! sent to another device, and moves with the browser's Back and Forward. [`chat_route`] has the
//! ones of Code's chats, and [`code_route`](crate::code_route) the ones of its groups.

use crate::chat_route::{Write, decode, encode, hash_path};

/// A page of Crew that has an address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    Today,
    /// Everybody on the crew and the groups: a page on a phone, the rail on a computer.
    People,
    Schedule,
    Activity,
    /// What the crew did without asking.
    Done,
    Hire,
    /// The chat of a routine, which is no teammate's own.
    Chat(String),
    Member {
        id: String,
        about: bool,
    },
    Group {
        id: String,
        about: bool,
    },
    /// The list of the Settings pages, on a phone.
    Settings,
    Approvals,
    Apps,
    Initiative,
    /// The projects the whole crew knows.
    Projects,
    YourPhone,
}

/// The words after `#/crew/` of every page that has no id in its address.
static PAGES: [(&str, Place); 12] = [
    ("", Place::Today),
    ("people", Place::People),
    ("schedule", Place::Schedule),
    ("activity", Place::Activity),
    ("done", Place::Done),
    ("hire", Place::Hire),
    ("settings", Place::Settings),
    ("settings/approvals", Place::Approvals),
    ("settings/apps", Place::Apps),
    ("settings/initiative", Place::Initiative),
    ("settings/projects", Place::Projects),
    ("settings/your-phone", Place::YourPhone),
];

impl Place {
    /// The address of this page.
    #[must_use]
    pub fn hash(&self) -> String {
        let about = |on: &bool| if *on { "/about" } else { "" };
        match self {
            Place::Chat(id) => format!("#/crew/chat/{}", encode(id)),
            Place::Member { id, about: on } => format!("#/crew/m/{}{}", encode(id), about(on)),
            Place::Group { id, about: on } => format!("#/crew/g/{}{}", encode(id), about(on)),
            page => {
                let path = PAGES.iter().find(|(_, place)| place == page).map_or("", |(path, _)| *path);
                if path.is_empty() { "#/crew".to_owned() } else { format!("#/crew/{path}") }
            }
        }
    }

    /// The page a hash names, or None when it is no address of Crew. An unknown address under
    /// `#/crew/`, from a newer build, is Today.
    #[must_use]
    pub fn of(hash: &str) -> Option<Place> {
        let rest = hash_path(hash).strip_prefix("/crew")?;
        if !rest.is_empty() && !rest.starts_with('/') {
            return None;
        }
        let rest = rest.trim_matches('/');
        if let Some((_, place)) = PAGES.iter().find(|(path, _)| *path == rest) {
            return Some(place.clone());
        }
        let parts: Vec<&str> = rest.split('/').collect();
        Some(match parts[..] {
            ["chat", id] => Place::Chat(decode(id)),
            ["m", id] => Place::Member { id: decode(id), about: false },
            ["m", id, "about"] => Place::Member { id: decode(id), about: true },
            ["g", id] => Place::Group { id: decode(id), about: false },
            ["g", id, "about"] => Place::Group { id: decode(id), about: true },
            _ => Place::Today,
        })
    }

    /// The page this one belongs to: where its back arrow goes when the app was opened on it.
    /// The three pages of a phone's tab bar belong to none.
    #[must_use]
    pub fn parent(&self) -> Option<Place> {
        match self {
            Place::Today | Place::People | Place::Schedule => None,
            Place::Activity | Place::Done | Place::Hire | Place::Chat(_) | Place::Settings => Some(Place::Today),
            Place::Member { id, about: true } => Some(Place::Member { id: id.clone(), about: false }),
            Place::Group { id, about: true } => Some(Place::Group { id: id.clone(), about: false }),
            Place::Member { .. } | Place::Group { .. } => Some(Place::People),
            Place::Approvals | Place::Apps | Place::Initiative | Place::Projects | Place::YourPhone => Some(Place::Settings),
        }
    }
}

/// How the address follows the app from the page at `from` to the one at `to`. `behind` has the
/// addresses of the entries before this one, newest last, and `up` is true after a press on a
/// page's back arrow.
///
/// Going up to the page a page belongs to, when that page is the entry before, is the browser's
/// own Back: a new entry there would make Back lead down again. A back arrow goes back to the entry
/// of the page it opens, over the ones the user looked at since. It never adds an entry,
/// and neither does leaving the hire form, which Back must not open empty.
#[must_use]
pub fn step(from: &str, to: &str, behind: &[String], up: bool) -> Write {
    let here = Place::of(from);
    let parent = here.as_ref().and_then(Place::parent).is_some_and(|parent| parent.hash() == to);
    let last = behind.last().is_some_and(|last| same(last, to));
    if parent && last || up && behind.iter().any(|entry| same(entry, to)) {
        return Write::Back(to.to_owned());
    }
    if here == Some(Place::Hire) || up && here.is_some() && Place::of(to).is_some() {
        return Write::Replace(to.to_owned());
    }
    Write::Push(to.to_owned())
}

/// Whether two addresses are one. The workspace root is `#/` and no hash at all.
#[must_use]
pub fn same(a: &str, b: &str) -> bool {
    let root = |hash: &str| if hash.is_empty() { "#/".to_owned() } else { hash.to_owned() };
    root(a) == root(b)
}

#[cfg(test)]
#[path = "crew_route_tests.rs"]
mod tests;
