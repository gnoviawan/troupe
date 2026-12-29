//! One address as somebody wrote it, in the form in which it is compared.

use crate::crew::addresses::{addresses, is_unseen};
use crate::crew::check::{alike, Address, AddressKind, Link};

/// What stands behind the "@" of a chat with one phone number.
const PHONE_HOSTS: [&str; 2] = ["s.whatsapp.net", "c.us"];
/// What stands behind the "@" of the id of a group, a channel or a room.
const ID_HOSTS: [&str; 8] = [
    "broadcast",
    "g.us",
    "group.calendar.google.com",
    "lid",
    "newsletter",
    "resource.calendar.google.com",
    "thread.tacv2",
    "thread.v2",
];
/// Endings of files of code and names of tools, "app.tsx" and "node.js", next
/// to those that `addresses` leaves out.
const CODE_ENDINGS: [&str; 20] = [
    "cfg", "conf", "cpp", "css", "env", "ini", "js", "jsx", "kt", "lock", "log", "py", "rb", "rs",
    "sh", "sql", "toml", "ts", "tsx", "yml",
];

/// What stands in one word.
pub(super) enum Place {
    /// A mail address or the number of a chat.
    Person(Address),
    Link {
        link: Link,
        /// The site of `link.goes_to`, also when that is a phone.
        site: String,
        /// The whole address as it was written, without what begins it.
        whole: String,
    },
}

/// `text` without signs nobody sees, and with one sort of space.
pub(super) fn clean(text: &str) -> String {
    let same_space = |c: char| {
        if c.is_whitespace() && c != '\n' {
            ' '
        } else {
            c
        }
    };
    let seen = text.chars().filter(|c| !is_unseen(*c));
    seen.map(same_space).collect()
}

/// Where `text` can be cut to have at most `most` bytes.
pub(super) fn cut(text: &str, most: usize) -> usize {
    let mut at = most.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

pub(super) fn digits(text: &str) -> String {
    text.chars().filter(char::is_ascii_digit).collect()
}

/// The people and links in `word`, in their order. The caller cleaned it, and
/// it is short: each place is looked up in it.
pub(super) fn places(word: &str) -> Vec<Place> {
    let lower = word.to_lowercase();
    // `addresses` writes everything small and leaves out "www.".
    let written = |found: &str| {
        let at = lower.find(found).filter(|_| lower.len() == word.len());
        let same = at.and_then(|at| word.get(at..at + found.len()));
        same.unwrap_or(found).to_string()
    };
    let has_scheme = lower.contains("://");
    let mut found: Vec<String> = addresses(word)
        .into_iter()
        .filter(|found| !found.chars().all(char::is_numeric))
        .collect();
    found.sort_by_key(|found| lower.find(found.as_str()));
    let place = |found: &String| {
        let authority = found.split(['/', '?', '#']).next().unwrap_or(found);
        if authority.contains('@') && !has_scheme {
            let key = authority.split(':').next().unwrap_or(authority);
            return person(key, &written(key)).map(Place::Person);
        }
        let is_bare = authority == found && !has_scheme && !lower.contains("www.");
        if is_bare && !reads_as_site(&written(found)) {
            return None;
        }
        Some(link(found, authority, written))
    };
    found.iter().filter_map(place).collect()
}

/// Whether `name` with a dot in it is meant as a site. "Thanks.See you" is not,
/// and neither are "1.2.3.4" and "main.rs".
fn reads_as_site(name: &str) -> bool {
    let ending = name.rsplit('.').next().unwrap_or(name);
    let begins_sentence =
        ending.starts_with(char::is_uppercase) && ending.contains(char::is_lowercase);
    let is_number = ending.chars().all(char::is_numeric);
    let is_code = CODE_ENDINGS.contains(&ending.to_lowercase().as_str());
    !(begins_sentence || is_number || is_code)
}

/// `key` is a mail address or the id of a chat. Nobody for the id of a group.
fn person(key: &str, shown: &str) -> Option<Address> {
    let (who, host) = key.rsplit_once('@')?;
    if PHONE_HOSTS.contains(&host) {
        return phone(who);
    }
    if ID_HOSTS.contains(&host) {
        return None;
    }
    let (who, host) = shown.rsplit_once('@')?;
    Some(Address {
        kind: AddressKind::Mail,
        key: key.to_string(),
        shown: format!("{who}@{}", alike::shown_host(host)),
    })
}

/// `found` is a whole web address, and `authority` its part before the path.
fn link(found: &str, authority: &str, written: impl Fn(&str) -> String) -> Place {
    // "https://shop.example@evil.example" goes to evil.example.
    let (front, name) = match authority.rsplit_once('@') {
        Some((front, name)) => (front, name),
        None => ("", authority),
    };
    let host = name.split(':').next().unwrap_or(name);
    let host = host.strip_prefix("www.").unwrap_or(host);
    let site = alike::site(host);
    let number = chat_number(host, found);
    let has_path = found.len() > authority.len() + 1;
    let is_short = number.is_none() && has_path && alike::is_short_link(&site);
    let goes_to = number.unwrap_or_else(|| Address {
        kind: AddressKind::Site,
        key: if is_short { found } else { host }.to_string(),
        shown: if is_short {
            written(found)
        } else {
            alike::shown_host(&written(host))
        },
    });
    let front = front.split(':').next().unwrap_or(front);
    let says = front.contains('.') && alike::site(front) != site;
    Place::Link {
        link: Link {
            goes_to,
            is_short,
            says: says.then(|| written(front)),
        },
        site,
        whole: written(found),
    }
}

/// The phone number that a link opens a chat with.
fn chat_number(host: &str, found: &str) -> Option<Address> {
    let number = match host {
        "wa.me" => found.split_once('/')?.1,
        // "send" is the host of "whatsapp://send?phone=".
        "api.whatsapp.com" | "web.whatsapp.com" | "send" => found.split_once("phone=")?.1,
        _ => return None,
    };
    let number = number.trim_start_matches("%2b");
    let ends = |c: char| !(c.is_ascii_digit() || matches!(c, '+' | '-'));
    phone(number.split(ends).next()?)
}

/// `text` when it is a phone number and nothing else, also behind "tel:".
pub(super) fn phone(text: &str) -> Option<Address> {
    let is_kind = |kind: &str| kind.chars().all(char::is_alphabetic);
    let shown = match text.split_once(':') {
        Some((kind, number)) if is_kind(kind.trim()) => number.trim(),
        _ => text.trim(),
    };
    let is_sign =
        |c: char| c.is_ascii_digit() || matches!(c, ' ' | '+' | '-' | '.' | '(' | ')' | '/');
    let digits = digits(shown);
    let key = digits.trim_start_matches('0');
    let is_phone = shown.chars().all(is_sign) && (8..=15).contains(&key.len()) && !is_date(shown);
    is_phone.then(|| Address {
        kind: AddressKind::Phone,
        key: key.to_string(),
        shown: shown.to_string(),
    })
}

/// "2026-12-29" and "29/12/2026".
pub(super) fn is_date(text: &str) -> bool {
    fn is_year(group: &str) -> bool {
        group.len() == 4 && (group.starts_with("19") || group.starts_with("20"))
    }
    fn is_day(group: &str) -> bool {
        (1..=2).contains(&group.len())
    }
    let groups: Vec<&str> = text.split(['-', '/', '.', ' ']).collect();
    match groups.as_slice() {
        [first, middle, last] => {
            is_day(middle) && (is_year(first) && is_day(last) || is_day(first) && is_year(last))
        }
        _ => false,
    }
}

/// `text` when it is a bank account and nothing else.
pub(super) fn account(text: &str) -> Option<Address> {
    let shown = text.trim();
    let is_gap = |c: &char| matches!(c, ' ' | '-' | '.' | '/');
    let key: String = shown.chars().filter(|c| !is_gap(c)).collect();
    let key = key.to_uppercase();
    let is_number = (6..=20).contains(&key.len()) && key.bytes().all(|b| b.is_ascii_digit());
    (is_number || looks_like_iban(&key)).then(|| Address {
        kind: AddressKind::Account,
        key,
        shown: shown.to_string(),
    })
}

fn looks_like_iban(key: &str) -> bool {
    let bytes = key.as_bytes();
    (15..=34).contains(&bytes.len())
        && bytes.iter().all(u8::is_ascii_alphanumeric)
        && bytes[..2].iter().all(u8::is_ascii_uppercase)
        && bytes[2..4].iter().all(u8::is_ascii_digit)
}

/// How long the IBAN is with which `text` begins. Its two check digits have to
/// fit, so it needs no word for an account before it.
pub(super) fn iban_length(text: &str) -> Option<usize> {
    let (mut key, mut group, mut end) = (String::new(), 0, 0);
    for (at, byte) in text.bytes().enumerate() {
        match byte {
            b'0'..=b'9' | b'A'..=b'Z' if key.len() < 34 => {
                key.push(char::from(byte));
                (group, end) = (group + 1, at + 1);
            }
            b' ' if group == 4 && !is_iban(&key) => group = 0,
            _ => break,
        }
    }
    is_iban(&key).then_some(end)
}

/// The number that an IBAN stands for leaves 1 when divided by 97, read with
/// its first four signs at the end and A as 10, B as 11 and so on.
fn is_iban(key: &str) -> bool {
    let signs = key.bytes().skip(4).chain(key.bytes().take(4));
    let rest = signs.fold(0, |rest, sign| match sign {
        b'0'..=b'9' => (rest * 10 + u32::from(sign - b'0')) % 97,
        _ => (rest * 100 + u32::from(sign.saturating_sub(b'A')) + 10) % 97,
    });
    looks_like_iban(key) && rest == 1
}
