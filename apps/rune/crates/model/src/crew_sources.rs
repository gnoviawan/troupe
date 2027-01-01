//! The files of the crew that are asked for by ids and never by a path: one of a group, one a
//! teammate made, and one that a waiting request would send. Each has a key, under which this device
//! reads its bytes and keeps its picture, and which is no path of anybody's computer.

use crate::chat_media::{ChatImage, ImageSource};
use crate::crew_group_files;

const MADE: &str = "crew-made:";
const ASKED: &str = "crew-asked:";
/// Stands in the key of a row that is a file itself.
const WHOLE: &str = "-";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Group {
        group: String,
        file: String,
    },
    /// A row under an answer, or the file `item` of a row that stands for many. `mark` stands for the
    /// very bytes, so another mark is another key.
    Made {
        id: String,
        mark: String,
        item: Option<u32>,
    },
    /// A file of the request `request`, for as long as that waits. Its id never changes what it shows.
    Asked {
        request: String,
        file: String,
    },
}

impl Source {
    /// What its bytes are read and kept under on this device.
    #[must_use]
    pub fn key(&self) -> String {
        match self {
            Self::Group { group, file } => crew_group_files::key(group, file),
            Self::Made { id, mark, item } => {
                let item = item.map_or_else(|| WHOLE.to_owned(), |item| item.to_string());
                format!("{MADE}{id}/{item}/{mark}")
            }
            Self::Asked { request, file } => format!("{ASKED}{request}/{file}"),
        }
    }

    /// The file a [`Source::key`] names. None for a path and for every other key.
    #[must_use]
    pub fn of_key(key: &str) -> Option<Self> {
        if let Some(rest) = key.strip_prefix(MADE) {
            let mut parts = rest.splitn(3, '/');
            let (id, item, mark) = (parts.next()?, parts.next()?, parts.next()?);
            let item = if item == WHOLE { None } else { Some(item.parse().ok()?) };
            return (!id.is_empty() && !mark.is_empty()).then(|| Self::Made { id: id.to_owned(), mark: mark.to_owned(), item });
        }
        if let Some(rest) = key.strip_prefix(ASKED) {
            // The host makes up the id of the file, and that of a request is an app's own.
            let (request, file) = rest.rsplit_once('/')?;
            return (!request.is_empty() && !file.is_empty()).then(|| Self::Asked { request: request.to_owned(), file: file.to_owned() });
        }
        crew_group_files::of_key(key).map(|(group, file)| Self::Group { group: group.to_owned(), file: file.to_owned() })
    }

    /// Its route under `/fs/` with its query, whose values `encoded` makes fit for one.
    #[must_use]
    pub fn route(&self, encoded: impl Fn(&str) -> String) -> String {
        match self {
            Self::Group { group, file } => format!("group-file?group={}&file={}", encoded(group), encoded(file)),
            Self::Made { id, mark, item } => {
                let item = item.map(|item| format!("&item={item}")).unwrap_or_default();
                format!("made-file?id={}{item}&mark={}", encoded(id), encoded(mark))
            }
            Self::Asked { request, file } => format!("request-file?request={}&file={}", encoded(request), encoded(file)),
        }
    }

    /// Whether `other` is the same file, also when it has changed since.
    #[must_use]
    pub fn is_same_file(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Made { id, item, .. }, Self::Made { id: other, item: of, .. }) => id == other && item == of,
            _ => self == other,
        }
    }

    /// Its picture, as the chats' picture store and viewer take one.
    #[must_use]
    pub fn image(&self, name: &str) -> ChatImage {
        ChatImage { name: name.to_owned(), source: ImageSource::File(self.key()) }
    }
}

#[cfg(test)]
#[path = "crew_sources_tests.rs"]
mod tests;
