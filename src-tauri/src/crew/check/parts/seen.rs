//! What a person sees in a call who has only its words before them, as on a
//! phone: whether they stand there who gets it, and whether something goes
//! along that they do not see.
//!
//! In doubt nobody is seen, and something goes along.

use serde_json::{Map, Value};

use super::field::Field;
use super::{forms, unpacked, DEEPEST, MAX_TEXT, NAMES};
use crate::crew::tool_name::{holds, word_parts};

/// Words in the name of a field for something that is no text, whatever else
/// the name says: "attachment_ids", "imageUrl" and "voice_note".
const THINGS: [&str; 30] = [
    "animation",
    "asset",
    "attachment",
    "audio",
    "berkas",
    "blob",
    "clip",
    "document",
    "dokumen",
    "enclosure",
    "file",
    "foto",
    "gambar",
    "gif",
    "image",
    "img",
    "lampiran",
    "media",
    "movie",
    "pdf",
    "photo",
    "pic",
    "picture",
    "screenshot",
    "sticker",
    "thumbnail",
    "upload",
    "uploaded",
    "video",
    "voice",
];
/// How a path begins, in small letters.
const PATHS: [&str; 10] = [
    "/",
    "~/",
    "./",
    "../",
    "\\",
    "~\\",
    ".\\",
    "..\\",
    "$home",
    "%userprofile%",
];
/// More signs has no ending of a file.
const LONGEST_ENDING: usize = 5;

/// Whether a field of `arguments` for who gets it shows a name or an address.
/// The id of a channel, a chat, a thread or a message says that to nobody, and
/// `user_id` alone is the mailbox that it goes from.
pub(in crate::crew) fn shows_who(arguments: &Map<String, Value>) -> bool {
    who_in(arguments, Field::Words, 0)
}

fn who_in(map: &Map<String, Value>, outer: Field, depth: usize) -> bool {
    // `{name: "To", value: "Sari"}` is a field too.
    let is_name = |key: &str| NAMES.iter().any(|name| key.eq_ignore_ascii_case(name));
    let mut names = map.iter().filter(|(key, _)| is_name(key));
    let line = names.find_map(|(_, name)| Field::of_line(name.as_str()?));
    let is_inside = matches!(outer, Field::To { .. } | Field::InsideTo);
    let is_sender = |key: &str| !is_inside && word_parts(key).concat() == "userid";
    map.iter()
        .filter(|(key, _)| !is_sender(key))
        .any(|(key, value)| {
            let of_line = line.filter(|_| key.eq_ignore_ascii_case("value"));
            // `to: {name: "Sari"}`
            let is_theirs = matches!(outer, Field::To { by_name: true, .. }) && key == "name";
            let field = match of_line {
                Some(field) => field,
                None if is_theirs => outer,
                None => Field::of(key, outer),
            };
            who(value, field, depth + 1)
        })
}

fn who(value: &Value, field: Field, depth: usize) -> bool {
    if depth > DEEPEST {
        return false;
    }
    match value {
        Value::Object(map) => who_in(map, field, depth),
        Value::Array(list) => list.iter().any(|one| who(one, field, depth + 1)),
        Value::String(text) => match unpacked(text) {
            Some(value) => who(&value, field, depth + 1),
            None => is_somebody(text, field),
        },
        Value::Number(number) => is_somebody(&number.to_string(), field),
        Value::Null | Value::Bool(_) => false,
    }
}

pub(super) fn is_somebody(text: &str, field: Field) -> bool {
    let (by_id, by_name) = match field {
        Field::To { by_id, by_name, .. } => (by_id, by_name),
        Field::InsideTo => (false, false),
        _ => return false,
    };
    let text = forms::clean(&text[..forms::cut(text, MAX_TEXT)]);
    let text = forms::without_quotes(&text);
    let numbers = if by_id {
        forms::Numbers::NoIds
    } else {
        forms::Numbers::All
    };
    let has_address = !forms::people(&text, Some(numbers)).all.is_empty();
    has_address || (by_name && !forms::names(&text).is_empty())
}

/// Whether something goes along with the words in `arguments`: a file, by its
/// path, its address, its id or as it is.
pub(in crate::crew) fn has_more_than_words(arguments: &Map<String, Value>) -> bool {
    more_in(arguments, false, 0)
}

fn more_in(map: &Map<String, Value>, is_thing: bool, depth: usize) -> bool {
    let is_more =
        |(key, value): (&String, &Value)| more(value, is_thing || holds_thing(key), depth + 1);
    map.iter().any(is_more)
}

fn more(value: &Value, is_thing: bool, depth: usize) -> bool {
    if depth > DEEPEST {
        return true;
    }
    match value {
        Value::Null => false,
        Value::Bool(is_so) => is_thing && *is_so,
        Value::Number(_) => is_thing,
        Value::String(text) => {
            let packed = || unpacked(text).is_some_and(|value| more(&value, false, depth + 1));
            !text.trim().is_empty() && (is_thing || is_file(text) || packed())
        }
        Value::Array(list) => list.iter().any(|one| more(one, is_thing, depth + 1)),
        Value::Object(map) => more_in(map, is_thing, depth),
    }
}

fn holds_thing(key: &str) -> bool {
    let is_thing = |part: &String| holds(&THINGS, part);
    matches!(Field::of(key, Field::Words), Field::Files) || word_parts(key).iter().any(is_thing)
}

/// Whether `text` is the path of a file on a computer, or has a whole file or
/// the address of one here in it.
fn is_file(text: &str) -> bool {
    let text = text.trim().to_lowercase();
    if text.contains("file://") || text.split("data:").skip(1).any(is_data) {
        return true;
    }
    let is_line = !text.contains(['\n', '\r']);
    // "@/home/dina/orders.pdf"
    is_line && is_path(text.trim_start_matches('@'))
}

/// Whether `after` stands behind the "data:" of a whole file: "image/png;…".
fn is_data(after: &str) -> bool {
    let sort = after.split([';', ',']).next().unwrap_or_default();
    let is_word = |c: char| c.is_ascii_alphanumeric() || "/+-._".contains(c);
    let is_sort = sort.is_empty() || sort.contains('/');
    is_sort && after.len() > sort.len() && sort.chars().all(is_word)
}

fn is_path(text: &str) -> bool {
    let mut signs = text.chars();
    let has_drive = signs.next().is_some_and(|c| c.is_ascii_alphabetic())
        && signs.next() == Some(':')
        && matches!(signs.next(), Some('/' | '\\'));
    if has_drive || PATHS.iter().any(|begin| text.starts_with(begin)) {
        return true;
    }
    // "orders/december.pdf", but neither "text/html" nor a whole address.
    let is_one = !text.contains(char::is_whitespace) && !text.contains("://");
    let name = text.rsplit_once(['/', '\\']).filter(|_| is_one);
    let ending = name.and_then(|(_, name)| name.rsplit_once('.'));
    ending.is_some_and(|(stem, ending)| {
        !stem.is_empty()
            && (1..=LONGEST_ENDING).contains(&ending.len())
            && ending.chars().all(|c| c.is_ascii_alphanumeric())
            && ending.contains(|c: char| c.is_ascii_alphabetic())
    })
}

#[cfg(test)]
#[path = "seen_tests.rs"]
mod tests;
