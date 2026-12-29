//! One address as somebody wrote it, in the form in which it is compared.

use std::ops::Range;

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
/// Endings of files that sites have too, next to those that `addresses` leaves
/// out: "main.rs" and "menu.zip".
const FILE_ENDINGS: [&str; 5] = ["mov", "py", "rs", "sh", "zip"];
/// Endings that no site has. Tests are written with them.
const TEST_ENDINGS: [&str; 2] = [".example", ".test"];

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
    let mut places = Vec::new();
    for found in &found {
        let authority = found.split(['/', '?', '#']).next().unwrap_or(found);
        let is_mail = authority.contains('@') && !has_scheme;
        if is_mail {
            let key = authority.split(':').next().unwrap_or(authority);
            places.extend(person(key, &written(key)).map(Place::Person));
        }
        let is_marked = has_scheme || lower.contains("www.");
        // "@kopi.arunika" is somebody's name in an app.
        let is_name = || {
            lower
                .match_indices(found)
                .all(|(at, _)| lower[..at].ends_with('@'))
        };
        if !is_mail && (is_marked || (reads_as_site(&written(found)) && !is_name())) {
            places.push(link(found, authority, written));
            continue;
        }
        // Something may stand behind the first: "no.rek/shop.example" and
        // "mailto:sari@shop.example?cc=budi@shop.example".
        let whole = written(found);
        let rest = whole.split(['/', '?', '#']).skip(1);
        places.extend(rest.flat_map(self::places));
    }
    places
}

/// Whether `found` is meant as a site, although nothing marks it as a link.
/// Its ending is a real one: "no.rek" and "dll.terima" are words. So are
/// "Thanks.So" and "main.rs", and "1.2.3.4" is a number.
fn reads_as_site(found: &str) -> bool {
    let name = found.split(['/', '?', '#', ':']).next().unwrap_or(found);
    let ending = name.rsplit('.').next().unwrap_or(name);
    if ending.chars().all(char::is_numeric) {
        return name.len() < found.len();
    }
    let begins_sentence =
        ending.starts_with(char::is_uppercase) && ending.contains(char::is_lowercase);
    let is_file = FILE_ENDINGS.contains(&ending.to_lowercase().as_str());
    if (begins_sentence || is_file) && !found.contains(['/', '?']) {
        return false;
    }
    let name = name.to_lowercase();
    let is_real = psl::suffix(name.as_bytes()).is_some_and(|ending| ending.is_known());
    is_real || TEST_ENDINGS.iter().any(|ending| name.ends_with(ending))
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

/// What stands in `word` of a field for who gets it.
pub(super) fn places_of_to(word: &str) -> Vec<Place> {
    let mut places = places(word);
    let has_link = places
        .iter()
        .any(|place| matches!(place, Place::Link { .. }));
    // "shop.example/sari@evil.example" has a whole mail address in it.
    if has_link && !word.contains("://") {
        let rest = word.split(['/', '?', '#']).skip(1);
        places.extend(rest.flat_map(self::places));
    }
    let whole = |place: Place| match place {
        Place::Person(person) => Place::Person(with_front(word, person)),
        link => link,
    };
    places.into_iter().map(whole).collect()
}

/// `person` with all that stands before them in `word`: "x=sari@shop.example"
/// is somebody else than "sari@shop.example". In words "to=sari@…" is not.
fn with_front(word: &str, person: Address) -> Address {
    let lower = word.to_lowercase();
    let at = lower.find(&person.key).filter(|_| {
        // `to_lowercase` may move what comes after.
        person.kind == AddressKind::Mail && lower.len() == word.len()
    });
    let front = at.and_then(|at| word.get(..at)).unwrap_or_default();
    let is_in_name = |c: char| c.is_alphanumeric() || "!#$%&'’*+-/=?^_`{|}~.".contains(c);
    let before = front.trim_end_matches(is_in_name);
    let is_quote = |c: char| !c.is_alphanumeric() && !matches!(c, '-' | '_');
    let front = front[before.len()..].trim_start_matches(is_quote);
    // "sari@shop.example|budi@shop.example" are two.
    if front.is_empty() || before.ends_with('@') {
        return person;
    }
    Address {
        key: format!("{}{}", front.to_lowercase(), person.key),
        shown: format!("{front}{}", person.shown),
        ..person
    }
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

fn is_in_phone(c: char) -> bool {
    c.is_ascii_digit() || matches!(c, ' ' | '+' | '-' | '.' | '(' | ')' | '/')
}

/// `text` when it is a phone number and nothing else.
pub(super) fn phone(text: &str) -> Option<Address> {
    let shown = text.trim();
    let digits = digits(shown);
    let key = digits.trim_start_matches('0');
    let is_phone =
        shown.chars().all(is_in_phone) && (8..=15).contains(&key.len()) && !is_date(shown);
    is_phone.then(|| Address {
        kind: AddressKind::Phone,
        key: key.to_string(),
        shown: shown.to_string(),
    })
}

/// Whether a number is written as a phone number, whatever stands around it.
pub(super) fn is_clear_phone(has_plus: bool, digits: &str) -> bool {
    has_plus || (digits.len() >= 9 && ["0", "62"].iter().any(|p| digits.starts_with(*p)))
}

/// Whether a number is one of a phone and not of an account: "0812 1111 2222",
/// "62812…" or one with a country before it.
pub(super) fn is_mobile(shown: &str) -> bool {
    let digits = digits(shown);
    let begins = ["08", "628"].iter().any(|begin| digits.starts_with(begin));
    shown.starts_with('+') || (begins && digits.len() <= 14)
}

/// Which numbers in a field for who gets it are phone numbers.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Numbers {
    All,
    /// A bare one is the id of a chat or a user.
    NoIds,
    /// The field holds a whole text.
    Clear,
}

/// The phone numbers in a field for who gets it, also with a name beside them:
/// "Budi 0878 5555 1212".
pub(super) fn phones(text: &str, numbers: Numbers) -> Vec<Address> {
    let is_letter = |c: Option<char>| c.is_some_and(char::is_alphabetic);
    let is_joint = |c: char| c.is_ascii_digit() || c == '-';
    let mut found = Vec::new();
    let mut before = None;
    for piece in text.split_inclusive(|c: char| !is_in_phone(c)) {
        let run = piece.trim_end_matches(|c: char| !is_in_phone(c));
        let after = piece[run.len()..].chars().next();
        // As in "U1234567890" and "a716-446655440000", which are ids.
        let is_glued = (is_letter(before) && run.starts_with(is_joint))
            || (is_letter(after) && run.ends_with(is_joint));
        before = after;
        let is_id = numbers == Numbers::NoIds && !run.trim().contains([' ', '+']);
        let needs_clear = is_glued || numbers == Numbers::Clear;
        if is_id || (needs_clear && !is_clear_phone(run.contains('+'), &digits(run))) {
            continue;
        }
        // "2026-12-29 10:00"
        let run = match run.trim_start().split_once(' ') {
            Some((date, rest)) if is_date(date) => rest,
            _ => run,
        };
        let several = if digits(run).len() > 15 {
            one_by_one(run)
        } else {
            vec![run.to_string()]
        };
        for one in several {
            let one = one.trim_matches(|c: char| !c.is_ascii_digit() && c != '+');
            if is_short_date(one) {
                continue;
            }
            // "(021) 5555 1234"
            let is_open = one.contains(')') && !one.contains('(');
            found.extend(phone(&format!("{}{one}", if is_open { "(" } else { "" })));
        }
    }
    found
}

/// "20261229", as a report has it in its field "to".
fn is_short_date(text: &str) -> bool {
    let part = |range: Range<usize>| text.get(range).and_then(|part| part.parse::<u32>().ok());
    text.len() == 8
        && part(0..4).is_some_and(|year| (1900..2100).contains(&year))
        && part(4..6).is_some_and(|month| (1..=12).contains(&month))
        && part(6..8).is_some_and(|day| (1..=31).contains(&day))
}

/// The numbers in `run`, which has too many digits for one: "0878 5555 1212 /
/// 0813 7777 8888". No group of digits is left out for the one beside it.
fn one_by_one(run: &str) -> Vec<String> {
    let mut found = vec![String::new()];
    let mut length = 0;
    for group in run.split([' ', '/']) {
        let more = digits(group).len();
        let begins = length >= 8 && group.starts_with(['0', '+', '(']);
        if begins || length + more > 15 {
            found.push(String::new());
            length = 0;
        }
        length += more;
        if let Some(number) = found.last_mut() {
            number.push(' ');
            number.push_str(group);
        }
    }
    found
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
