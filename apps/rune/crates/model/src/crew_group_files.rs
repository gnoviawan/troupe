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
/// A message is back in the box, and its files are not on this device.
pub const ADD_AGAIN: &str = "Its files are not in this box. Add them again to send them.";
/// Under a file whose words are more than the talk shows.
pub const TOO_LONG: &str = "This file is too long to show here.";
/// Under a file that has no words to show.
pub const NOT_SHOWN: &str = "This file can't be shown here.";
pub const NOT_READ: &str = "This file can't be read right now.";
pub const SAVE: &str = "Save a copy";
/// Under the box while the link is down under files that go out.
pub const WAITS: &str = "No connection right now. Your files go on when it is back.";
/// Send, while files go out.
pub const STOP: &str = "Stop sending";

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

/// Under the box while the files go out: the one called `name`, which is number `at` of `all`, and
/// how much of them all is there. Only the message with the files makes it whole, so it never says
/// 100%.
#[must_use]
pub fn sending(name: &str, at: usize, all: usize, percent: usize) -> String {
    let what = if all == 1 { name.to_owned() } else { format!("{at} of {all}") };
    match percent {
        0 => format!("Sending {what}"),
        _ => format!("Sending {what}, {}%", percent.min(99)),
    }
}

/// Under the box while `over` more files are in it than one message takes, as when a message with
/// files is taken back into it.
#[must_use]
pub fn too_many(over: usize) -> String {
    format!("Up to {MAX_FILES} files can go with one message. Take {over} out to send it.")
}

/// "3 files", beside the words of a message that is back. None for a message without any.
#[must_use]
pub fn count(files: usize) -> Option<String> {
    match files {
        0 => None,
        1 => Some("1 file".to_owned()),
        n => Some(format!("{n} files")),
    }
}

/// The file's words, or what is said in their place: it has none, or more than fit in the talk.
pub fn words(bytes: &[u8]) -> Result<&str, &'static str> {
    let words = std::str::from_utf8(bytes).ok().filter(|words| !words.contains('\0')).ok_or(NOT_SHOWN)?;
    if words.len() > crate::chat_media::MAX_INLINE_RESOURCE_TEXT { Err(TOO_LONG) } else { Ok(words) }
}

#[cfg(test)]
#[path = "crew_group_files_tests.rs"]
mod tests;
