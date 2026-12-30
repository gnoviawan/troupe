//! What a member is asked to look at again. It names what to look at and
//! nothing of what the host knows: not which address one resembles, not which
//! rule spoke, and not that there is a check.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Address, AddressKind, By, Figure, FindingAbout, Parts, Slip, Strange};
use crate::crew::secrets::contains_secret;

/// How the talk shows the turn that asks for it.
pub(in crate::crew) const OPENS: &str = "Check this first: ";
/// As many are named. The others are counted.
const MAX_THINGS: usize = 8;

/// Only `kinds` goes into a file.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(in crate::crew) struct Again {
    /// "the address and the amount"
    kinds: String,
    /// Empty after a restart.
    #[serde(skip)]
    things: Vec<Thing>,
    /// The same thing has the same one.
    #[serde(skip)]
    ids: Vec<u64>,
}

#[derive(Clone, PartialEq, Eq)]
struct Thing {
    /// "the amount Rp 2.040.000"
    name: String,
    /// The amount of the user's message that it does not fit.
    than: Option<Figure>,
}

impl Thing {
    /// `user` is how the sentence calls them.
    fn told(&self, user: &str) -> String {
        let Some(Figure { shown, by }) = &self.than else {
            return self.name.clone();
        };
        match by {
            By::Message => {
                let whose = if user == "I" { "my" } else { "the user's" };
                format!("{} ({whose} message said {shown})", self.name)
            }
            By::User | By::Member => format!("{} ({user} wrote {shown})", self.name),
        }
    }
}

/// Never an address or an amount.
impl std::fmt::Debug for Again {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "[look again at {}]", self.kinds)
    }
}

impl Again {
    /// `request` is of [`request_of`].
    pub(super) fn of<'a>(strange: impl Iterator<Item = &'a Strange>, request: u64) -> Self {
        let (mut kinds, mut things, mut ids) = (Vec::new(), Vec::<Thing>::new(), Vec::new());
        for one in strange {
            let (kind, thing) = named(one);
            if !kinds.contains(&kind) {
                kinds.push(kind);
            }
            let same = things.iter_mut().find(|other| other.name == thing.name);
            match same {
                // One thing, whatever is wrong with it.
                Some(same) => same.than = same.than.take().or(thing.than),
                None => things.push(thing),
            }
            ids.push(id_of(one, request));
        }
        Self {
            kinds: list(kinds.into_iter().map(String::from).collect()),
            things,
            ids,
        }
    }

    pub(in crate::crew) fn is_empty(&self) -> bool {
        self.kinds.is_empty()
    }

    pub(super) fn count(&self) -> usize {
        self.things.len()
    }

    pub(in crate::crew) fn ids(&self) -> &[u64] {
        &self.ids
    }

    /// "the address orders@roaster-pay.example and the amount Rp 2.040.000",
    /// for a sentence that calls the user `user`.
    fn what(&self, user: &str) -> String {
        if self.things.is_empty() {
            return self.kinds.clone();
        }
        list(self.things.iter().map(|thing| thing.told(user)).collect())
    }

    /// The turn that asks for it.
    pub(in crate::crew) fn prompt(&self) -> String {
        format!(
            "The user has not allowed this yet. Check this first: {}. Look where each one comes \
             from, in the message, mail, page or file itself, and compare it letter by letter. If \
             it was wrong, ask again with the right one. If it was right, tell the user in one \
             sentence where it stands. Do not send it in another way.",
            self.what("the user")
        )
    }

    /// What the talk shows as that turn, as words of the user.
    pub(in crate::crew) fn shown(&self) -> String {
        format!("{OPENS}{}.", self.what("I"))
    }
}

/// The same for requests with which the same ones get something. Without one it
/// is that of the call as it is.
pub(super) fn request_of(parts: &Parts, arguments: &Value) -> u64 {
    let who = parts.to.iter().chain(&parts.accounts);
    let mut who: Vec<&str> = who.map(|one| one.key.as_str()).collect();
    who.sort_unstable();
    let mut hasher = DefaultHasher::new();
    if who.is_empty() {
        arguments.to_string().hash(&mut hasher);
    } else {
        who.hash(&mut hasher);
    }
    hasher.finish()
}

/// The same for the same thing, as long as the host runs. An amount has no name,
/// so the same sum in another `request` is another one.
pub(super) fn id_of(strange: &Strange, request: u64) -> u64 {
    let mut hasher = DefaultHasher::new();
    match strange {
        Strange::Alike { address, .. }
        | Strange::Elsewhere { address, .. }
        | Strange::Account { address, .. }
        | Strange::New { address, .. }
        | Strange::Short { address }
        | Strange::Link {
            goes_to: address, ..
        } => (address.kind, &address.key).hash(&mut hasher),
        Strange::Amount(slip) => {
            let than = user_sent(slip).map(|than| &than.shown);
            (&slip.shown, than, request).hash(&mut hasher);
        }
    }
    hasher.finish()
}

/// The kind of it, and that with its value. The value is left out when it may
/// be a secret.
fn named(strange: &Strange) -> (&'static str, Thing) {
    let (kind, shown) = match strange {
        Strange::Alike { address, about, .. } | Strange::New { address, about, .. } => {
            (kind_of(address, *about), &address.shown)
        }
        Strange::Elsewhere { address, .. } | Strange::Account { address, .. } => {
            (kind_of(address, FindingAbout::To), &address.shown)
        }
        Strange::Link { goes_to, .. } => ("the link to", &goes_to.shown),
        Strange::Short { address } => ("the link", &address.shown),
        Strange::Amount(slip) => ("the amount", &slip.shown),
    };
    let without = kind.strip_suffix(" to").unwrap_or(kind);
    if contains_secret(shown) {
        let name = without.to_string();
        return (without, Thing { name, than: None });
    }
    let name = format!("{kind} {shown}");
    let than = match strange {
        Strange::Amount(slip) => user_sent(slip).filter(|than| !contains_secret(&than.shown)),
        _ => None,
    };
    let than = than.cloned();
    (without, Thing { name, than })
}

fn kind_of(address: &Address, about: FindingAbout) -> &'static str {
    match address.kind {
        AddressKind::Phone => "the phone number",
        AddressKind::Account => "the account number",
        AddressKind::Site if about == FindingAbout::Words => "the link to",
        AddressKind::Site | AddressKind::Mail => "the address",
    }
}

/// The amount in the user's message that this one does not fit: they or an AI
/// wrote it.
fn user_sent(slip: &Slip) -> Option<&Figure> {
    slip.kind.than().filter(|than| than.by != By::Member)
}

/// "a, b and c", and after the eighth "and 4 more".
fn list(mut things: Vec<String>) -> String {
    if things.len() > MAX_THINGS {
        let more = things.len() - MAX_THINGS;
        things.truncate(MAX_THINGS);
        things.push(format!("{more} more"));
    }
    let Some(last) = things.pop() else {
        return String::new();
    };
    if things.is_empty() {
        last
    } else {
        format!("{} and {last}", things.join(", "))
    }
}

#[cfg(test)]
#[path = "again_tests.rs"]
mod tests;
