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

/// What the first bytes show.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Seen {
    Pdf,
    Picture,
    /// ZIP, which newer office files are too.
    Zip,
    /// What older office files are in.
    OldOffice,
    Packed,
    Film,
    Sound,
    Program,
    Text,
    Nothing,
}

/// The endings of files that people open, their kind, and what their bytes may
/// show. `Nothing` where the bytes of such a file are not always known here.
const ENDINGS: &[(&str, Kind, &[Seen])] = {
    use Seen::{Film, Nothing, OldOffice, Packed, Pdf, Picture, Sound, Text, Zip};
    &[
        ("pdf", Kind::Pdf, &[Pdf]),
        ("png jpg jpeg gif webp", Kind::Picture, &[Picture]),
        (
            "bmp avif heic tif tiff psd",
            Kind::Picture,
            &[Picture, Nothing],
        ),
        ("svg", Kind::Drawing, &[Text]),
        ("csv tsv", Kind::Table, &[Text]),
        ("xlsx xlsm ods numbers", Kind::Table, &[Zip, OldOffice]),
        (
            "docx docm odt pages epub",
            Kind::Document,
            &[Zip, OldOffice],
        ),
        ("pptx pptm odp key", Kind::Slides, &[Zip, OldOffice]),
        // Many a program writes a text and calls it so.
        ("xls", Kind::Table, &[OldOffice, Zip, Text]),
        ("doc rtf", Kind::Document, &[OldOffice, Zip, Text]),
        ("ppt", Kind::Slides, &[OldOffice, Zip]),
        ("txt md ics vcf", Kind::Text, &[Text]),
        ("html htm", Kind::Page, &[Text]),
        ("mp4 mov m4v webm mkv avi", Kind::Video, &[Film, Nothing]),
        (
            "mp3 m4a wav ogg flac aac",
            Kind::Sound,
            &[Sound, Film, Nothing],
        ),
        ("zip", Kind::Packed, &[Zip]),
        ("gz tgz tar 7z rar", Kind::Packed, &[Packed, Nothing]),
    ]
};

/// Endings that make some computer run the file when it is opened.
const PROGRAMS: [&str; 30] = [
    "exe", "msi", "com", "scr", "bat", "cmd", "ps1", "vbs", "vbe", "js", "jse", "wsf", "hta",
    "reg", "lnk", "sh", "bash", "zsh", "command", "app", "dmg", "pkg", "deb", "rpm", "appimage",
    "desktop", "jar", "apk", "py", "pyw",
];

type Known = &'static (&'static str, Kind, &'static [Seen]);

/// The ending of `name` in small letters, without marks that nobody sees.
fn ending(name: &str) -> Option<String> {
    let name = clean_name(name);
    Some(name.rsplit_once('.')?.1.to_lowercase())
}

fn known(ending: &str) -> Option<Known> {
    ENDINGS
        .iter()
        .find(|(endings, _, _)| endings.split(' ').any(|known| known == ending))
}

/// Whether a file with this name is one that people open, by its ending alone.
pub fn is_for_people(name: &OsStr) -> bool {
    ending(&name.to_string_lossy()).is_some_and(|ending| known(&ending).is_some())
}

/// What the file `name` is that begins with `head`, its first [`HEAD_BYTES`].
#[must_use]
pub fn told(name: &str, head: &[u8]) -> Told {
    let ending = ending(name).unwrap_or_default();
    let seen = seen(head);
    let known = known(&ending);
    // What runs in a shell is a text too, and opens as one when it is called so.
    let is_script = head.starts_with(b"#!") && known.is_none();
    if PROGRAMS.contains(&ending.as_str()) || seen == Seen::Program || is_script {
        return Told {
            kind: Kind::Program,
            fits: known.is_none(),
        };
    }
    let by_bytes = match seen {
        Seen::Pdf => Kind::Pdf,
        Seen::Picture => Kind::Picture,
        Seen::Zip | Seen::Packed => Kind::Packed,
        Seen::Film => Kind::Video,
        Seen::Sound => Kind::Sound,
        Seen::Text => Kind::Text,
        Seen::OldOffice | Seen::Program | Seen::Nothing => Kind::Other,
    };
    match known {
        Some((_, kind, may_show)) if may_show.contains(&seen) => Told {
            kind: *kind,
            fits: true,
        },
        known => Told {
            kind: by_bytes,
            fits: known.is_none(),
        },
    }
}

fn seen(head: &[u8]) -> Seen {
    let is_wide_text = head.starts_with(b"\xff\xfe") || head.starts_with(b"\xfe\xff");
    match head {
        _ if is_wide_text => Seen::Text,
        [b'M', b'Z', ..] if head.contains(&0) => Seen::Program,
        // ELF, and the two orders of Mach-O and its files for two processors.
        [0x7f, b'E', b'L', b'F', ..]
        | [0xca, 0xfe, 0xba, 0xbe, ..]
        | [0xfe, 0xed, 0xfa, 0xce | 0xcf, ..]
        | [0xce | 0xcf, 0xfa, 0xed, 0xfe, ..] => Seen::Program,
        [b'P', b'K', 3, 4, ..] | [b'P', b'K', 5, 6, ..] => Seen::Zip,
        [0xd0, 0xcf, 0x11, 0xe0, ..] => Seen::OldOffice,
        [0x1f, 0x8b, ..] | [b'7', b'z', 0xbc, 0xaf, ..] | [b'R', b'a', b'r', b'!', ..] => {
            Seen::Packed
        }
        [_, _, _, _, b'f', b't', b'y', b'p', b'h' | b'm', b'e' | b'i', b'i' | b'v' | b'f', ..] => {
            Seen::Picture
        }
        [_, _, _, _, b'f', b't', b'y', b'p', b'M', b'4', b'A', ..]
        | [b'I', b'D', b'3', ..]
        | [0xff, 0xe0..=0xff, ..]
        | [b'O', b'g', b'g', b'S', ..]
        | [b'f', b'L', b'a', b'C', ..]
        | [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'A', b'V', b'E', ..] => Seen::Sound,
        _ if is_picture(head) => Seen::Picture,
        [_, _, _, _, b'f', b't', b'y', b'p', ..] | [0x1a, 0x45, 0xdf, 0xa3, ..] => Seen::Film,
        _ if head.trim_ascii_start().starts_with(b"%PDF-") => Seen::Pdf,
        [_, ..] if !head.contains(&0) => Seen::Text,
        _ => Seen::Nothing,
    }
}

/// A picture made of dots. A drawing is a text.
fn is_picture(head: &[u8]) -> bool {
    let kind = type_of(head, "");
    kind.starts_with("image/") && kind != "image/svg+xml"
}
