//! Which files a call names, by its arguments alone. Nothing is opened here.

use std::collections::HashSet;

use serde_json::Value;
use troupe_crew_words::files::{holds_a_picture, holds_bytes, holds_media, named, uploaded};
use troupe_crew_words::request_words::sends_or_posts;

use crate::crew::check::goes_to_somebody;
use crate::crew::tool_name::{comments, word_parts};

/// How deep a call is read. JSON in a text counts as one level more.
const DEEPEST: usize = 16;
/// Endings of pictures and PDFs, also of pictures that the host cannot show.
const PICTURES: [&str; 15] = [
    "avif", "bmp", "gif", "heic", "heif", "ico", "jfif", "jpeg", "jpg", "pdf", "png", "svg", "tif",
    "tiff", "webp",
];

/// A file that a call names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Wanted {
    /// Its name as the call has it, or the number of an upload.
    pub(super) name: String,
    /// The paths and addresses that the call has with it and that the name does
    /// not tell.
    pub(super) beside: Vec<String>,
    pub(super) place: Place,
    /// By its name and its field it is a picture or a PDF. The person is told
    /// when such a one cannot be shown.
    pub(super) is_picture: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Place {
    /// A path, or a "file://" address.
    Disk(String),
    Internet(String),
    /// The call has the file itself, only its name, or the number of an upload.
    Unknown,
}

/// The files that go along with a call of `tool_name`, each once and in the
/// order of the call. None for a call that neither sends nor posts.
pub(super) fn files_in(tool_name: &str, arguments: &Value) -> Vec<Wanted> {
    if !sends_or_posts(tool_name) && !goes_to_somebody(tool_name, arguments) {
        return Vec::new();
    }
    let mut reader = Reader {
        comments: comments(tool_name),
        ..Reader::default()
    };
    reader.read("arguments", arguments, 0);
    reader.files
}

#[derive(Default)]
struct Reader {
    files: Vec<Wanted>,
    seen: HashSet<String>,
    /// A path or a number then says what the comment is about.
    comments: bool,
}

impl Reader {
    fn read(&mut self, key: &str, value: &Value, depth: usize) {
        if depth > DEEPEST {
            return;
        }
        match value {
            Value::Array(items) => {
                for item in items {
                    self.read(key, item, depth + 1);
                }
            }
            Value::Object(fields) => {
                self.note(key, value);
                for (key, value) in fields {
                    self.read(key, value, depth + 1);
                }
            }
            Value::String(text) => match unpacked(text) {
                Some(value) => self.read(key, &value, depth + 1),
                None => self.note(key, value),
            },
            _ => self.note(key, value),
        }
    }

    fn note(&mut self, key: &str, value: &Value) {
        let is_about = word_parts(key).concat().starts_with("file");
        if self.comments && is_about {
            return;
        }
        let upload = || uploaded(key, value).filter(|_| !self.comments);
        let unknown = |name: String| Wanted {
            name,
            beside: Vec::new(),
            place: Place::Unknown,
            is_picture: true,
        };
        // Two are one only when the call says so.
        let (wanted, known) = if let Some(file) = named(key, value) {
            let at = file.place;
            let known = at.map(|at| format!("{at}\n{}", file.beside.join("\n")));
            let wanted = Wanted {
                name: file.name.to_string(),
                beside: file.beside.iter().map(|at| (*at).to_string()).collect(),
                place: at.map_or(Place::Unknown, place_of),
                is_picture: is_picture(key, file.name),
            };
            (wanted, known)
        } else if let Some(name) = upload() {
            (unknown(name.clone()), Some(name))
        } else if holds_bytes(key, value) {
            (unknown("picture".to_string()), None)
        } else {
            return;
        };
        if known.is_none_or(|known| self.seen.insert(known)) {
            self.files.push(wanted);
        }
    }
}

fn place_of(place: &str) -> Place {
    match place.split_once("://") {
        None => Place::Disk(place.to_string()),
        Some((scheme, _)) => match scheme.to_ascii_lowercase().as_str() {
            "file" => Place::Disk(place.to_string()),
            "http" | "https" => Place::Internet(place.to_string()),
            _ => Place::Unknown,
        },
    }
}

/// The object or list that `text` holds as JSON.
fn unpacked(text: &str) -> Option<Value> {
    let is_json = text.trim_start().starts_with(['{', '[']);
    let value = is_json.then(|| serde_json::from_str::<Value>(text).ok());
    value.flatten()
}

fn is_picture(key: &str, name: &str) -> bool {
    match ending(name) {
        Some(ending) => PICTURES.contains(&ending.as_str()) || holds_a_picture(key),
        None => holds_media(key),
    }
}

/// How the file `name` ends, which may be an address with a question behind it.
pub(super) fn ending(name: &str) -> Option<String> {
    let name = if name.contains("://") {
        name.split(['?', '#']).next().unwrap_or_default()
    } else {
        name
    };
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let (stem, ending) = last.rsplit_once('.')?;
    let is_one = !stem.is_empty()
        && (1..=5).contains(&ending.len())
        && ending.bytes().all(|b| b.is_ascii_alphanumeric());
    is_one.then(|| ending.to_ascii_lowercase())
}

#[cfg(test)]
#[path = "call_tests.rs"]
mod tests;
