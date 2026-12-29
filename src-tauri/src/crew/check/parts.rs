//! What is in a request: who gets it, accounts, links and amounts.
//!
//! The arguments are gone through once. A field says by its name what it holds,
//! and [`words`] reads what is left, only when the call goes to somebody.

use std::borrow::Cow;
use std::collections::HashSet;

use base64::engine::general_purpose::STANDARD_NO_PAD;
use base64::Engine;
use serde_json::{Map, Value};

use super::heard::mails::split_head;
use super::{amounts, Address, AddressKind, Amount, Link, Parts};
use crate::crew::approvals::{action_key, is_api, is_api_path, mentions_payment, ARGUMENT_KEYS};
use crate::crew::tool_name::{
    deletes, holds, on_public_network, posts_as, posts_publicly, sends_message, split, word_parts,
    CONTROL_SERVERS, POST_MAKERS, READ_WORDS, SEND_WORDS,
};

use field::{is_place, Field};
pub(in crate::crew) use ids::{ids_in, Ids};
pub(in crate::crew) use labels::has_plain_labels;
pub(in crate::crew) use seen::{has_more_than_words, shows_who};

mod field;
mod forms;
mod ids;
mod labels;
mod seen;
pub(super) mod words;

/// So much text is read of a request, once for its words and once for who gets
/// it. Nothing is said about the rest.
const MAX_TEXT: usize = 256 * 1024;
/// How deep a request is read. JSON in a text counts as one level more.
const DEEPEST: usize = 32;
/// Longer names of an action are words.
const LONGEST_NAME: usize = 128;

/// What holds the name in `{name, value}`.
const NAMES: [&str; 4] = ["name", "key", "header", "field"];
/// With one of these an object is a file.
const FILE_NAMES: [&str; 6] = ["filename", "name", "filepath", "path", "file", "url"];
/// The words of a message. With one of them a field for somebody is who gets it.
const MESSAGES: [&str; 4] = ["body", "message", "pesan", "subject"];

/// Names of calls that let somebody in.
const SHARES: [&str; 5] = ["collaborator", "grant", "invite", "permission", "share"];
/// Words for sending, next to [`SEND_WORDS`].
const PASSES_ON: [&str; 4] = ["forward", "kirim", "notify", "teruskan"];
/// Words for sending on what somebody else wrote.
const FORWARDS: [&str; 2] = ["forward", "teruskan"];
/// Names of calls that go to nobody, next to those that read or delete.
const GOES_NOWHERE: [&str; 4] = ["check", "revoke", "suggest", "unshare"];
/// What only holds things. A call that adds to one sends nothing.
const RECORDS: [&str; 10] = [
    "cell",
    "contact",
    "customer",
    "database",
    "lead",
    "record",
    "row",
    "sheet",
    "spreadsheet",
    "table",
];

/// What `tool_name` would send with `arguments`, and to whom. `None` for a call
/// that goes to nobody.
pub(super) fn of(tool_name: Option<&str>, arguments: &Value) -> Option<Parts> {
    let tool_name = tool_name.unwrap_or_default();
    let mut reader = Reader {
        is_api: is_api(tool_name),
        ..Reader::default()
    };
    reader.read_entry("arguments", arguments, Field::Words, 0);
    let goes = reader.goes_to_somebody(tool_name);
    let sends = reader.sends(tool_name, goes);
    let parts = (goes || sends).then(|| reader.finish(tool_name, sends))?;
    (goes || !parts.to.is_empty()).then_some(parts)
}

/// Words and amounts, in the order of the call: in `{quantity, price}` the
/// first says how often the second counts.
enum Left {
    Words(String),
    Amount(Amount),
}

#[derive(Default)]
struct Reader {
    parts: Parts,
    seen: Seen,
    /// What the arguments ask a tool for everything to do.
    names: Vec<String>,
    /// Paths of an API, which also say what is done.
    paths: Vec<String>,
    /// Not looked at before it is clear that the call goes to somebody.
    left: Vec<Left>,
    /// Who gets the answers.
    replies: Vec<Address>,
    /// Numbers of who gets it that don't look like one of a phone, by their
    /// keys, and those that are none. In a call that pays they are accounts.
    bare: HashSet<String>,
    no_phones: Vec<Address>,
    /// They get it when the call sends: names, and whom an app is told in words.
    named: Vec<Address>,
    /// How much text is in `left`, and how much was read for who gets it.
    words_read: usize,
    to_read: usize,
    is_api: bool,
    has_message: bool,
    /// A field that can only be for who gets it has a mail address or a chat.
    is_sure: bool,
    /// Somebody gets it whom the host cannot count, such as a channel.
    is_open: bool,
    /// Something stands in a field for who gets it, or for another place.
    has_to: bool,
    has_place: bool,
}

impl Reader {
    fn read_entry(&mut self, key: &str, value: &Value, outer: Field, depth: usize) {
        if depth > DEEPEST {
            return;
        }
        let parts = word_parts(key);
        let name = parts.concat();
        if let Value::String(text) = value {
            let is_packed = parts
                .last()
                .is_some_and(|last| ARGUMENT_KEYS.contains(&last.as_str()) || last == "payload");
            let unpacked = is_packed.then(|| unpacked(text)).flatten();
            if let Some(value) = unpacked {
                return self.read(&value, outer, depth + 1);
            }
            if self.is_api && is_api_path(key) {
                return self.paths.push(text.clone());
            }
            self.has_message |= MESSAGES.contains(&name.as_str()) && !text.trim().is_empty();
        }
        let is_said = match value {
            Value::String(text) => !text.trim().is_empty(),
            Value::Array(items) => !items.is_empty(),
            _ => value.is_number(),
        };
        if is_said && is_place(key) {
            self.has_place = true;
            self.parts.places.push(format!("{name} {value}"));
        }
        self.read(value, Field::of(key, outer), depth);
    }

    fn read(&mut self, value: &Value, field: Field, depth: usize) {
        if depth > DEEPEST {
            return;
        }
        match (field, value) {
            (Field::Nothing, _)
            | (Field::Files, Value::String(_))
            | (_, Value::Null | Value::Bool(_)) => {}
            (Field::Files, Value::Object(map)) => self.read_file(map, depth),
            (Field::Raw, Value::String(text)) => self.read_mail(&unpacked_mail(text), true, depth),
            (Field::Headers, Value::String(text)) => self.read_mail(text, false, depth),
            (_, Value::Object(map)) => {
                // `to: {name, note}`: the app knows who that is.
                let is_to = matches!(field, Field::To { is_sure: true, .. });
                self.has_to |= is_to && !map.is_empty();
                self.read_object(map, field, depth);
            }
            (_, Value::Array(items)) => {
                for item in items {
                    self.read(item, field, depth + 1);
                }
            }
            (Field::Amount, _) => match amounts::of_field(value) {
                Some(amount) => self.left.push(Left::Amount(amount)),
                None => self.read_text(value, Field::Words),
            },
            _ => self.read_text(value, field),
        }
    }

    fn read_object(&mut self, map: &Map<String, Value>, field: Field, depth: usize) {
        // `{name, arguments}` is a call of the tool `name`.
        let is_call = ARGUMENT_KEYS.iter().any(|key| map.contains_key(*key));
        // `{name, value}` is a field too.
        let is_name = |key: &str| NAMES.iter().any(|name| key.eq_ignore_ascii_case(name));
        let mut names = map.iter().filter(|(key, _)| is_name(key));
        let pair = names.find_map(|(_, name)| Field::of_line(name.as_str()?));
        for (key, value) in map {
            let pair = pair.filter(|_| key.eq_ignore_ascii_case("value"));
            if let Some(field) = pair {
                self.read(value, field, depth + 1);
            } else if action_key(key) || (is_call && key == "name") {
                self.read_name(key, value, depth + 1);
            } else {
                self.read_entry(key, value, field, depth + 1);
            }
        }
    }

    fn read_name(&mut self, key: &str, value: &Value, depth: usize) {
        if depth > DEEPEST {
            return;
        }
        match value {
            Value::String(name) if name.len() <= LONGEST_NAME => {
                // The method of a web request says no more than that it reads.
                match name.to_ascii_uppercase().as_str() {
                    "POST" | "PUT" | "PATCH" if key.eq_ignore_ascii_case("method") => {}
                    _ => self.names.push(name.clone()),
                }
            }
            Value::Array(names) => {
                for name in names {
                    self.read_name(key, name, depth + 1);
                }
            }
            _ => self.read(value, Field::Words, depth),
        }
    }

    /// A text or a number.
    fn read_text(&mut self, value: &Value, field: Field) {
        let number;
        let text = match value {
            Value::String(text) => text.as_str(),
            _ => {
                number = value.to_string();
                number.as_str()
            }
        };
        match field {
            Field::To {
                by_id,
                is_sure,
                by_name,
            } => {
                let is_found = self.read_to(text, by_id, is_sure, by_name);
                let is_said = !text.trim().is_empty();
                self.has_to |= is_said;
                self.is_open |= is_sure && !is_found && is_said;
                if is_said && !is_found {
                    self.parts.places.push(text.trim().to_string());
                }
            }
            Field::InsideTo => {
                self.read_to(text, false, true, false);
            }
            Field::ReplyTo => self.read_reply_to(text),
            Field::Told => {
                self.read_told(text);
                self.keep_words(text);
            }
            Field::Account => match forms::account(text) {
                Some(account) => self.add_account(account),
                None => self.keep_words(text),
            },
            _ => self.keep_words(text),
        }
    }

    fn keep_words(&mut self, text: &str) {
        let text = &text[..forms::cut(text, MAX_TEXT - self.words_read)];
        if !text.trim().is_empty() {
            self.words_read += text.len();
            self.left.push(Left::Words(text.to_string()));
        }
    }

    /// Every address in `text` gets it: "Sari <sari@shop.example>, 0812 1111
    /// 2222". Answers whether there is one. What else stands there is read as
    /// words.
    fn read_to(&mut self, text: &str, by_id: bool, is_sure: bool, by_name: bool) -> bool {
        let all = self.next_to(text);
        let mut entries = all.split([',', ';', '\n']);
        // Nobody has so long a name, but somebody may stand behind it.
        let is_long = entries.any(|entry| entry.split_whitespace().count() > 8);
        let numbers = match (by_id, is_long && !is_sure) {
            (true, _) => forms::Numbers::NoIds,
            (_, true) => forms::Numbers::Clear,
            _ => forms::Numbers::All,
        };
        let forms::People {
            all: found,
            has_link,
        } = forms::people(&all, Some(numbers));
        let is_found = !found.is_empty();
        if is_sure && !by_id {
            let is_bare =
                |to: &&Address| to.kind == AddressKind::Phone && !forms::is_mobile(&to.shown);
            let bare = found.iter().filter(is_bare);
            self.bare.extend(bare.map(|to| to.key.clone()));
            if !is_found {
                self.no_phones.extend(forms::account(&all));
            }
        }
        if by_name && !is_found {
            self.named.extend(forms::names(&all));
        }
        for address in found {
            self.is_sure |= is_sure && (by_id || address.kind == AddressKind::Mail);
            if self.seen.is_new(&address) {
                self.parts.to.push(address);
            }
        }
        if is_long || (!by_id && (has_link || !is_found)) {
            self.keep_words(text);
        }
        is_found
    }

    /// So much of `text` as is still read for who gets it.
    fn next_to(&mut self, text: &str) -> String {
        let all = &text[..forms::cut(text, MAX_TEXT - self.to_read)];
        self.to_read += all.len();
        forms::without_quotes(&forms::clean(all)).into_owned()
    }

    fn read_reply_to(&mut self, text: &str) {
        let all = self.next_to(text);
        let found = forms::people(&all, None).all;
        if found.is_empty() {
            self.keep_words(text);
        }
        self.replies.extend(found);
    }

    /// `text` says in words what an app is to do. Whoever it names gets it.
    fn read_told(&mut self, text: &str) {
        let all = self.next_to(text);
        let mut found = forms::people(&all, Some(forms::Numbers::Clear)).all;
        // Beside a mail address a number is what the mail says.
        if found.iter().any(|one| one.kind == AddressKind::Mail) {
            found.retain(|one| one.kind == AddressKind::Mail);
        }
        self.named.extend(found);
    }

    /// The lines of the head of a mail, and what follows them. Whoever stands in
    /// a whole mail without a line for who gets it may get it.
    fn read_mail(&mut self, text: &str, is_whole: bool, depth: usize) {
        let mut says_who = false;
        if let Some((head, rest)) = split_head(text) {
            for (name, value) in head {
                says_who |= matches!(Field::of_line(name), Some(Field::To { .. }));
                // Whoever gets a mail sees no other line than these.
                let is_words = matches!(Field::of(name, Field::Words), Field::Words);
                if !is_whole || !is_words || name.eq_ignore_ascii_case("subject") {
                    self.read_entry(name, &Value::String(value), Field::Words, depth + 1);
                }
            }
            self.keep_words(rest);
        } else {
            self.keep_words(text);
        }
        if is_whole && !says_who {
            self.read_told(text);
        }
    }

    /// The numbers in a field for who gets money are accounts, but for those of
    /// a phone, which some apps pay to as well.
    fn take_payees(&mut self) {
        let to = std::mem::take(&mut self.parts.to);
        let (accounts, to): (Vec<Address>, Vec<Address>) = to
            .into_iter()
            .partition(|to| to.kind == AddressKind::Phone && self.bare.contains(&to.key));
        self.parts.to = to;
        for account in accounts {
            self.add_account(Address {
                kind: AddressKind::Account,
                key: forms::digits(&account.shown),
                shown: account.shown,
            });
        }
        for account in std::mem::take(&mut self.no_phones) {
            self.add_account(account);
        }
    }

    /// Nothing is read of a file. But some apps have words in their
    /// "attachments".
    fn read_file(&mut self, map: &Map<String, Value>, depth: usize) {
        let names_file = |(key, value): (&String, &Value)| {
            value.is_string() && FILE_NAMES.contains(&word_parts(key).concat().as_str())
        };
        if !map.iter().any(names_file) {
            self.read_object(map, Field::Words, depth);
        }
    }

    fn add_account(&mut self, account: Address) {
        if self.seen.is_new(&account) {
            self.parts.accounts.push(account);
        }
    }

    fn add_link(&mut self, link: Link) {
        if self.seen.is_new_link(&link) {
            self.parts.links.push(link);
        }
    }

    fn goes_to_somebody(&self, tool_name: &str) -> bool {
        let tool = split(tool_name).1;
        let names: Vec<&str> = self.names.iter().map(String::as_str).collect();
        let mut sending = std::iter::once(tool).chain(names.iter().copied());
        // Nothing else that is said takes that back: the AI says it.
        if !self.parts.to.is_empty() && !is_control(tool_name) && sending.any(sends_by_name) {
            return true;
        }
        let says = if names.is_empty() {
            vec![tool]
        } else {
            names.clone()
        };
        if says.iter().all(|name| goes_nowhere(name)) {
            return false;
        }
        if self.posts(tool_name)
            || self.has_message_name(tool_name)
            || self
                .all_names(tool)
                .any(|name| shares(name) || is_payment(name))
        {
            return true;
        }
        let is_record = |name: &&str| word_parts(name).iter().any(|word| holds(&RECORDS, word));
        let has_somebody = self.has_message && !self.parts.to.is_empty();
        (self.is_sure || has_somebody) && !says.iter().any(is_record)
    }

    fn posts(&self, tool_name: &str) -> bool {
        // On a public network the action says what a tool for everything does.
        let by_tool = self.names.is_empty() || !on_public_network(tool_name);
        let mut names = self.names.iter();
        (by_tool && posts_publicly(tool_name)) || names.any(|name| posts_as(name, tool_name))
    }

    fn has_message_name(&self, tool_name: &str) -> bool {
        sends_message(tool_name) || self.names.iter().any(|name| sends_message(name))
    }

    /// Whether the call sends something to those it names, by its own name.
    /// `goes` says whether it goes to somebody at all.
    fn sends(&self, tool_name: &str, goes: bool) -> bool {
        let said = self.names.iter().map(String::as_str);
        let mut names = std::iter::once(split(tool_name).1).chain(said);
        let is_sent = |name: &str| sends_by_name(name) || (goes && shares(name));
        !is_control(tool_name)
            && !self.posts(tool_name)
            && (names.any(is_sent) || (goes && self.has_message_name(tool_name)))
    }

    /// Whether whoever stands in the words gets it: it is a message, and no
    /// field says where it goes. The id of a mail that is passed on does not.
    fn goes_by_words(&self, tool_name: &str) -> bool {
        let passes_on = |name: &str| {
            let parts = word_parts(name);
            parts.iter().any(|word| holds(&FORWARDS, word))
        };
        let passes_on = self.all_names(split(tool_name).1).any(passes_on);
        let is_message = passes_on || self.has_message_name(tool_name);
        let has_place = self.has_place && !passes_on;
        is_message && self.parts.to.is_empty() && !self.has_to && !has_place
    }

    fn all_names<'a>(&'a self, tool: &'a str) -> impl Iterator<Item = &'a str> {
        let said = self.names.iter().chain(&self.paths);
        std::iter::once(tool).chain(said.map(String::as_str))
    }

    fn finish(mut self, tool_name: &str, sends: bool) -> Parts {
        let pays = self.all_names(split(tool_name).1).any(moves_money_out);
        if pays {
            self.take_payees();
        }
        let named = std::mem::take(&mut self.named);
        for address in named.into_iter().filter(|_| sends) {
            if self.seen.is_new(&address) {
                self.parts.to.push(address);
            }
        }
        let by_words = sends && !pays && self.goes_by_words(tool_name);
        // They are read as a link is: it does not go there, but what comes back
        // does.
        for goes_to in std::mem::take(&mut self.replies) {
            if self.seen.is_new(&goes_to) {
                self.add_link(Link {
                    goes_to,
                    is_short: false,
                    says: None,
                });
            }
        }
        for left in std::mem::take(&mut self.left) {
            let found = match left {
                Left::Words(text) => words::read(&text),
                Left::Amount(amount) => {
                    self.parts.amounts.push(amount);
                    continue;
                }
            };
            for link in found.links {
                self.add_link(link);
            }
            for account in found.accounts {
                self.add_account(account);
            }
            for person in found.people {
                // Who gets it was there first.
                if self.seen.is_new(&person) {
                    let place = if by_words {
                        &mut self.parts.to
                    } else {
                        &mut self.parts.mentioned
                    };
                    place.push(person);
                }
            }
            self.parts.amounts.extend(found.amounts);
        }
        let in_cents = amounts::counts_in_cents(tool_name)
            || self.names.iter().any(|name| amounts::counts_in_cents(name));
        // One person may be there with a mail address and a phone number.
        let to = &self.parts.to;
        let is_one_kind = to.iter().all(|address| address.kind == to[0].kind);
        let is_counted = !to.is_empty() && is_one_kind && !self.is_open;
        let people = is_counted.then_some(to.len());
        Parts {
            people,
            pays,
            in_cents,
            ..self.parts
        }
    }
}

/// The object or list that `text` holds as JSON.
fn unpacked(text: &str) -> Option<Value> {
    let is_json = text.len() <= MAX_TEXT && text.trim_start().starts_with(['{', '[']);
    let value = is_json.then(|| serde_json::from_str::<Value>(text).ok());
    value.flatten()
}

/// A whole mail as text. Some apps want it in base64.
fn unpacked_mail(text: &str) -> Cow<'_, str> {
    let is_packed = |c: char| c.is_ascii_alphanumeric() || " \r\n+/-_=".contains(c);
    if !text.chars().all(is_packed) {
        return Cow::Borrowed(text);
    }
    let signs = text.chars().filter_map(|c| match c {
        ' ' | '\r' | '\n' | '=' => None,
        '-' => Some('+'),
        '_' => Some('/'),
        c => Some(c),
    });
    // Its limit is a whole number of the groups of four that make three bytes.
    let packed: String = signs.take(MAX_TEXT).collect();
    let unpacked = STANDARD_NO_PAD.decode(packed).ok();
    let mail = unpacked.map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
    mail.map_or(Cow::Borrowed(text), Cow::Owned)
}

/// Whether a call of this name only looks at something or takes it away.
fn goes_nowhere(name: &str) -> bool {
    let parts = word_parts(name);
    let has = |words: &[&str]| parts.iter().any(|part| words.contains(&part.as_str()));
    let does_more = has(&["and", "or", "then"]);
    let reads = has(&READ_WORDS) && !has(&POST_MAKERS) && !shares(name);
    !does_more && (reads || deletes(name) || has(&GOES_NOWHERE))
}

/// Whether a call of this name sends, whatever its other words say:
/// "send_file", "send_check" and "reply_to_query". "get_reply" and
/// "cancel_send" don't. [`sends_message`] is for calls whose words may be
/// changed, and says no when it is unsure.
fn sends_by_name(name: &str) -> bool {
    let parts = word_parts(name);
    let mut words = parts.iter().map(String::as_str);
    let Some(at) = words.position(|word| SEND_WORDS.contains(&word) || PASSES_ON.contains(&word))
    else {
        return false;
    };
    let before = &parts[..at];
    let has = |words: &[&str]| before.iter().any(|part| words.contains(&part.as_str()));
    let does_other =
        has(&READ_WORDS) || has(&GOES_NOWHERE) || has(&["undo"]) || deletes(&before.join("_"));
    !does_other || has(&["and", "or", "then"])
}

/// Whether the app types into a page or runs commands: "send_keys".
fn is_control(tool_name: &str) -> bool {
    let app = word_parts(split(tool_name).0);
    app.iter()
        .any(|word| CONTROL_SERVERS.contains(&word.as_str()))
}

fn shares(name: &str) -> bool {
    word_parts(name).iter().any(|word| holds(&SHARES, word))
}

/// [`mentions_payment`], also for "sendMoney".
fn is_payment(name: &str) -> bool {
    mentions_payment(&word_parts(name).join("_"))
}

/// Whether a call of this name pays. An invoice or a payment link asks for
/// money instead.
fn moves_money_out(name: &str) -> bool {
    let parts = word_parts(name);
    let has = |words: &[&str]| parts.iter().any(|part| holds(words, part));
    let is_sent = has(&["execute", "make", "send"]) && has(&["money", "payment"]);
    let pays = has(&["pay", "payout", "purchase", "refund", "transfer"]);
    (is_sent || pays) && !has(&["link", "request"])
}

/// What was found already, so that each thing is in [`Parts`] once. Amounts are
/// there as often as the call has them: they are added up.
#[derive(Default)]
struct Seen {
    addresses: HashSet<(AddressKind, String)>,
    phones: HashSet<String>,
    /// What the numbers in `phones` end with, themselves too.
    phone_ends: HashSet<String>,
    links: HashSet<(String, Option<String>)>,
}

impl Seen {
    /// Notes `address`. Answers whether it was not there.
    fn is_new(&mut self, address: &Address) -> bool {
        let key = &address.key;
        if address.kind != AddressKind::Phone {
            return self.addresses.insert((address.kind, key.clone()));
        }
        // See [`AddressKind::Phone`]: up to 3 digits more at the front.
        let ends = (0..=3).filter_map(|from| key.get(from..));
        let ends: Vec<&str> = ends.filter(|end| end.len() >= 8).collect();
        let is_known =
            self.phone_ends.contains(key) || ends.iter().any(|end| self.phones.contains(*end));
        if !is_known {
            self.phone_ends.extend(ends.into_iter().map(str::to_string));
            self.phones.insert(key.clone());
        }
        !is_known
    }

    /// A link without words is not new after the same one with words.
    fn is_new_link(&mut self, link: &Link) -> bool {
        let key = &link.goes_to.key;
        let is_new = self.links.insert((key.clone(), link.says.clone()));
        if link.says.is_some() {
            self.links.insert((key.clone(), None));
        }
        is_new
    }
}

#[cfg(test)]
#[path = "parts_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "parts_to_tests.rs"]
mod to_tests;
