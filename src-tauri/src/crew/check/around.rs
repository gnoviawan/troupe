//! What a call has around its words: where it goes and all else it says. Two
//! calls can be compared by it later, and nobody can read an address from it.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use serde_json::{Map, Value};
use troupe_crew_words::files::{holds_bytes, named, uploaded};

use super::Parts;

/// Of one call, as long as the host runs.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::crew) struct Around {
    /// Who and what it goes to, as [`Parts`] has them.
    to: u64,
    /// The call says so itself. A public post often does not.
    is_told: bool,
    /// All of it but the words, and the same without the files too.
    rest: u64,
    without_files: u64,
}

/// Never what it was made of.
impl std::fmt::Debug for Around {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("[around the words]")
    }
}

impl Around {
    /// `words` is the text of the message among the `arguments`.
    pub(super) fn of(parts: &Parts, arguments: &Value, words: Option<&str>) -> Self {
        let accounts = parts.accounts.iter().filter(|_| parts.pays);
        let mut people: Vec<(_, &str)> = parts
            .to
            .iter()
            .chain(accounts)
            .map(|one| (one.kind, one.key.as_str()))
            .collect();
        people.sort_unstable_by_key(|(kind, key)| (*kind as u8, *key));
        let mut places: Vec<&str> = parts.places.iter().map(String::as_str).collect();
        places.sort_unstable();
        let mut to = DefaultHasher::new();
        (&people, &places).hash(&mut to);
        let rest = |has_files| {
            let mut hasher = DefaultHasher::new();
            let mut rest = Rest {
                words,
                has_files,
                hasher: &mut hasher,
            };
            rest.add("arguments", arguments);
            hasher.finish()
        };
        Self {
            to: to.finish(),
            is_told: !people.is_empty() || !places.is_empty(),
            rest: rest(true),
            without_files: rest(false),
        }
    }

    /// Whether both go to the same place, and it is known to be one. For a call
    /// that does not say where it goes, any field may do so in words the host
    /// does not know, unless it `follows` the other for certain.
    pub(in crate::crew) fn is_same_place(&self, other: &Self, follows: bool) -> bool {
        self.to == other.to
            && (self.is_told || follows || self.without_files == other.without_files)
    }

    /// Whether nothing but the words can differ.
    pub(in crate::crew) fn is_same_rest(&self, other: &Self) -> bool {
        self.rest == other.rest
    }
}

struct Rest<'a> {
    words: Option<&'a str>,
    has_files: bool,
    hasher: &'a mut DefaultHasher,
}

impl Rest<'_> {
    fn add(&mut self, key: &str, value: &Value) {
        match value {
            Value::Object(map) => self.add_fields(map),
            Value::Array(items) => {
                (1_u8, items.len()).hash(self.hasher);
                for item in items {
                    self.add(key, item);
                }
            }
            Value::String(text) if Some(text.as_str()) == self.words => 2_u8.hash(self.hasher),
            Value::String(text) => (3_u8, text).hash(self.hasher),
            _ => (4_u8, value.to_string()).hash(self.hasher),
        }
    }

    /// In whatever order the agent wrote them, and without those that say
    /// nothing.
    fn add_fields(&mut self, map: &Map<String, Value>) {
        let has_files = self.has_files;
        let mut fields: Vec<(&String, &Value)> = map
            .iter()
            .filter(|(key, value)| !is_empty(value) && (has_files || !is_file(key, value)))
            .collect();
        fields.sort_unstable_by_key(|(key, _)| *key);
        (5_u8, fields.len()).hash(self.hasher);
        for (key, value) in fields {
            key.hash(self.hasher);
            self.add(key, value);
        }
    }
}

fn is_empty(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(text) => text.trim().is_empty(),
        Value::Array(items) => items.is_empty(),
        Value::Object(map) => map.is_empty(),
        Value::Bool(_) | Value::Number(_) => false,
    }
}

fn is_file(key: &str, value: &Value) -> bool {
    if let Value::Array(items) = value {
        return items.iter().all(|item| is_file(key, item));
    }
    named(key, value).is_some() || uploaded(key, value).is_some() || holds_bytes(key, value)
}

#[cfg(test)]
#[path = "around_tests.rs"]
mod tests;
