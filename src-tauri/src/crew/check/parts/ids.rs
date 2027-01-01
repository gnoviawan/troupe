//! The ids in a call that is to send something. Whoever has only its words before
//! them reads "Budi" beside "To", and not that the call goes to the talk with the
//! id next to it.
//!
//! In doubt it is an id: too few of these calls get a yes on a phone, rather than
//! one too many.

use serde_json::{Map, Value};

use super::field::{is_talk, Field};
use super::seen::is_somebody;
use super::{forms, unpacked, DEEPEST, NAMES};
use crate::crew::tool_name::{holds, word_parts};

/// How the name of an id ends, also with one more "s".
const ENDINGS: [&str; 4] = ["id", "key", "ref", "uuid"];
/// What a name is made of that says which thread or message is answered.
const OF_AN_ANSWER: [&str; 21] = [
    "email",
    "gmail",
    "id",
    "in",
    "inreplyto",
    "key",
    "mail",
    "message",
    "msg",
    "parent",
    "ref",
    "reference",
    "reply",
    "replyto",
    "root",
    "thread",
    "to",
    "ts",
    "uid",
    "uuid",
    "with",
];
/// One of these is in such a name.
const ANSWERS: [&str; 5] = ["inreplyto", "reference", "reply", "replyto", "thread"];
/// Names for the message itself. Its id is that of the answered one in a call
/// whose own name says that it answers.
const MESSAGE: [&str; 4] = ["email", "mail", "message", "msg"];
/// Fields for words that somebody writes, by their whole name. A number there is
/// one that is read.
const WRITTEN: [&str; 19] = [
    "body",
    "bodyhtml",
    "bodytext",
    "caption",
    "comment",
    "content",
    "emailbody",
    "emailsubject",
    "html",
    "htmlbody",
    "message",
    "messagebody",
    "messagetext",
    "pesan",
    "plaintext",
    "subject",
    "text",
    "textbody",
    "title",
];
/// Have letters and digits, and everybody knows them.
const NO_TOKENS: [&str; 2] = ["utf-8", "utf8"];
/// Shorter ones with letters and digits are words: "v2" and "A4".
const SHORTEST_TOKEN: usize = 5;
/// The same for one of capitals alone, and for one of the signs of a hash.
const SHORTEST_OF_ONE_SORT: usize = 8;

/// What in a call nobody reads who has only its words before them.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(in crate::crew) struct Ids {
    /// It goes to a channel, a chat or a group that only the app knows by name.
    pub to_talk: bool,
    /// Another one, of whatever it is.
    pub others: bool,
}

/// The ids in `arguments` of a call of `tool_name`. Not among them are the thread
/// and the message that it answers, and "me" for the account it goes from.
pub(in crate::crew) fn ids_in(tool_name: &str, arguments: &Map<String, Value>) -> Ids {
    let mut look = Look {
        answers: word_parts(tool_name).iter().any(|part| part == "reply"),
        found: Ids::default(),
    };
    let top = At {
        name: "",
        field: Field::Words,
        in_talk: false,
        is_id: false,
        is_answered: false,
    };
    // One AI sends the names of the app and of the tool along.
    let is_wrapped = arguments.contains_key("arguments") && arguments.contains_key("tool");
    let is_own = |key: &str| !(is_wrapped && matches!(key, "server" | "tool"));
    for (key, value) in arguments.iter().filter(|(key, _)| is_own(key)) {
        look.value(value, look.below(top, key), 1);
    }
    look.found
}

/// Where a value stands.
#[derive(Clone, Copy)]
struct At<'a> {
    name: &'a str,
    field: Field,
    in_talk: bool,
    is_id: bool,
    /// It is the thread or the message that is answered.
    is_answered: bool,
}

struct Look {
    /// The call answers something.
    answers: bool,
    found: Ids,
}

impl Look {
    fn below<'a>(&self, outer: At, name: &'a str) -> At<'a> {
        let its_talk = is_talk(name);
        let is_answered = !its_talk && self.is_answered(name, outer.is_answered);
        At {
            name,
            field: Field::of(name, outer.field),
            in_talk: outer.in_talk || its_talk,
            is_id: outer.is_id || is_id_by_name(name),
            is_answered,
        }
    }

    /// `is_inside` an object for what is answered: `{thread: {id}}`.
    fn is_answered(&self, name: &str, is_inside: bool) -> bool {
        let parts = word_parts(name);
        let has = |words: &[&str]| parts.iter().any(|part| holds(words, part));
        let is_id = is_id_by_name(name);
        let is_its_id = is_inside && parts.len() == 1;
        let is_of_message = (self.answers || is_inside) && has(&MESSAGE);
        let is_all = parts.iter().all(|part| holds(&OF_AN_ANSWER, part));
        is_all && (has(&ANSWERS) || (is_id && (is_its_id || is_of_message)))
    }

    fn value(&mut self, value: &Value, at: At, depth: usize) {
        if depth > DEEPEST {
            self.found.others = true;
            return;
        }
        match value {
            Value::Null | Value::Bool(_) => {}
            Value::Object(map) => self.map(map, at, depth),
            Value::Array(list) => list.iter().for_each(|one| self.value(one, at, depth + 1)),
            Value::Number(number) => self.leaf(&number.to_string(), at, true),
            Value::String(text) => match unpacked(text) {
                Some(value) => self.value(&value, at, depth + 1),
                None => self.leaf(text.trim(), at, false),
            },
        }
    }

    fn map(&mut self, map: &Map<String, Value>, outer: At, depth: usize) {
        // `{name: "channel", value: "C0123456789"}` is a field too.
        let is_name = |key: &str| NAMES.iter().any(|name| key.eq_ignore_ascii_case(name));
        let is_value = |key: &str| key.eq_ignore_ascii_case("value");
        let has_value = map.keys().any(|key| is_value(key));
        let mut names = map.iter().filter(|(key, _)| has_value && is_name(key));
        let line = names.find_map(|(_, name)| name.as_str());
        for (key, value) in map {
            let mut at = match line.filter(|_| is_value(key)) {
                Some(name) => self.below(outer, name),
                None => self.below(outer, key),
            };
            if line.is_some() && is_name(key) {
                at.is_id = outer.is_id;
            }
            self.value(value, at, depth + 1);
        }
    }

    fn leaf(&mut self, text: &str, at: At, is_number: bool) {
        let name = word_parts(at.name).concat();
        let is_written = !is_number && WRITTEN.contains(&name.as_str());
        let is_me = name == "userid" && text == "me";
        if text.is_empty() || at.is_answered || is_written || is_me {
            return;
        }
        if is_somebody(text, at.field) {
            // "Budi, U1234567890": a name, and an id that goes along with it.
            let mut entries = text.split([',', ';', '\n']);
            self.found.others |= entries.any(|one| {
                let is_id = !is_somebody(one, at.field) && is_unreadable(one);
                is_id || one.split_whitespace().any(is_mixed)
            });
            return;
        }
        let is_id = at.is_id || is_number || is_unreadable(text);
        if at.in_talk {
            self.found.to_talk |= is_id || text.starts_with(['#', '!']) || is_of_talk(text);
        } else {
            self.found.others |= is_id || word_parts(at.name).iter().any(|part| part == "webhook");
        }
    }
}

/// "channelId", "api_key", "ref" and "user_ids_2".
fn is_id_by_name(name: &str) -> bool {
    let parts = word_parts(name);
    let is_word = |part: &&String| !part.chars().all(char::is_numeric);
    let last = parts.iter().rfind(is_word);
    last.is_some_and(|last| {
        let one = last.strip_suffix('s').unwrap_or(last);
        ENDINGS.iter().any(|ending| one.ends_with(ending))
    })
}

/// "spaces/AAAAMpdlehY", also without what stands before the "/". Such an id
/// needs no digit, so only the field tells it from a name like "WhatsApp".
fn is_of_talk(text: &str) -> bool {
    let is_word = !text.contains(char::is_whitespace);
    let capitals = text.chars().filter(char::is_ascii_uppercase).count();
    let is_code = capitals > 2 && text.contains(|c: char| c.is_ascii_lowercase());
    is_word && (text.contains('/') || is_code)
}

/// Whether nothing in `text` is a word.
fn is_unreadable(text: &str) -> bool {
    if forms::is_date(text) {
        return false;
    }
    let is_between = |c: char| c.is_whitespace() || matches!(c, ',' | ';' | '|');
    let mut words = text.split(is_between).filter(|word| !word.is_empty());
    let mut all = words.clone();
    words.next().is_some() && all.all(|word| is_number(word) || is_token(word))
}

/// "4412", "1734567890.123456" and "123-456-789", but no "+62 812", which is a
/// phone, and no date.
fn is_number(word: &str) -> bool {
    let digits = word.chars().filter(char::is_ascii_digit).count();
    let others = word.chars().filter(|c| !c.is_ascii_digit()).count();
    let is_between = |c: char| c.is_ascii_digit() || matches!(c, '-' | '_' | '.' | '/');
    let is_short = digits < SHORTEST_TOKEN && others > 1;
    digits > 0 && word.chars().all(is_between) && !is_short && !forms::is_date(word)
}

fn is_token(word: &str) -> bool {
    let is_capital = |c: char| c.is_ascii_uppercase();
    let is_long = word.len() >= SHORTEST_OF_ONE_SORT;
    let pairs = word.chars().zip(word.chars().skip(1));
    let bumps = pairs.filter(|(a, b)| a.is_lowercase() && b.is_uppercase());
    is_mixed(word)
        || (is_long && word.chars().all(is_capital))
        || (is_long && word.chars().all(|c| c.is_ascii_hexdigit()))
        || (is_long && bumps.count() > 2)
}

/// Whether `word` has letters and digits, as "U1234567890" has, and is no
/// address, no link and no time.
fn is_mixed(word: &str) -> bool {
    if word.contains("://") || is_time(word) {
        return false;
    }
    // "whatsapp:+6281211112222"
    let word = word.rsplit(':').next().unwrap_or(word);
    let word = word.trim_matches(|c: char| !c.is_alphanumeric());
    let has_both = word.contains(char::is_numeric) && word.contains(char::is_alphabetic);
    if !has_both || word.chars().count() < SHORTEST_TOKEN {
        return false;
    }
    let is_address = word.contains('@') && !forms::people(word, None).all.is_empty();
    let is_known = NO_TOKENS.iter().any(|one| word.eq_ignore_ascii_case(one));
    !is_address && !is_known
}

/// "2026-12-29T10:00:00Z".
fn is_time(word: &str) -> bool {
    let is_clock = |clock: &str| {
        let clock = clock.trim_end_matches(['Z', 'z']);
        clock.contains(':')
            && clock
                .chars()
                .all(|c| c.is_ascii_digit() || ":.+-".contains(c))
    };
    word.split_once(['T', 't'])
        .is_some_and(|(day, clock)| forms::is_date(day) && is_clock(clock))
}

#[cfg(test)]
#[path = "ids_tests.rs"]
mod tests;
