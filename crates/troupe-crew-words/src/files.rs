//! Which fields of a call name files that go along with a message or a post. The card says their
//! names and the host looks at them, so both ask here.

use serde_json::{Map, Value};

/// What a field with files is called. Each may also end in "s", "path", "paths", "url" or "urls":
/// "image", "image_path" and "imageUrls" are three of them. Nothing else may stand in the name, so
/// "image_prompt" and "media_type" are none.
const FILE_FIELDS: [&str; 8] = ["attachment", "file", "image", "media", "photo", "picture", "thumbnail", "video"];
/// Those that hold a picture, whatever the file is called.
const PICTURE_FIELDS: [&str; 4] = ["image", "photo", "picture", "thumbnail"];

/// Where an app has the name of a file, and where its path or address.
const NAMES: [&str; 3] = ["filename", "file_name", "name"];
const PLACES: [&str; 5] = ["path", "file_path", "filePath", "url", "uri"];
/// The same, when what stands there looks like one.
const MAYBE_PLACES: [&str; 3] = ["src", "source", "href"];
/// With one of these the call has the file itself, and with a text in [`CONTENT`].
const BYTES: [&str; 9] =
    ["data", "base64", "content_base64", "contentBase64", "content_bytes", "contentBytes", "bytes", "blob", "buffer"];
const CONTENT: &str = "content";

/// How the files end that a field for media may name in the middle of words.
const MEDIA_ENDINGS: [&str; 21] = [
    "avi", "avif", "bmp", "gif", "heic", "heif", "ico", "jfif", "jpeg", "jpg", "m4v", "mkv", "mov", "mp4", "pdf",
    "png", "svg", "tif", "tiff", "webm", "webp",
];
/// Nobody calls a file so, in bytes. It is a text without a line break.
const LONGEST: usize = 1024;
/// A shorter number may be a count or a yes.
const SHORTEST_UPLOAD: usize = 6;

/// One file that a call names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named<'a> {
    /// A path's last part, the name an app gives its file, or an address as it is.
    pub name: &'a str,
    /// Its path or address, as the call has it. None when nobody can tell what goes out by looking
    /// there: there is only a name, the call has the file itself, or it names more than one place.
    pub place: Option<&'a str>,
    /// The paths and addresses that the call has with it and that `name` does not tell. Which of
    /// them an app takes is up to the app.
    pub beside: Vec<&'a str>,
}

impl Named<'_> {
    /// Its name, and what else the call says of it: "menu.png (https://kopiarunika.example/a.png)".
    #[must_use]
    pub fn says(&self) -> String {
        if self.beside.is_empty() { self.name.to_owned() } else { format!("{} ({})", self.name, self.beside.join(", ")) }
    }
}

/// The field of [`FILE_FIELDS`] that `key` is, and what stands behind it.
fn split(key: &str) -> Option<(&'static str, String)> {
    let key: String = key.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect();
    let thing = FILE_FIELDS.into_iter().find(|thing| key.starts_with(thing))?;
    Some((thing, key[thing.len()..].to_owned()))
}

/// Whether `key` holds files by its name alone. "image" and "media" may also hold words: Some(false).
fn holds_files(key: &str) -> Option<bool> {
    let (thing, rest) = split(key)?;
    match rest.as_str() {
        "path" | "paths" | "url" | "urls" => Some(true),
        "" | "s" => Some(matches!(thing, "attachment" | "file")),
        _ => None,
    }
}

/// Whether what `key` holds is a picture, whatever it is called.
#[must_use]
pub fn holds_a_picture(key: &str) -> bool {
    split(key).is_some_and(|(thing, _)| PICTURE_FIELDS.contains(&thing))
}

/// Whether `key` holds pictures or films, and not any file.
#[must_use]
pub fn holds_media(key: &str) -> bool {
    split(key).is_some_and(|(thing, _)| !matches!(thing, "attachment" | "file"))
}

/// The file that `value` names, which is one of those in the field `key`. None for every other
/// field, and when it holds something else than a file, such as words about a picture.
#[must_use]
pub fn named<'a>(key: &str, value: &'a Value) -> Option<Named<'a>> {
    let is_sure = holds_files(key)?;
    match value {
        Value::String(words) => {
            let words = words.trim();
            let name = last_part(words).filter(|_| names_a_file(words, is_sure))?;
            Some(Named { name, place: Some(words), beside: Vec::new() })
        }
        Value::Object(map) => {
            let text = |key: &&str| map.get(*key).and_then(Value::as_str).map(str::trim).filter(|words| !words.is_empty());
            let places = PLACES.iter().filter_map(text).filter(|words| names_a_file(words, is_sure));
            let maybe = MAYBE_PLACES.iter().filter_map(text).filter(|words| names_a_file(words, false));
            let mut all: Vec<&str> = Vec::new();
            for place in places.chain(maybe) {
                if !all.contains(&place) {
                    all.push(place);
                }
            }
            let place = all.first().copied();
            let is_one = all.len() == 1 && !has_bytes(map);
            let name = NAMES.iter().find_map(text);
            // Without a place only the name can say that this is a file.
            let is_file = place.is_some() || names_a_file(name?, is_sure);
            let name = name.or(place).filter(|name| is_file && names_a_file(name, true));
            let name = last_part(name?)?;
            for (_, value) in map.iter().filter(|(key, _)| !NAMES.contains(&key.as_str())) {
                add_addresses(value, &mut all);
            }
            let is_told = all.len() < 2 && all.first().is_none_or(|only| last_part(only) == Some(name));
            all.retain(|one| !is_told && *one != name);
            Some(Named { name, place: place.filter(|_| is_one), beside: all })
        }
        _ => None,
    }
}

/// Whether the call has the file itself in `map`, which may be another one than what lies at a place.
fn has_bytes(map: &Map<String, Value>) -> bool {
    let is_text = |value: &Value| value.as_str().is_some_and(|text| !text.trim().is_empty());
    BYTES.iter().any(|key| map.get(*key).is_some_and(|bytes| !bytes.is_null()))
        || map.get(CONTENT).is_some_and(is_text)
        // A field for files in it is looked at by itself.
        || map.iter().filter(|(key, _)| holds_files(key).is_none()).any(|(_, value)| match value {
            Value::String(words) => is_data(words.trim()) || is_base64(words.trim()),
            Value::Object(map) => has_bytes(map),
            _ => false,
        })
}

/// Adds the paths and addresses in `value` to `all`, each once.
fn add_addresses<'a>(value: &'a Value, all: &mut Vec<&'a str>) {
    match value {
        Value::String(words) => {
            let words = words.trim();
            let is_address = names_a_file(words, false) && (words.contains("://") || is_path(words));
            if is_address && !all.contains(&words) {
                all.push(words);
            }
        }
        Value::Array(list) => list.iter().for_each(|value| add_addresses(value, all)),
        Value::Object(map) => map.values().for_each(|value| add_addresses(value, all)),
        _ => {}
    }
}

/// The number of a picture that was given to the app before. Nobody can tell from it what it shows.
#[must_use]
pub fn uploaded(key: &str, value: &Value) -> Option<String> {
    let (thing, rest) = split(key)?;
    if thing != "media" && !PICTURE_FIELDS.contains(&thing) {
        return None;
    }
    let id = match value {
        Value::Number(id) => id.to_string(),
        Value::String(id) => id.trim().to_owned(),
        _ => return None,
    };
    let is_number = id.len() >= SHORTEST_UPLOAD && id.bytes().all(|b| b.is_ascii_digit());
    let is_id = match rest.as_str() {
        "" | "s" => is_number,
        "id" | "ids" => !id.is_empty() && id.len() <= LONGEST && !id.contains(char::is_whitespace),
        _ => false,
    };
    is_id.then_some(id)
}

/// Whether the field `key` has a picture or a film itself, as text and without a name.
#[must_use]
pub fn holds_bytes(key: &str, value: &Value) -> bool {
    if holds_files(key).is_none() {
        return false;
    }
    match value {
        Value::String(words) => {
            let words = words.trim_start();
            let starts = |start: &str| words.get(..start.len()).is_some_and(|words| words.eq_ignore_ascii_case(start));
            ["data:image/", "data:video/", "data:application/pdf"].into_iter().any(starts)
                || (holds_media(key) && is_base64(words))
        }
        Value::Object(map) => holds_media(key) && has_bytes(map),
        _ => false,
    }
}

fn is_data(words: &str) -> bool {
    words.get(..5).is_some_and(|start| start.eq_ignore_ascii_case("data:"))
}

/// Whether `words` are a file written in letters, by their look and their length.
fn is_base64(words: &str) -> bool {
    words.len() > LONGEST && words.bytes().all(|b| b.is_ascii_alphanumeric() || b"+/=-_\r\n".contains(&b))
}

/// Whether `words` stand for a file and are none themselves. A field that `is_sure` to hold files is
/// believed, and any other only when they look like a path, an address or the name of a picture.
fn names_a_file(words: &str, is_sure: bool) -> bool {
    // Anything with a line in it is the file itself and not its name.
    if words.is_empty() || words.len() > LONGEST || words.contains(char::is_control) || is_data(words) {
        return false;
    }
    if let Some((scheme, _)) = words.split_once("://") {
        let is_scheme = !scheme.is_empty() && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c));
        let is_local = scheme.eq_ignore_ascii_case("file");
        return is_scheme && (is_local || !words.contains(char::is_whitespace));
    }
    is_sure || is_path(words) || ends_as_media(words)
}

fn is_path(words: &str) -> bool {
    let bytes = words.as_bytes();
    let has_drive = bytes.len() > 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && matches!(bytes[2], b'/' | b'\\');
    has_drive || ["/", "~/", "./", "../", "\\", "~\\", ".\\", "..\\"].iter().any(|start| words.starts_with(start))
}

fn ends_as_media(words: &str) -> bool {
    let ending = words.rsplit_once('.').filter(|(stem, _)| !stem.is_empty()).map(|(_, ending)| ending.to_ascii_lowercase());
    ending.is_some_and(|ending| MEDIA_ENDINGS.contains(&ending.as_str()))
}

/// The last part of a path, and an address as it is.
fn last_part(words: &str) -> Option<&str> {
    if words.contains("://") {
        return Some(words);
    }
    words.rsplit(['/', '\\']).find(|part| !part.is_empty())
}

#[cfg(test)]
#[path = "files_tests.rs"]
mod tests;
