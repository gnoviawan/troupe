//! What is in a request: who gets it, accounts, links and amounts.
//!
//! The arguments are gone through once. A field says by its name what it holds,
//! and [`words`] reads what is left, only when the call goes to somebody.

use std::collections::HashSet;

use serde_json::{Map, Value};

use super::{amounts, Address, AddressKind, Amount, Link, Parts};
use crate::crew::approvals::{action_key, mentions_payment, recipient_key, ARGUMENT_KEYS};
use crate::crew::tool_name::{
    deletes, holds, on_public_network, posts_as, posts_publicly, sends_message, split, word_parts,
    POST_MAKERS, READ_WORDS,
};

mod forms;
pub(super) mod words;

/// So much text is read of a request, once for its words and once for who gets
/// it. Nothing is said about the rest.
const MAX_TEXT: usize = 256 * 1024;
/// How deep a request is read. JSON in a text counts as one level more.
const DEEPEST: usize = 32;
/// Longer names of an action are words.
const LONGEST_NAME: usize = 128;

/// Fields for who gets it, whatever else the call says. They are compared as
/// the words of a name, and one more "s" is the same.
const TO: [&str; 11] = [
    "attendee",
    "bcc",
    "cc",
    "guest",
    "invitee",
    "kepada",
    "participant",
    "penerima",
    "recipient",
    "to",
    "tujuan",
];
/// Fields for somebody. In a call that goes to nobody it is a record of them.
const SOMEBODY: [&str; 9] = [
    "contact", "email", "mail", "member", "msisdn", "nomor", "phone", "user", "whatsapp",
];
/// Fields that hold the id of a talk, and only sometimes an address.
const TALKS: [&str; 5] = ["channel", "chat", "conversation", "group", "jid"];
/// With one of these a field is about the sender, or no address at all:
/// "reply_to", "email_body".
const NOT_TO: [&str; 9] = [
    "body", "from", "name", "reply", "sender", "source", "subject", "template", "type",
];
/// The address the user signs in with, and ids that look like a mail address.
const PASSED_OVER: [&str; 3] = ["inreplyto", "references", "usergoogleemail"];
/// What holds the address in an object for somebody: `{name, address}`.
const INSIDE_TO: [&str; 7] = [
    "address",
    "addresses",
    "id",
    "ids",
    "number",
    "user",
    "value",
];

const ACCOUNTS: [&str; 4] = ["iban", "norek", "rek", "rekening"];
/// "account" alone may be what somebody signs in to.
const WITH_ACCOUNT: [&str; 8] = [
    "bank",
    "beneficiary",
    "destination",
    "no",
    "nr",
    "number",
    "recipient",
    "to",
];
const AMOUNTS: [&str; 7] = [
    "amount", "harga", "jumlah", "nominal", "price", "subtotal", "total",
];
/// "total_count" is no money.
const NOT_AMOUNTS: [&str; 6] = ["count", "currency", "item", "page", "people", "type"];
const FILES: [&str; 11] = [
    "attachment",
    "attachments",
    "document",
    "file",
    "filename",
    "filenames",
    "filepath",
    "filepaths",
    "files",
    "media",
    "mediapath",
];
/// Where the name of a file stands, the best first.
const FILE_NAMES: [&str; 6] = ["filename", "name", "filepath", "path", "file", "url"];
/// The words of a message. With one of them a field for somebody is who gets it.
const MESSAGES: [&str; 4] = ["body", "message", "pesan", "subject"];

/// Names of calls that let somebody in.
const SHARES: [&str; 5] = ["collaborator", "grant", "invite", "permission", "share"];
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
/// Where a tool for a whole app has the name of what it does: "/v1/refunds".
const API_PATHS: [&str; 4] = ["endpoint", "path", "route", "url"];

/// What `tool_name` would send with `arguments`, and to whom. `None` for a call
/// that goes to nobody.
pub(super) fn of(tool_name: Option<&str>, arguments: &Value) -> Option<Parts> {
    let tool_name = tool_name.unwrap_or_default();
    let tool = word_parts(split(tool_name).1);
    let mut reader = Reader {
        is_api: tool.iter().any(|word| word == "api"),
        ..Reader::default()
    };
    reader.read_entry("arguments", arguments, Field::Words, 0);
    let goes = reader.goes_to_somebody(tool_name);
    goes.then(|| reader.finish(tool_name))
}

/// What a field holds.
#[derive(Clone, Copy)]
enum Field {
    To {
        /// Only what has an "@" in it is an address. Other text is an id.
        by_id: bool,
        /// By a name of [`TO`], not only of [`SOMEBODY`].
        is_sure: bool,
    },
    Account,
    Amount,
    Files,
    Words,
    /// An id or something else that nobody reads.
    Nothing,
}

impl Field {
    /// The field `key` of an object that a field `outer` holds.
    fn of(key: &str, outer: Self) -> Self {
        let parts = word_parts(key);
        let name = parts.concat();
        let is = |names: &[&str]| names.contains(&name.as_str());
        let has = |words: &[&str]| parts.iter().any(|part| holds(words, part));
        let is_id = parts.last().is_some_and(|last| holds(&["id", "jid"], last));
        match outer {
            Self::To { is_sure, .. } if is(&INSIDE_TO) => {
                let by_id = is_id || is(&["user"]);
                return Self::To { by_id, is_sure };
            }
            Self::Account | Self::Amount if is(&["number", "value"]) => return outer,
            _ => {}
        }
        let is_talk = has(&TALKS);
        let is_shared = has(&["share", "shared"]) && has(&["with"]);
        let is_to = is_talk || is_shared || has(&TO);
        let is_somebody = is_to || recipient_key(key) || has(&SOMEBODY) || is(&["number"]);
        if is(&PASSED_OVER) || (is_id && !is_somebody) {
            return Self::Nothing;
        }
        let not_to = has(&NOT_TO);
        let is_account = has(&["account"]) && (parts.len() == 1 || has(&WITH_ACCOUNT));
        if (is_account || has(&ACCOUNTS)) && !is_id && !not_to {
            Self::Account
        } else if is(&FILES) {
            Self::Files
        } else if has(&AMOUNTS) && !has(&NOT_AMOUNTS) {
            Self::Amount
        } else if is_somebody && !not_to {
            let by_id = is_id || is_talk || has(&["member", "user"]);
            // `attendees: [{email}]`
            let is_sure = is_to || matches!(outer, Self::To { is_sure: true, .. });
            Self::To { by_id, is_sure }
        } else {
            Self::Words
        }
    }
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
    /// How much text is in `left`, and how much was read for who gets it.
    words_read: usize,
    to_read: usize,
    is_api: bool,
    has_message: bool,
    /// A field that can only be for who gets it has a mail address or a chat.
    is_sure: bool,
    /// Somebody gets it whom the host cannot count, such as a channel.
    is_open: bool,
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
            if self.is_api && API_PATHS.contains(&name.as_str()) {
                return self.paths.push(text.clone());
            }
            self.has_message |= MESSAGES.contains(&name.as_str()) && !text.trim().is_empty();
        }
        self.read(value, Field::of(key, outer), depth);
    }

    fn read(&mut self, value: &Value, field: Field, depth: usize) {
        if depth > DEEPEST {
            return;
        }
        match (field, value) {
            (Field::Nothing, _) | (_, Value::Null | Value::Bool(_)) => {}
            (Field::Files, Value::Object(map)) => self.read_file(map, depth),
            (_, Value::Object(map)) => self.read_object(map, field, depth),
            (_, Value::Array(items)) => {
                for item in items {
                    self.read(item, field, depth + 1);
                }
            }
            (Field::Files, Value::String(text)) => self.add_file(text),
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
        for (key, value) in map {
            if action_key(key) || (is_call && key == "name") {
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
            Field::To { by_id, is_sure } => self.read_to(text, by_id, is_sure),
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

    /// One address or several: "Sari <sari@shop.example>, budi@shop.example".
    fn read_to(&mut self, text: &str, by_id: bool, is_sure: bool) {
        let all = &text[..forms::cut(text, MAX_TEXT - self.to_read)];
        self.to_read += all.len();
        let all = forms::clean(all);
        let entries = all.split([',', ';', '\n']).map(str::trim);
        let entries: Vec<&str> = entries.filter(|entry| !entry.is_empty()).collect();
        // Nobody has so long a name: these are words.
        if entries.iter().any(|entry| entry.split(' ').count() > 8) {
            return self.keep_words(text);
        }
        let mut is_found = false;
        for entry in &entries {
            for address in addresses_of(entry, by_id) {
                is_found = true;
                self.is_sure |= is_sure && (by_id || address.kind == AddressKind::Mail);
                if self.seen.is_new(&address) {
                    self.parts.to.push(address);
                }
            }
        }
        if !is_found && !entries.is_empty() {
            self.is_open |= is_sure;
            if !by_id {
                self.keep_words(text);
            }
        }
    }

    fn read_file(&mut self, map: &Map<String, Value>, depth: usize) {
        let called = |name: &str| {
            let mut fields = map.iter();
            let field = fields.find(|(key, _)| word_parts(key).concat() == name);
            field.and_then(|(_, value)| value.as_str())
        };
        match FILE_NAMES.into_iter().find_map(called) {
            Some(name) => self.add_file(name),
            // Some apps have words in their "attachments".
            None => self.read_object(map, Field::Words, depth),
        }
    }

    fn add_file(&mut self, path: &str) {
        let is_content = path.len() > 1024 || path.starts_with("data:") || path.contains('\n');
        if is_content {
            return;
        }
        let path = forms::clean(path);
        let path = match path.split_once("://") {
            Some((_, address)) => address.split(['?', '#']).next().unwrap_or(address),
            None => path.as_str(),
        };
        let name = path.trim_end_matches('/').rsplit(['/', '\\']).next();
        let name = name.unwrap_or(path).trim();
        if !name.is_empty() && self.seen.files.insert(name.to_string()) {
            self.parts.files.push(name.to_string());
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
        let says = if names.is_empty() {
            vec![tool]
        } else {
            names.clone()
        };
        if says.iter().all(|name| goes_nowhere(name)) {
            return false;
        }
        // On a public network the action says what a tool for everything does.
        let by_tool = names.is_empty() || !on_public_network(tool_name);
        let posts = (by_tool && posts_publicly(tool_name))
            || names.iter().any(|name| posts_as(name, tool_name));
        let sends = sends_message(tool_name) || names.iter().any(|name| sends_message(name));
        if posts
            || sends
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

    fn all_names<'a>(&'a self, tool: &'a str) -> impl Iterator<Item = &'a str> {
        let said = self.names.iter().chain(&self.paths);
        std::iter::once(tool).chain(said.map(String::as_str))
    }

    fn finish(mut self, tool_name: &str) -> Parts {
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
                    self.parts.mentioned.push(person);
                }
            }
            self.parts.amounts.extend(found.amounts);
        }
        let pays = self.all_names(split(tool_name).1).any(moves_money_out);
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

/// Who `entry` of a list names, "Sari <sari@shop.example>" or "0812 1111 2222".
fn addresses_of(entry: &str, by_id: bool) -> Vec<Address> {
    let inside = entry
        .rsplit_once('<')
        .and_then(|(_, rest)| rest.split_once('>'));
    let address = inside.map_or(entry, |(address, _)| address).trim();
    if address.contains('@') {
        let words = address.split(' ').filter(|word| word.len() <= 1024);
        let places = words.flat_map(forms::places);
        return places
            .filter_map(|place| match place {
                forms::Place::Person(person) => Some(person),
                forms::Place::Link { .. } => None,
            })
            .collect();
    }
    let phone = if by_id { None } else { forms::phone(address) };
    phone.into_iter().collect()
}

/// Whether a call of this name only looks at something or takes it away.
fn goes_nowhere(name: &str) -> bool {
    let parts = word_parts(name);
    let has = |words: &[&str]| parts.iter().any(|part| words.contains(&part.as_str()));
    let does_more = has(&["and", "or", "then"]);
    let reads = has(&READ_WORDS) && !has(&POST_MAKERS) && !shares(name);
    !does_more && (reads || deletes(name) || has(&GOES_NOWHERE))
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
    files: HashSet<String>,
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
