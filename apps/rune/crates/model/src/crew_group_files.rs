//! The files of a group's messages: what the host says of them, where their bytes are read, and
//! the words around them.

use serde::Deserialize;

use crate::chat_media::{ChatImage, ImageSource};

/// The host's bound on the files of one message.
pub const MAX_FILES: usize = 8;
/// Starts the source key of a group's file, so that it is no path of anybody's computer.
const SCHEME: &str = "crew-file:";

/// More files were offered than one message takes.
pub const TOO_MANY: &str = "Up to 8 files can go with one message.";
/// A message is back in the box, and its files are not on this device any more.
pub const ADD_AGAIN: &str = "Its files are not here any more. Add them again to send them.";
/// Under a file that has no words to show.
pub const NOT_SHOWN: &str = "This file can't be shown here.";
pub const NOT_READ: &str = "This file can't be read right now.";
pub const SAVE: &str = "Save a copy";

/// A file as the host lists it with its message.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupFile {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub mime_type: String,
    #[serde(default)]
    pub size: usize,
}

impl GroupFile {
    /// The host calls a file a picture only when its bytes are one.
    #[must_use]
    pub fn is_picture(&self) -> bool {
        self.mime_type.starts_with("image/")
    }

    /// The picture as the chats' viewer takes it.
    #[must_use]
    pub fn image(&self, group: &str) -> ChatImage {
        ChatImage {
            name: self.name.clone(),
            source: ImageSource::File(key(group, &self.id)),
        }
    }
}

/// What a file's bytes are read and kept under on this device.
#[must_use]
pub fn key(group: &str, file: &str) -> String {
    format!("{SCHEME}{group}/{file}")
}

/// The group and the file a [`key`] names.
#[must_use]
pub fn of_key(key: &str) -> Option<(&str, &str)> {
    let (group, file) = key.strip_prefix(SCHEME)?.split_once('/')?;
    (!group.is_empty() && !file.is_empty()).then_some((group, file))
}

/// Under the box while the files go out: `done` of `all` are there.
#[must_use]
pub fn sending(done: usize, all: usize) -> String {
    match all {
        1 => "Sending your file".to_owned(),
        _ => format!("Sending file {} of {all}", (done + 1).min(all)),
    }
}

/// The file's words, when it has some that fit in the talk.
#[must_use]
pub fn words(bytes: &[u8]) -> Option<&str> {
    let is_short = bytes.len() <= crate::chat_media::MAX_INLINE_RESOURCE_TEXT;
    let words = std::str::from_utf8(bytes).ok().filter(|_| is_short)?;
    (!words.contains('\0')).then_some(words)
}

#[cfg(test)]
#[path = "crew_group_files_tests.rs"]
mod tests;
