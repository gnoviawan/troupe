//! The file a person opens in Crew: what the viewer shows it as, by the ending of its name, how that
//! name is cut, how much of a long text is shown, and what is said when there is nothing to show.

use troupe_crew_words::programs::is_program;

use crate::chat_media::MAX_INLINE_RESOURCE_TEXT;
use crate::file_links::{Answer, Failure, read_failure};

/// What the viewer makes of a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    Pdf,
    Picture,
    /// Words with headings, lists and tables.
    Markdown,
    /// Lines and columns (csv, tsv).
    Table,
    /// A web page. The computer's browser shows it, alone.
    Page,
    /// Plain words. Also a kind nobody here knows: the computer says whether it is text.
    Text,
    /// Nothing here shows it. The computer's own app may.
    OtherApp,
    /// Something that runs. Troupe doesn't open one.
    Program,
}

/// What the app draws. Its decoders know no other kind.
const PICTURES: [&str; 7] = ["png", "jpg", "jpeg", "gif", "webp", "bmp", "ico"];
const MARKDOWN: [&str; 3] = ["md", "markdown", "mdx"];
const TABLES: [&str; 2] = ["csv", "tsv"];
const PAGES: [&str; 2] = ["html", "htm"];
/// Kinds that need an app of their own.
const OTHER_APPS: [&str; 39] = [
    "doc", "docx", "odt", "rtf", "pages", "epub", "xls", "xlsx", "ods", "numbers", "ppt", "pptx", "odp", "key", "zip", "gz", "tgz",
    "tar", "7z", "rar", "mp3", "m4a", "aac", "wav", "ogg", "flac", "avif", "heic", "heif", "tif", "tiff", "psd", "mp4", "m4v", "webm",
    "mov", "ogv", "avi", "mkv",
];
/// Office files that bring a program of their own, which their app may run.
const WITH_PROGRAMS: [&str; 3] = ["docm", "xlsm", "pptm"];
/// Words that a computer opens in an app that shows them. Other text can be a script to it.
const WORDS: [&str; 5] = ["txt", "md", "markdown", "csv", "log"];

fn ending(name: &str) -> String {
    let name = name.rsplit(['/', '\\']).next().unwrap_or(name);
    // Dots and spaces after an ending do not count to a computer that has them.
    let name = name.trim_end_matches([' ', '.']);
    name.rsplit_once('.').filter(|(stem, _)| !stem.is_empty()).map(|(_, ending)| ending.to_lowercase()).unwrap_or_default()
}

#[must_use]
pub fn shown(name: &str) -> Shown {
    let ending = ending(name);
    let ending = ending.as_str();
    match ending {
        "pdf" => Shown::Pdf,
        // It can load and run things, so it is not drawn.
        "svg" => Shown::OtherApp,
        // There the browser is the decoder.
        "avif" if cfg!(target_arch = "wasm32") => Shown::Picture,
        _ if PICTURES.contains(&ending) => Shown::Picture,
        _ if MARKDOWN.contains(&ending) => Shown::Markdown,
        _ if TABLES.contains(&ending) => Shown::Table,
        _ if PAGES.contains(&ending) => Shown::Page,
        _ if OTHER_APPS.contains(&ending) || WITH_PROGRAMS.contains(&ending) => Shown::OtherApp,
        _ if is_program(ending) => Shown::Program,
        _ => Shown::Text,
    }
}

impl Shown {
    /// What a file called `name` is shown as when the host looked into it and says it is a `kind`
    /// (`pdf`, `picture`, `page`, `program`, and the others). What is only called PDF or picture is
    /// not shown as one, and what is only called a web page is shown as text. A picture whose kind is
    /// not drawn here is one for another app.
    #[must_use]
    pub fn told(kind: &str, name: &str) -> Self {
        match kind {
            "pdf" => Self::Pdf,
            "picture" if shown(name) == Self::OtherApp => Self::OtherApp,
            "picture" => Self::Picture,
            "program" => Self::Program,
            "drawing" => Self::OtherApp,
            _ => match shown(name) {
                Self::Pdf | Self::Picture => Self::OtherApp,
                Self::Page if kind != "page" => Self::Text,
                shown => shown,
            },
        }
    }
}

/// Whether the computer's own app may open it from here: only kinds that are looked at. A page, a
/// script, an office file with a program in it and a kind nobody knows could run something.
#[must_use]
pub fn opens_in_own_app(name: &str) -> bool {
    let ending = ending(name);
    let ending = ending.as_str();
    ending == "pdf" || PICTURES.contains(&ending) || OTHER_APPS.contains(&ending) || WORDS.contains(&ending)
}

/// The longest last word of a name, its ending with it, that stays when the middle goes.
pub const LAST_WORD: usize = 16;
/// How many letters stay with the ending when that word is longer, and how many in all.
const BEFORE: usize = 4;
const TAIL: usize = 14;

/// How many letters at the end of `name` stay when its middle goes: the last word with the ending, so
/// that one reads "front.png" and not "ront.png". One that is longer than `most`, or all there is, gives
/// four letters and the ending.
#[must_use]
pub fn keeps(name: &str, most: usize) -> usize {
    let letters: Vec<char> = name.chars().collect();
    let is_ending = |dot: &usize| *dot > 0 && !letters[*dot..].iter().any(|letter| letter.is_whitespace());
    let dot = letters.iter().rposition(|letter| *letter == '.').filter(is_ending).unwrap_or(letters.len());
    let word = letters[..dot].iter().rposition(|letter| letter.is_whitespace() || matches!(letter, '-' | '_' | '.' | '/' | '\\')).map(|at| at + 1);
    if let Some(at) = word.filter(|at| *at < dot && letters.len() - at <= most) {
        return letters.len() - at;
    }
    let mut keep = (letters.len() - dot + BEFORE).min(TAIL).min(letters.len());
    // It never begins with a space, which would be a hole after the "…".
    while keep > 1 && letters[letters.len() - keep].is_whitespace() {
        keep -= 1;
    }
    keep
}

/// The words the viewer shows of `text`, and whether that is all of it. What is cut ends with a whole
/// line where there is one.
#[must_use]
pub fn beginning(text: &str) -> (&str, bool) {
    if text.len() <= MAX_INLINE_RESOURCE_TEXT {
        return (text, true);
    }
    let mut end = MAX_INLINE_RESOURCE_TEXT;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let cut = &text[..end];
    let line = cut.rfind('\n').filter(|at| *at > end / 2).unwrap_or(end);
    (cut[..line].trim_end(), false)
}

/// Why there is nothing to show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// It is not where it was said to be.
    Missing,
    Folder,
    TooBig,
    /// It can come here, and is too much to look at.
    TooLong,
    /// It is another one than the row stood for that was pressed.
    Changed,
    /// It is on something the computer can't reach now, like a disk that was taken out.
    Away,
    /// Nothing here shows this kind.
    Kind,
    Program,
    /// Its ending is that of a PDF, and what is in it is not.
    NotPdf,
    /// A PDF that asks for a password.
    Password,
    Damaged,
    /// The computer keeps it from every page and app.
    Closed,
    Unread,
    Offline,
    /// A web page, and the way to the computer is one that no browser can go by itself.
    NoWay,
}

/// Said under what is cut.
pub const REST: &str = "This is the beginning. Save a copy to see all of it.";
pub const EMPTY: &str = "This file is empty.";
pub const CHANGED: &str = "This file has changed since you opened it.";
pub const SHOW_NEW: &str = "Show the new one";
pub const GONE_SINCE: &str = "This file is not there any more. You see it as it was.";
/// The same in the picture viewer, where one line fits over the picture.
pub const PICTURE_CHANGED: &str = "This picture has changed.";
pub const PICTURE_GONE: &str = "This picture is not there any more.";
pub const SAVE: &str = "Save a copy";
pub const OWN_APP: &str = "Open in its own app";
pub const TRY_AGAIN: &str = "Try again";
pub const PAGE: &str =
    "This is a web page. It opens in your browser without the internet, so fonts and pictures from there stay away. It keeps nothing you enter.";
pub const OPEN_PAGE: &str = "Open in the browser";
pub const PAGE_NOT_OPENED: &str = "The browser did not open";

impl Trouble {
    /// What the host said to a read.
    #[must_use]
    pub fn of(code: &str, message: &str) -> Self {
        match code {
            "FILE_TOO_LARGE" => Self::TooBig,
            "CREW_FILE_CHANGED" => Self::Changed,
            "CREW_FILE_AWAY" => Self::Away,
            "BINARY_FILE" | "UNSUPPORTED_MEDIA" => Self::Kind,
            "NOT_FOUND" | "STAT_ERROR" => Self::Missing,
            "FORBIDDEN" | "PATH_TRAVERSAL" => Self::Closed,
            "NETWORK_ERROR" | "NO_SERVER" => Self::Offline,
            _ => match read_failure(message) {
                Answer::ReadMissing => Self::Missing,
                Answer::ReadFolder => Self::Folder,
                _ => Self::Unread,
            },
        }
    }

    /// Why a PDF that is here cannot be drawn.
    #[must_use]
    pub fn of_pdf(bytes: &[u8]) -> Option<Self> {
        // Writers put a few bytes before it, and readers look for it in the first part.
        let start = &bytes[..bytes.len().min(1024)];
        (!start.windows(5).any(|at| at == b"%PDF-")).then_some(Self::NotPdf)
    }

    /// What to say. `of` is the teammate in whose folder it is, where that is known.
    #[must_use]
    pub fn words(self, of: Option<&str>) -> String {
        let place = of.map(|name| format!(" It is in {name}'s folder on your computer.")).unwrap_or_default();
        match self {
            Self::Missing => match of {
                Some(name) => format!("This file is not in {name}'s folder."),
                None => "This file is not there.".to_owned(),
            },
            Self::Folder => "This is a folder, not a file.".to_owned(),
            Self::TooBig => format!("This file is too big to bring here.{place}"),
            Self::TooLong => "This file is too long to show here.".to_owned(),
            Self::Changed => "This file has changed since.".to_owned(),
            Self::Away => "Your computer can't reach this file right now.".to_owned(),
            Self::Kind => format!("Troupe can't show this kind of file.{place}"),
            Self::Program => "This is a program. Troupe doesn't open it.".to_owned(),
            Self::NotPdf => "It is called PDF, but it is something else.".to_owned(),
            Self::Password => "This PDF asks for a password. Troupe can't show it.".to_owned(),
            Self::Damaged => "This file is damaged. Troupe can't show it.".to_owned(),
            Self::Closed => "Your computer doesn't show this file here.".to_owned(),
            Self::Unread => "This file can't be read right now.".to_owned(),
            Self::Offline => "No connection right now. The file comes when it is back.".to_owned(),
            Self::NoWay => "This web page can't open from here. Save a copy, or open it on your computer.".to_owned(),
        }
    }

    /// Whether asking once more can help. Without a connection it is asked for again by itself.
    #[must_use]
    pub fn is_for_now(self) -> bool {
        matches!(self, Self::Unread | Self::Away)
    }

    /// Whether the file is there, so that there is something to keep a copy of or to open elsewhere.
    #[must_use]
    pub fn is_there(self) -> bool {
        matches!(
            self,
            Self::TooBig | Self::TooLong | Self::Kind | Self::Program | Self::NotPdf | Self::Password | Self::Damaged | Self::NoWay
        )
    }
}

impl From<Failure> for Trouble {
    fn from(why: Failure) -> Self {
        match why {
            Failure::MissingContext | Failure::NotFound => Self::Missing,
            Failure::NotFile => Self::Folder,
        }
    }
}

#[cfg(test)]
#[path = "crew_viewer_tests.rs"]
mod tests;
