//! The names of the fields of a call. The member writes them, and they stand on
//! the card in front of what is in them, as words of Troupe do.

use serde_json::{Map, Value};

use super::{unpacked, DEEPEST, NAMES};
use crate::crew::check::sounds_like_troupe;

/// Whether every name in `arguments`, also in what is packed as text, is made of
/// plain signs and says nothing for Troupe. In doubt it is not.
pub(in crate::crew) fn has_plain_labels(arguments: &Map<String, Value>) -> bool {
    all_plain(arguments, 0)
}

fn all_plain(map: &Map<String, Value>, depth: usize) -> bool {
    // `{name: "Seen by", value: "Dina"}`
    let is_name = |key: &str| NAMES.iter().any(|name| key.eq_ignore_ascii_case(name));
    let has_value = map.keys().any(|key| key.eq_ignore_ascii_case("value"));
    map.iter().all(|(key, value)| {
        let named = value.as_str().filter(|_| has_value && is_name(key));
        is_plain(key) && named.is_none_or(is_plain) && is_plain_inside(value, depth + 1)
    })
}

fn is_plain_inside(value: &Value, depth: usize) -> bool {
    if depth > DEEPEST {
        return false;
    }
    match value {
        Value::Object(map) => all_plain(map, depth),
        Value::Array(list) => list.iter().all(|one| is_plain_inside(one, depth + 1)),
        Value::String(text) => {
            unpacked(text).is_none_or(|value| is_plain_inside(&value, depth + 1))
        }
        _ => true,
    }
}

fn is_plain(name: &str) -> bool {
    let is_sign = |c: char| c.is_ascii_alphanumeric() || matches!(c, ' ' | '_' | '-' | '.');
    let says_something = name.contains(|c: char| c.is_ascii_alphanumeric());
    says_something && name.chars().all(is_sign) && !sounds_like_troupe(name)
}
