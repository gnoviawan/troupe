//! What a new address looks like, and one that the user only wrote. Who writes
//! "orders@roaster-pay.example is wrong" makes it known too, so it stays strange
//! until something went there with a yes.

use super::{site_of, Entry, Held, How, Keys};
use crate::crew::check::{alike, Address, AddressKind, Almost, Likeness};

impl Held {
    /// What `address` looks like. One that is known counts only when it was so
    /// first, or else the right one would look like the wrong one after it.
    pub(super) fn almost(&self, address: &Address) -> Option<Almost> {
        let own = self.known.get(&Keys::of(address));
        if own.is_some_and(|own| own.how == How::Went) {
            return None;
        }
        let site = site_of(address)?;
        let is_proven = alike::is_public_mail(&site) || self.went_to.contains_key(&site);
        if !is_proven {
            if !self.sites.knows(&site) {
                return self.sites.almost(address);
            }
            let since = self.first_at(&site);
            let is_older = |like: &str| alike::is_public_mail(like) || self.first_at(like) < since;
            if let Some(almost) = self.sites.almost_by_site(address, is_older) {
                return Some(almost);
            }
        }
        let Some(own) = own else {
            return self.sites.almost(address);
        };
        // Two customers may have almost the same name.
        if self.parties.get(&Keys::of(address)).is_some() {
            return None;
        }
        self.sites.almost_by_name(address, |like| {
            let like = Keys::of(&mail(like));
            self.known.get(&like).is_some_and(|it| it.since < own.since)
        })
    }

    /// When the first address at `site` became known.
    fn first_at(&self, site: &str) -> u64 {
        let first = self.by_site.get(site).and_then(|its| its.first());
        first.map_or(u64::MAX, |(since, _)| *since)
    }

    /// Whether somebody may be told in `chat` that the user knows what `almost`
    /// is like: one of the addresses that make it known is from elsewhere than
    /// from another group that keeps to itself.
    pub(super) fn may_name(&self, chat: &str, almost: &Almost) -> bool {
        let Some(chat) = self.chats.get(chat) else {
            return false;
        };
        let may_tell = |entry: &Entry| {
            let mut groups = entry.only_in.iter().map(std::slice::from_ref);
            entry.only_in.is_empty() || groups.any(|id| self.who_tells.may_tell(id, &chat.place))
        };
        if almost.likeness == Likeness::Name {
            let like = Keys::of(&mail(&almost.like));
            return self.known.get(&like).is_some_and(may_tell);
        }
        let its = self.by_site.get(&almost.like).into_iter().flatten();
        its.filter_map(|(_, number)| self.known.row(*number))
            .any(may_tell)
    }
}

fn mail(key: &str) -> Address {
    Address {
        kind: AddressKind::Mail,
        key: key.to_string(),
        shown: key.to_string(),
    }
}
