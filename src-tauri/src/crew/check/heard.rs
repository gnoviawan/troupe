//! What the tools of a member gave: who is named there as a person, which
//! addresses only stood in words and where, and the numbers.
//!
//! Heard is a call that worked, and only then, because an answer grows while a
//! call runs. What the member put into the call is noted too: when that comes
//! back from an app, it does not come from outside. Not heard are the tools of
//! the host itself and those that think, which give back what an AI wrote.
//!
//! A place for people is a field such as "from" or "email", and a line such as
//! "From:" at the top of a mail, before its first empty line. Only an app has
//! such places: a page, a file and a command are written by anybody, also by
//! the member itself. In a mail an address at the sender's own site is the
//! sender's too, unless everybody can get one there.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};

use parking_lot::Mutex;
use serde_json::{Map, Value};

use super::known::Keys;
use super::words::{addresses_in, heard_in, of_number};
use super::{alike, amounts, Address, AddressKind, Amount, Source, SourcePlace};
use crate::acp::events;
use crate::crew::rooms::works::{names_of, repeats};
use crate::crew::tool_name::{word_parts, READ_WORDS};
use crate::web::sink::AcpEvent;

/// Tool calls followed in one turn.
const MAX_CALLS: usize = 500;
/// Bytes read of what one call gave, and of what was put into it.
const MAX_READ: usize = 4 * 1024 * 1024;
/// Addresses, and different numbers, taken from one call.
const MAX_FOUND: usize = 5_000;
/// Texts in texts: some apps answer with JSON in a text in JSON.
const MAX_DEPTH: usize = 3;
/// The lines at the top of a mail.
const MAX_HEAD_LINES: usize = 60;
const MAX_NAME: usize = 40;

/// Fields for people, without the signs between their words.
const PEOPLE: [&str; 13] = [
    "from",
    "sender",
    "to",
    "cc",
    "replyto",
    "email",
    "phone",
    "customer",
    "contact",
    "attendees",
    "jid",
    "weblink",
    "invoiceurl",
];
/// What such a field may have in it, one for each person.
const OF_A_PERSON: [&str; 6] = [
    "address",
    "emailaddress",
    "value",
    "number",
    "phonenumber",
    "mobile",
];
const HEAD: [&str; 5] = ["from", "sender", "to", "cc", "replyto"];
/// One of these beside a sender makes it a mail or a message.
const OF_A_MAIL: [&str; 9] = [
    "subject", "body", "snippet", "text", "html", "content", "message", "payload", "headers",
];
/// What only holds the answer of an app.
const HOLDS: [&str; 16] = [
    "content",
    "contents",
    "result",
    "output",
    "Ok",
    "structuredContent",
    "structured_content",
    "resource",
    "text",
    "type",
    "uri",
    "mimeType",
    "isError",
    "annotations",
    "_meta",
    "meta",
];
/// Fields that hold money.
const MONEY: [&str; 13] = [
    "amount", "price", "total", "subtotal", "balance", "cost", "fee", "tax", "discount", "due",
    "paid", "jumlah", "nominal",
];
/// Endings of fields whose number counts or measures nothing.
const NO_NUMBER: [&str; 9] = [
    "id",
    "at",
    "date",
    "time",
    "timestamp",
    "ts",
    "uid",
    "code",
    "version",
];
/// Tools that show pages.
const PAGE_WORDS: [&str; 7] = [
    "browser", "web", "webpage", "website", "scrape", "crawl", "navigate",
];
/// Tools for what the member may have written itself.
const OWN_WORDS: [&str; 7] = [
    "file",
    "files",
    "filesystem",
    "note",
    "notes",
    "memory",
    "memories",
];
/// With one of these in its name a call that also looks writes something down:
/// "get_or_create_contact".
const WRITE_WORDS: [&str; 20] = [
    "add", "and", "append", "create", "edit", "import", "insert", "new", "or", "post", "put",
    "save", "send", "set", "store", "sync", "then", "update", "upsert", "write",
];

impl Source {
    /// The one of the two that says more.
    pub(super) fn better(self, other: Self) -> Self {
        let rank = |source: Self| match source.place {
            SourcePlace::Mail => 2,
            SourcePlace::Page => 1,
            SourcePlace::Other => 0,
        };
        if rank(other) > rank(self) {
            other
        } else {
            self
        }
    }

    /// It is one sender or one site, and nobody else.
    pub(super) fn can_get_quiet(self) -> bool {
        self.id != 0 && self.place != SourcePlace::Other
    }
}

/// What one call gave.
#[derive(Default)]
#[cfg_attr(test, derive(Debug))]
pub(super) struct Gave {
    /// What the member put into the call.
    pub(super) asked: Vec<Keys>,
    /// Not all of that was read.
    pub(super) is_asked_cut: bool,
    /// The call wrote nothing down.
    pub(super) only_looks: bool,
    pub(super) people: Vec<Keys>,
    /// Those of them who sent a mail or a message, and what is at the site of
    /// one. The member cannot have made them up.
    pub(super) senders: Vec<Keys>,
    pub(super) stood: Vec<(Keys, Source)>,
    pub(super) amounts: Vec<Amount>,
    /// Not all of it was read.
    pub(super) is_cut: bool,
}

/// The calls of the running turns.
#[derive(Default)]
pub(super) struct Calls {
    /// By the chat, then by the call.
    chats: Mutex<HashMap<String, HashMap<String, Call>>>,
}

#[derive(Clone, Default)]
pub(super) struct Call {
    kind: String,
    /// The words of its names.
    names: HashSet<String>,
    input: Value,
    /// An app's tool. Some agents say of those too that they run a command.
    is_app: bool,
    repeats: bool,
    /// Its app counts money in hundredths.
    in_cents: bool,
    /// The newest of what it said, in both places where an agent may put it.
    content: Value,
    output: Value,
}

impl Calls {
    /// The call that `event` ends, when it is to be heard. Asks `is_members`
    /// only about a tool's event.
    pub(super) fn follow(
        &self,
        chat: &str,
        event: &AcpEvent,
        is_members: impl FnOnce() -> bool,
    ) -> Option<Call> {
        let (tool, begins) = match event.type_ {
            events::EVENT_TOOL_CALL => (&event.payload["toolCall"], true),
            events::EVENT_TOOL_CALL_UPDATE => (&event.payload["update"], false),
            events::EVENT_PROMPT_COMPLETE | events::EVENT_SESSION_CLOSED => {
                self.chats.lock().remove(chat);
                return None;
            }
            _ => return None,
        };
        let id = tool["toolCallId"].as_str().filter(|_| is_members())?;
        let mut chats = self.chats.lock();
        let calls = chats.entry(chat.to_string()).or_default();
        if calls.len() >= MAX_CALLS && !calls.contains_key(id) {
            calls.clear();
        }
        let call = calls.entry(id.to_string()).or_default();
        call.hears(tool, begins);
        match tool["status"].as_str() {
            // What it says after that is heard as if it were another.
            Some("completed") => {
                let (content, output) = (call.content.take(), call.output.take());
                let is_heard = !call.repeats && (call.is_app || call.kind != "think");
                is_heard.then(|| Call {
                    content,
                    output,
                    ..call.clone()
                })
            }
            Some("failed") => {
                (call.content, call.output) = (Value::Null, Value::Null);
                None
            }
            _ => None,
        }
    }
}

impl Call {
    fn hears(&mut self, tool: &Value, begins: bool) {
        match tool["kind"].as_str() {
            Some(kind) => self.kind = kind.to_string(),
            // A call says no kind when it is none of the known ones. An update
            // says none when that did not change.
            None if begins => self.kind = "other".to_string(),
            None => {}
        }
        let input = &tool["rawInput"];
        if input.is_object() {
            self.input = input.clone();
        }
        self.is_app |= input["server"].is_string();
        self.repeats |= repeats(tool, &self.kind);
        // An app for many tools has the name of the one that is meant inside.
        let inner = ["tool_slug", "tool_name"].map(|name| input[name].as_str());
        let names = names_of(tool, &self.kind).into_iter();
        for name in names.chain(inner.into_iter().flatten()) {
            self.names.extend(word_parts(name));
            self.in_cents |= amounts::counts_in_cents(name);
        }
        for (place, said) in [
            (&mut self.content, &tool["content"]),
            (&mut self.output, &tool["rawOutput"]),
        ] {
            if !said.is_null() {
                place.clone_from(said);
            }
        }
    }

    fn has_name(&self, words: &[&str]) -> bool {
        words.iter().any(|word| self.names.contains(*word))
    }

    /// Whether it writes nothing down, by its name.
    fn only_looks(&self) -> bool {
        let is_own = !self.is_app && matches!(self.kind.as_str(), "read" | "search" | "fetch");
        is_own || (self.has_name(&READ_WORDS) && !self.has_name(&WRITE_WORDS))
    }

    /// Reads all of it. That can be a whole page, so lock nothing meanwhile.
    pub(super) fn read(&self) -> Gave {
        let is_page = (self.kind == "fetch" && !self.is_app) || self.has_name(&PAGE_WORDS);
        let is_own = self.has_name(&OWN_WORDS);
        let source = if is_page {
            Source {
                place: SourcePlace::Page,
                id: self.site().unwrap_or(0),
            }
        } else {
            Source {
                place: SourcePlace::Other,
                id: 0,
            }
        };
        let mut reader = Reader {
            has_people: !is_page && !is_own && (self.is_app || self.kind == "other"),
            in_cents: self.in_cents,
            source,
            left: MAX_READ,
            read: HashSet::new(),
            stood: HashMap::new(),
            people: HashMap::new(),
            senders: HashMap::new(),
            amounts: HashMap::new(),
            is_cut: false,
        };
        reader.answer(&self.content, 0);
        reader.answer(&self.output, 0);
        let (mut asked, mut left, mut is_asked_cut) = (Vec::new(), MAX_READ, false);
        each_text(&self.input, &mut |text| {
            if is_packed(text) {
                return;
            }
            let Some(rest) = left.checked_sub(text.len()) else {
                is_asked_cut = true;
                return;
            };
            left = rest;
            let found = addresses_in(text).into_iter();
            let found = found.filter(|found| found.kind != AddressKind::Account);
            asked.extend(found.map(|found| Keys::of(&found)));
        });
        Gave {
            asked,
            is_asked_cut,
            only_looks: self.only_looks(),
            senders: reader.senders.into_values().collect(),
            people: reader.people.into_values().collect(),
            stood: reader.stood.into_values().collect(),
            amounts: reader.amounts.into_values().collect(),
            is_cut: reader.is_cut,
        }
    }

    /// The site of the page that was opened.
    fn site(&self) -> Option<u64> {
        let fields = [Some(&self.input), self.input.get("arguments")];
        let mut fields = fields.into_iter().flatten().filter_map(Value::as_object);
        fields.find_map(|fields| {
            let mut links = fields.iter().filter(|(name, _)| {
                let name = plain(name);
                name.ends_with("url") || name.ends_with("uri") || name.ends_with("link")
            });
            links.find_map(|(_, link)| {
                let found = addresses_in(link.as_str()?);
                let site = found.iter().find(|found| found.kind == AddressKind::Site);
                site.map(|site| Keys::of(site).number)
            })
        })
    }
}

/// Goes through one answer.
struct Reader {
    has_people: bool,
    in_cents: bool,
    source: Source,
    /// Bytes it may still read.
    left: usize,
    /// The texts it read. Many agents say the same one twice.
    read: HashSet<u64>,
    stood: HashMap<u64, (Keys, Source)>,
    people: HashMap<u64, Keys>,
    senders: HashMap<u64, Keys>,
    amounts: HashMap<Vec<u64>, Amount>,
    is_cut: bool,
}

/// The mail that something stands in.
struct Mail {
    sender: Keys,
    source: Source,
    /// The sender's own, when not everybody can have an address there.
    site: Option<String>,
}

impl Mail {
    fn sent_by(sender: &Address) -> Self {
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

    fn is_of_sender(&self, address: &Address) -> bool {
        let host = match address.kind {
            AddressKind::Mail => address.key.rsplit_once('@').map(|(_, host)| host),
            AddressKind::Site => Some(address.key.as_str()),
            AddressKind::Phone | AddressKind::Account => None,
        };
        let site = host.map(alike::site);
        site.is_some() && site == self.site
    }
}

impl Reader {
    /// `value` holds the answer, in the ways an agent and an app put it.
    fn answer(&mut self, value: &Value, depth: usize) {
        match value {
            Value::String(text) => self.text(text, depth),
            Value::Array(values) => values.iter().for_each(|value| self.answer(value, depth)),
            Value::Object(fields) => {
                let type_ = fields.get("type").and_then(Value::as_str);
                // A diff is what the member wrote.
                if matches!(type_, Some("diff" | "terminal" | "image" | "audio")) {
                    return;
                }
                if !fields.keys().all(|name| HOLDS.contains(&name.as_str())) {
                    return self.data(None, value, None);
                }
                for (name, value) in fields {
                    if !matches!(name.as_str(), "type" | "_meta" | "meta" | "annotations") {
                        self.answer(value, depth);
                    }
                }
            }
            Value::Number(_) | Value::Bool(_) | Value::Null => {}
        }
    }

    fn text(&mut self, text: &str, depth: usize) {
        let mut hasher = DefaultHasher::new();
        text.hash(&mut hasher);
        if !self.read.insert(hasher.finish()) {
            return;
        }
        if text.len() > self.left {
            self.is_cut = true;
            return;
        }
        let is_json = text.trim_start().starts_with(['{', '[']);
        if is_json && depth < MAX_DEPTH {
            if let Ok(value) = serde_json::from_str::<Value>(text) {
                return self.answer(&value, depth + 1);
            }
        }
        let head = Some(text).filter(|_| self.has_people).and_then(head_of);
        let mail = head.and_then(|head| {
            for (name, value) in &head {
                if HEAD.contains(&name.as_str()) {
                    self.people(value, None);
                }
            }
            let sender = |name: &str| {
                let mut lines = head.iter().filter(|(its, _)| its == name);
                lines.find_map(|(_, value)| first_mail(value))
            };
            let sender = sender("from").or_else(|| sender("sender"))?;
            Some(Mail::sent_by(&sender))
        });
        if let Some(mail) = &mail {
            self.sent(mail.sender.clone());
        }
        self.words(text, mail.as_ref());
    }

    /// `value` stands in what an app gave as data, under `name`.
    fn data(&mut self, name: Option<&str>, value: &Value, mail: Option<&Mail>) {
        let field = name.map(plain).unwrap_or_default();
        match value {
            Value::Object(fields) => {
                let is_mail = self.has_people && is_mail(fields);
                let own = Some(fields).filter(|_| is_mail).and_then(mail_of);
                if let Some(own) = &own {
                    self.sent(own.sender.clone());
                }
                let mail = own.as_ref().or(mail);
                // {"name": "From", "value": "…"}
                let named = fields.get("name").and_then(Value::as_str);
                let value = fields.get("value").filter(|_| fields.len() == 2);
                if let (Some(name), Some(value)) = (named, value) {
                    self.data(Some(name), value, mail);
                    return;
                }
                let is_people = is_for_people(&field);
                for (name, value) in fields {
                    // A message may come from a phone number.
                    if is_mail && is_sender(name) {
                        each_text(value, &mut |text| {
                            for sender in addresses_in(text) {
                                if sender.kind != AddressKind::Account {
                                    self.sent(Keys::of(&sender));
                                }
                            }
                        });
                    }
                    let is_persons = is_people && OF_A_PERSON.contains(&plain(name).as_str());
                    // It counts as the field that it is in.
                    let name = if is_persons { &field } else { name };
                    self.data(Some(name.as_str()), value, mail);
                }
            }
            Value::Array(values) => {
                for value in values {
                    self.data(name, value, mail);
                }
            }
            Value::String(text) if self.has_people && is_for_people(&field) => {
                self.people(text, mail);
            }
            Value::String(text) => {
                let money = Some(value).filter(|_| is_money(name));
                match money.and_then(amounts::of_field) {
                    Some(amount) => self.amount(amount),
                    None => self.words(text, mail),
                }
            }
            Value::Number(number) => {
                let digits = number.to_string();
                if self.has_people && is_for_people(&field) {
                    return self.people(&digits, mail);
                }
                for address in of_number(&digits) {
                    self.stands(&address, mail);
                }
                let last = name.map(word_parts).and_then(|mut words| words.pop());
                if last.is_some_and(|last| NO_NUMBER.contains(&last.as_str())) {
                    return;
                }
                if let Some(mut amount) = amounts::of_field(value) {
                    amount.is_money = is_money(name);
                    self.amount(amount);
                }
            }
            Value::Bool(_) | Value::Null => {}
        }
    }

    /// `text` stands at a place for people.
    fn people(&mut self, text: &str, mail: Option<&Mail>) {
        for address in addresses_in(text) {
            self.person(&address);
            self.stands(&address, mail);
        }
    }

    fn person(&mut self, address: &Address) {
        if self.people.len() < MAX_FOUND && address.kind != AddressKind::Account {
            let keys = Keys::of(address);
            self.people.insert(keys.number, keys);
        }
    }

    fn sent(&mut self, sender: Keys) {
        if self.senders.len() < MAX_FOUND {
            self.senders.insert(sender.number, sender);
        }
    }

    fn stands(&mut self, address: &Address, mail: Option<&Mail>) {
        if self.stood.len() >= MAX_FOUND {
            self.is_cut = true;
            return;
        }
        let source = mail.map_or(self.source, |mail| mail.source);
        let keys = Keys::of(address);
        let kept = self.stood.entry(keys.number).or_insert((keys, source));
        kept.1 = kept.1.better(source);
    }

    fn words(&mut self, text: &str, mail: Option<&Mail>) {
        let Some(left) = self.left.checked_sub(text.len()) else {
            self.is_cut = true;
            return;
        };
        self.left = left;
        let (addresses, amounts) = heard_in(text);
        for address in addresses {
            if mail.is_some_and(|mail| mail.is_of_sender(&address)) {
                self.person(&address);
                self.sent(Keys::of(&address));
            }
            self.stands(&address, mail);
        }
        for amount in amounts {
            self.amount(amount);
        }
    }

    fn amount(&mut self, mut amount: Amount) {
        if self.amounts.len() >= MAX_FOUND {
            self.is_cut = true;
            return;
        }
        if self.in_cents {
            let whole: Vec<u64> = amount.readings.iter().map(|cents| cents / 100).collect();
            amount.readings.extend(whole);
        }
        self.amounts.insert(amount.readings.clone(), amount);
    }
}

/// A name of a field or a line in small letters, without what stands between
/// its words.
fn plain(name: &str) -> String {
    let signs = name.chars().filter(|c| c.is_alphanumeric());
    signs.flat_map(char::to_lowercase).collect()
}

/// Whether a field whose [`plain`] name is `field` is for people. Also
/// "customer_email", "phoneNumber" and "contacts".
fn is_for_people(field: &str) -> bool {
    let field = OF_A_PERSON.iter().fold(field, |field, end| {
        let rest = field.strip_suffix(end);
        rest.filter(|rest| rest.ends_with("email") || rest.ends_with("phone"))
            .unwrap_or(field)
    });
    let one = field.strip_suffix('s').unwrap_or(field);
    PEOPLE.iter().any(|name| *name == field || *name == one)
        || one.ends_with("email")
        || one.ends_with("phone")
}

fn is_money(name: Option<&str>) -> bool {
    let words = name.map(word_parts).unwrap_or_default();
    words.iter().any(|word| MONEY.contains(&word.as_str()))
}

/// The first mail address in `text`.
fn first_mail(text: &str) -> Option<Address> {
    let mut found = addresses_in(text).into_iter();
    found.find(|address| address.kind == AddressKind::Mail)
}

fn is_mail(fields: &Map<String, Value>) -> bool {
    let is_part = |name: &String| OF_A_MAIL.contains(&plain(name).as_str());
    fields.keys().any(is_part)
}

fn is_sender(name: &str) -> bool {
    matches!(plain(name).as_str(), "from" | "sender")
}

/// Who sent the mail that `fields` are of, when they say so.
fn mail_of(fields: &Map<String, Value>) -> Option<Mail> {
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
fn head_of(text: &str) -> Option<Vec<(String, String)>> {
    let mut head: Vec<(String, String)> = Vec::new();
    for line in text.trim_start().lines() {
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
        head.push((plain(name), value.to_string()));
    }
    let says_who = head
        .iter()
        .any(|(name, _)| matches!(name.as_str(), "from" | "sender"));
    (says_who && head.len() > 1).then_some(head)
}

/// Whether `text` is a file packed as text. No address is in one.
fn is_packed(text: &str) -> bool {
    let data = text.strip_prefix("data:");
    let data = data.and_then(|data| data.split_once("base64,"));
    let packed = data.map_or(text, |(_, packed)| packed);
    let is_sign = |c: u8| c.is_ascii_alphanumeric() || b"+/=-_".contains(&c);
    packed.len() > 4_096 && packed.bytes().all(is_sign)
}

/// Each text in `value`, and each number as one.
fn each_text(value: &Value, hear: &mut impl FnMut(&str)) {
    match value {
        Value::String(text) => hear(text),
        Value::Number(number) => hear(&number.to_string()),
        Value::Array(values) => values.iter().for_each(|value| each_text(value, hear)),
        Value::Object(values) => values.values().for_each(|value| each_text(value, hear)),
        Value::Bool(_) | Value::Null => {}
    }
}

#[cfg(test)]
#[path = "heard_tests.rs"]
mod tests;
