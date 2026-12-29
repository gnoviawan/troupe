//! What a file is: by its first bytes, and by its ending where those say nothing.

use std::ffi::OsStr;

use serde::Serialize;

use crate::crew::rooms::files::{clean_name, type_of};

/// How much of a file's start [`told`] wants.
pub const HEAD_BYTES: usize = 1_024;

/// The word clients get. What they call it is theirs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Pdf,
    Picture,
    /// SVG: a picture for people, and nothing to draw for a client.
    Drawing,
    Table,
    Document,
    Slides,
    Text,
    /// HTML.
    Page,
    Video,
    Sound,
    /// Files in one file.
    Packed,
    /// Opening it would run it.
    Program,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Told {
    pub kind: Kind,
    /// `false` when the ending promises something that is not in the file.
    pub fits: bool,
}

/// The endings of files that people open, their kind, and what [`shown`] may say
/// of their bytes. `Other` where it does not know all of them.
const ENDINGS: &[(&str, Kind, &[Kind])] = {
    use Kind::*;
    &[
        ("pdf", Pdf, &[Pdf]),
        ("png jpg jpeg gif webp", Picture, &[Picture]),
        ("bmp avif heic tif tiff psd", Picture, &[Picture, Other]),
        ("svg", Drawing, &[Text]),
        ("csv tsv", Table, &[Text]),
        ("xlsx xlsm ods numbers", Table, &[Packed, Document]),
        // Many a program writes a text and calls it so.
        ("xls", Table, &[Packed, Document, Text]),
        ("docx docm odt pages epub", Document, &[Packed, Document]),
        ("doc rtf", Document, &[Packed, Document, Text]),
        ("ppt pptx pptm odp key", Slides, &[Packed, Document]),
        ("txt md ics vcf", Text, &[Text]),
        ("html htm", Page, &[Text]),
        ("mp4 mov m4v webm mkv avi", Video, &[Video, Other]),
        ("mp3 m4a wav ogg flac aac", Sound, &[Sound, Video, Other]),
        ("zip gz tgz tar 7z rar", Packed, &[Packed, Other]),
    ]
};

/// Endings that make some computer run the file when it is opened.
const PROGRAMS: [&str; 30] = [
    "exe", "msi", "com", "scr", "bat", "cmd", "ps1", "vbs", "vbe", "js", "jse", "wsf", "hta",
    "reg", "lnk", "sh", "bash", "zsh", "command", "app", "dmg", "pkg", "deb", "rpm", "appimage",
    "desktop", "jar", "apk", "py", "pyw",
];

/// The ending of `name` in small letters, without marks that nobody sees.
fn ending(name: &str) -> Option<String> {
    Some(clean_name(name).rsplit_once('.')?.1.to_lowercase())
}

/// The kind that `ending` promises, and what the bytes may show then.
fn promised(ending: &str) -> Option<(Kind, &'static [Kind])> {
    let has = |endings: &str| endings.split(' ').any(|one| one == ending);
    let (_, kind, may_show) = ENDINGS.iter().find(|(endings, _, _)| has(endings))?;
    Some((*kind, *may_show))
}

/// Whether a file with this name is one that people open, by its ending alone.
pub fn is_for_people(name: &OsStr) -> bool {
    ending(&name.to_string_lossy()).is_some_and(|ending| promised(&ending).is_some())
}

/// What the file `name` is that begins with `head`, its first [`HEAD_BYTES`].
#[must_use]
pub fn told(name: &str, head: &[u8]) -> Told {
    let ending = ending(name).unwrap_or_default();
    let promised = promised(&ending);
    let shown = shown(head);
    // What runs in a shell is a text too, and opens as one when it is called so.
    let is_script = head.starts_with(b"#!") && promised.is_none();
    let (kind, fits) = match promised {
        _ if is_script || PROGRAMS.contains(&&*ending) => (Kind::Program, true),
        Some((kind, may_show)) if may_show.contains(&shown) => (kind, true),
        promised => (shown, promised.is_none()),
    };
    Told { kind, fits }
}

/// What the first bytes of a file show. Office files are `Packed`, or `Document`
/// when they are old, whatever they are for.
fn shown(head: &[u8]) -> Kind {
    let is_picture = type_of(head, "").starts_with("image/");
    match head {
        // Text with two bytes for each letter.
        [0xff, 0xfe, ..] | [0xfe, 0xff, ..] => Kind::Text,
        // Of Windows, Linux and the Mac.
        [b'M', b'Z', ..] if head.contains(&0) => Kind::Program,
        [0x7f, b'E', b'L', b'F', ..] | [0xca, 0xfe, 0xba, 0xbe, ..] => Kind::Program,
        [0xce | 0xcf, 0xfa, 0xed, 0xfe, ..] => Kind::Program,
        [0xd0, 0xcf, 0x11, 0xe0, ..] => Kind::Document,
        [b'P', b'K', 3 | 5, 4 | 6, ..] | [0x1f, 0x8b, ..] => Kind::Packed,
        [b'7', b'z', 0xbc, 0xaf, ..] | [b'R', b'a', b'r', b'!', ..] => Kind::Packed,
        [b'I', b'D', b'3', ..] | [0xff, 0xe0..=0xff, ..] => Kind::Sound,
        [b'O', b'g', b'g', b'S', ..] | [b'f', b'L', b'a', b'C', ..] => Kind::Sound,
        [_, _, _, _, _, _, _, _, b'W', b'A', b'V', b'E', ..] => Kind::Sound,
        [_, _, _, _, b'f', b't', b'y', b'p', b'M', b'4', b'A', ..] => Kind::Sound,
        [_, _, _, _, b'f', b't', b'y', b'p', b'h', b'e', ..] => Kind::Picture,
        // A drawing is a text.
        _ if is_picture && head.contains(&0) => Kind::Picture,
        [_, _, _, _, b'f', b't', b'y', b'p', ..] | [0x1a, 0x45, 0xdf, 0xa3, ..] => Kind::Video,
        _ if head.trim_ascii_start().starts_with(b"%PDF-") => Kind::Pdf,
        [_, ..] if !head.contains(&0) => Kind::Text,
        _ => Kind::Other,
    }
}
