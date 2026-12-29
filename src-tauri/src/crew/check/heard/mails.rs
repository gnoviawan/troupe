//! What a mail or a message is made of: who sent it, and the lines at its top.

use serde_json::{Map, Value};

use super::{each_text, plain};
use crate::crew::check::known::Keys;
use crate::crew::check::words::addresses_in;
use crate::crew::check::{alike, Address, AddressKind, Source, SourcePlace};

/// The lines at the top of a mail.
const MAX_HEAD_LINES: usize = 60;
const MAX_NAME: usize = 40;
/// One of these beside a sender makes it a mail or a message.
const OF_A_MAIL: [&str; 9] = [
    "subject", "body", "snippet", "text", "html", "content", "message", "payload", "headers",
];

/// The mail that something stands in.
pub(super) struct Mail {
    pub(super) sender: Keys,
    pub(super) source: Source,
    /// The sender's own, when not everybody can have an address there.
    site: Option<String>,
}

impl Mail {
    pub(super) fn sent_by(sender: &Address) -> Self {
        let host = sender.key.rsplit_once('@').map_or("", |(_, host)| host);
        let site = alike::site(host);
        let sender = Keys::of(sender);
        Self {
            source: Source {
                place: SourcePlace::Mail,
                id: sender.number,
            },
            sender,
            site: Some(site).filter(|site| !alike::is_public_mail(site)),
        }
    }

    pub(super) fn is_of_sender(&self, address: &Address) -> bool {
        let host = match address.kind {
            AddressKind::Mail => address.key.rsplit_once('@').map(|(_, host)| host),
            AddressKind::Site => Some(address.key.as_str()),
            AddressKind::Phone | AddressKind::Account => None,
        };
        let site = host.map(alike::site);
        site.is_some() && site == self.site
    }
}

/// The first mail address in `text`.
pub(super) fn first_mail(text: &str) -> Option<Address> {
    let mut found = addresses_in(text).into_iter();
    found.find(|address| address.kind == AddressKind::Mail)
}

pub(super) fn is_mail(fields: &Map<String, Value>) -> bool {
    let is_part = |name: &String| OF_A_MAIL.contains(&plain(name).as_str());
    fields.keys().any(is_part)
}

pub(super) fn is_sender(name: &str) -> bool {
    matches!(plain(name).as_str(), "from" | "sender")
}

/// Who sent the mail that `fields` are of, when they say so.
pub(super) fn mail_of(fields: &Map<String, Value>) -> Option<Mail> {
    let own = fields.iter().filter(|(name, _)| is_sender(name));
    let own = own.map(|(_, value)| value);
    let heads = [
        Some(fields),
        fields.get("payload").and_then(Value::as_object),
    ];
    let heads = heads.into_iter().flatten();
    let heads = heads.filter_map(|fields| fields.get("headers")?.as_array());
    let in_heads = heads.flatten().filter_map(|line| {
        let name = line["name"].as_str()?;
        is_sender(name).then(|| &line["value"])
    });
    let sender = own.chain(in_heads).find_map(|value| {
        let mut sender = None;
        each_text(value, &mut |text| {
            if sender.is_none() {
                sender = first_mail(text);
            }
        });
        sender
    })?;
    Some(Mail::sent_by(&sender))
}

/// The lines at the top of `text`, by their [`plain`] names, when it is a mail:
/// each has a name, and one says who sent it.
pub(super) fn head_of(text: &str) -> Option<Vec<(String, String)>> {
    let (head, _) = split_head(text)?;
    let says_who = head.iter().any(|(name, _)| is_sender(name));
    let head = head.into_iter().map(|(name, value)| (plain(name), value));
    let head: Vec<(String, String)> = head.collect();
    (says_who && head.len() > 1).then_some(head)
}

/// The lines before the first empty one, by their names, and what follows
/// them. `None` when one of them has no name.
pub(in crate::crew::check) fn split_head(text: &str) -> Option<(Vec<(&str, String)>, &str)> {
    let mut head: Vec<(&str, String)> = Vec::new();
    let mut rest = text.trim_start();
    while !rest.is_empty() {
        let (line, after) = rest.split_once('\n').unwrap_or((rest, ""));
        rest = after;
        if line.trim().is_empty() {
            break;
        }
        // A long line goes on in the next.
        if line.starts_with([' ', '\t']) {
            let (_, value) = head.last_mut()?;
            value.push_str(line);
            continue;
        }
        let (name, value) = line.split_once(':')?;
        let is_in_name = |c: char| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '*');
        if head.len() >= MAX_HEAD_LINES || name.len() > MAX_NAME || !name.chars().all(is_in_name) {
            return None;
        }
        head.push((name, value.to_string()));
    }
    Some((head, rest))
}
