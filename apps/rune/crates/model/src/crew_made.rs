//! The files that stand under an answer of a teammate: the `made` scope of the Crew watch, which rows
//! stand under which answer, what each says, and what can be done with it.

use std::cmp::Reverse;

use serde_json::Value;
use troupe_protocol::ws::{CrewMadeFile, CrewMadeItem, CrewMadeItems, CrewMadeKind as Kind, CrewMadeLooked, CrewMadeState as Is};

use crate::crew_remembered::stands_under;
use crate::crew_sources::Source;
use crate::crew_viewer::{Shown, opens_in_own_app};

pub const SCOPE: &str = "made";
/// Stands before the key of a file when the question is only whether it can be reached now.
const LOOK: &str = "crew-made-look:";
/// Rows of one answer before the rest waits behind a press.
pub const ROWS: usize = 3;
/// How many turns that were looked at are kept. Only the newest are waited for.
const LOOKED: usize = 200;
/// From here on a row says how large its file is.
const HEAVY: u64 = 10_000_000;
/// The host hands out no file that is larger.
const BRINGS: u64 = 100 * 1024 * 1024;
/// A larger PDF is not drawn in the app.
const PDF_SHOWS: u64 = 50 * 1024 * 1024;
/// The largest file whose picture is made for a row in the app, and in a browser or on a phone, where
/// it is drawn between two frames.
const PICTURE: u64 = 10 * 1024 * 1024;
const PICTURE_LIGHT: u64 = 2 * 1024 * 1024;

pub const SAVE: &str = "Save a copy";
pub const TRY_AGAIN: &str = "Try again";

/// The rows the host still has, and the turns it looked at.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Made {
    files: Vec<CrewMadeFile>,
    looked: Vec<CrewMadeLooked>,
    known: bool,
}

/// What a frame brought besides its rows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Told {
    /// What is gone, there again or another file by now, as it was.
    pub others: Vec<CrewMadeFile>,
    /// The chats in which the host looked at a turn whose id it did not know.
    pub chats: Vec<String>,
}

/// The entries of `frame` under `name`, without those that this client cannot read.
fn read<T: serde::de::DeserializeOwned>(frame: &Value, name: &str) -> Option<Vec<T>> {
    let rows = frame.get(name)?.as_array()?;
    Some(rows.iter().filter_map(|row| serde_json::from_value(row.clone()).ok()).collect())
}

impl Made {
    /// The newest rows there are, and what is another file by now, as it was. None when the host does
    /// not know this: an older one answers with its Crew view. A row that is known already and not
    /// among them is only older, so it stays: none is taken away while its talk is open.
    pub fn replace(&mut self, frame: &Value) -> Option<Vec<CrewMadeFile>> {
        let files = read::<CrewMadeFile>(frame, "files")?;
        let others = self.others(&files);
        self.known = true;
        self.files.retain(|had| files.iter().all(|file| file.id != had.id));
        let newer = files.iter().map(|file| file.from.at).min();
        // In the order the host has them, with what it left out before that.
        let at = newer.map_or(self.files.len(), |at| self.files.partition_point(|had| had.from.at <= at));
        self.files.splice(at..at, files);
        self.look(frame);
        Some(others)
    }

    /// What is new or fares otherwise.
    pub fn add(&mut self, frame: &Value) -> Told {
        let files = read::<CrewMadeFile>(frame, "files").unwrap_or_default();
        let mut others = self.others(&files);
        for file in files {
            match self.files.iter_mut().find(|had| had.id == file.id) {
                Some(had) if had.rev >= file.rev => {}
                Some(had) => *had = file,
                None => self.files.push(file),
            }
        }
        let removed = read::<String>(frame, "removed").unwrap_or_default();
        others.extend(self.files.extract_if(.., |file| removed.contains(&file.id)));
        Told { others, chats: self.look(frame) }
    }

    /// The rows that are gone, there again or have other bytes in `files`, as they were.
    fn others(&self, files: &[CrewMadeFile]) -> Vec<CrewMadeFile> {
        let is_other = |had: &&CrewMadeFile| {
            let now = files.iter().find(|file| file.id == had.id && file.rev > had.rev);
            now.is_some_and(|now| now.mark != had.mark || (now.state == Is::Gone) != (had.state == Is::Gone))
        };
        self.files.iter().filter(is_other).cloned().collect()
    }

    fn look(&mut self, frame: &Value) -> Vec<String> {
        let looked = read::<CrewMadeLooked>(frame, "looked").unwrap_or_default();
        let (known, unknown): (Vec<_>, Vec<_>) = looked.into_iter().partition(|looked| looked.turn_id.is_some());
        for looked in known {
            self.looked.retain(|had| *had != looked);
            self.looked.push(looked);
        }
        self.looked.drain(..self.looked.len().saturating_sub(LOOKED));
        unknown.into_iter().map(|looked| looked.chat_id).collect()
    }

    /// How many rows there are, in all talks.
    #[must_use]
    pub fn count(&self) -> usize {
        self.files.len()
    }

    /// Whether the host tells what teammates make.
    #[must_use]
    pub fn known(&self) -> bool {
        self.known
    }

    /// Whether the host looked at what `turn` made.
    #[must_use]
    pub fn has_looked(&self, chat: &str, turn: &str) -> bool {
        self.looked.iter().any(|looked| looked.chat_id == chat && looked.turn_id.as_deref() == Some(turn))
    }

    #[must_use]
    pub fn get(&self, id: &str) -> Option<&CrewMadeFile> {
        self.files.iter().find(|file| file.id == id)
    }

    /// The rows for an answer: those of its own turn `at` (a chat and the chat's own id of a turn), of
    /// what went on after it without a place of its own (`placed`, as for the notes), and of the turns
    /// `folded` into it. Each file is there once, as the newest of them has it. `group` is the group
    /// on whose page this is: a file that groups keep to themselves is shown there and nowhere else.
    #[must_use]
    pub fn under(&self, at: (&str, &str), placed: impl Fn(&str) -> bool, folded: &[(String, String)], group: Option<&str>) -> Vec<Row> {
        let here = |file: &&CrewMadeFile| {
            let theirs = || folded.iter().any(|(chat, turn)| stands_under(&file.from, chat, turn, |_| true));
            stands_under(&file.from, at.0, at.1, &placed) || theirs()
        };
        let shown = |file: &&CrewMadeFile| file.only_in.is_empty() || group.is_some_and(|group| file.only_in.iter().any(|id| id == group));
        let mut rows: Vec<Row> = Vec::new();
        for file in self.files.iter().filter(here).filter(shown) {
            let same = |row: &&mut Row| file.path.is_some() && row.file.path == file.path;
            match rows.iter_mut().find(same) {
                // What was new to the first of them is new to all of them.
                Some(row) if row.file.from.at <= file.from.at => *row = Row { edited: row.edited && file.edited, file: file.clone() },
                Some(row) => row.edited &= file.edited,
                None => rows.push(Row { edited: file.edited, file: file.clone() }),
            }
        }
        rows.sort_by_key(|row| (row.file.kind == Kind::List, Reverse(row.file.from.at)));
        rows
    }
}

/// A file under an answer, as that answer and all that is folded into it left it.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub file: CrewMadeFile,
    /// It was there before.
    pub edited: bool,
}

/// How many of `rows` show before a press, and how many files wait behind it. A list that the host
/// made of the rest has its own row.
#[must_use]
pub fn first(rows: &[Row]) -> (usize, usize) {
    let files = rows.iter().filter(|row| row.file.kind != Kind::List).count();
    if files <= ROWS {
        return (rows.len(), 0);
    }
    let listed: usize = rows[files..].iter().map(|row| row.file.count.unwrap_or(0) as usize).sum();
    (ROWS, files - ROWS + listed)
}

/// What a file is asked for by: its bytes are always those of `mark`. `item` is the number of one in a
/// folder or a list.
#[must_use]
pub fn source(file: &CrewMadeFile, item: Option<u32>) -> Source {
    Source::Made { id: file.id.clone(), mark: file.mark.clone(), item }
}

/// What asks whether the file can be reached now. It keeps nothing.
#[must_use]
pub fn look_key(file: &CrewMadeFile) -> String {
    format!("{LOOK}{}", source(file, None).key())
}

/// The file that a [`look_key`] asks for.
#[must_use]
pub fn looks_for(key: &str) -> Option<Source> {
    Source::of_key(key.strip_prefix(LOOK)?)
}

/// What the viewer makes of it. The host looked into it, so what is only called PDF is not shown as
/// one.
#[must_use]
pub fn shown_as(file: &CrewMadeFile) -> Shown {
    let kind = serde_json::to_value(file.kind).unwrap_or_default();
    Shown::told(kind.as_str().unwrap_or_default(), &file.name)
}

/// One file of a folder or a list, as a row has it.
#[must_use]
pub fn of_item(parent: &CrewMadeFile, item: &CrewMadeItem) -> CrewMadeFile {
    CrewMadeFile {
        name: item.name.clone(),
        was_name: None,
        kind: item.kind,
        fits: item.fits,
        edited: false,
        size: item.size,
        count: None,
        path: Some(item.path.clone()),
        state: item.state,
        changed_by: None,
        mark: item.mark.clone(),
        ..parent.clone()
    }
}

/// The files of `folder` that are gone or another one in `now`: the number and what each `was`, and what
/// it is by now, when it is there.
#[must_use]
pub fn other_items(folder: &CrewMadeFile, was: &CrewMadeItems, now: &CrewMadeItems) -> Vec<(u32, CrewMadeFile, Option<CrewMadeFile>)> {
    let other = |had: &CrewMadeItem| {
        let is = now.items.iter().find(|one| one.item == had.item);
        let there = is.filter(|one| one.state != Is::Gone);
        let is_same = there.map(|one| &one.mark) == (had.state != Is::Gone).then_some(&had.mark);
        (!is_same).then(|| (had.item, of_item(folder, had), there.map(|one| of_item(folder, one))))
    };
    was.items.iter().filter_map(other).collect()
}

/// The people a row speaks of.
#[derive(Clone, Copy, Debug, Default)]
pub struct Who<'a> {
    /// Who made it, by the name they have or had.
    pub maker: &'a str,
    /// The answer it stands under is somebody else's.
    pub other: bool,
    /// The maker left the crew, and their folder is still there.
    pub past: bool,
    /// Whose later answer changed it.
    pub changer: Option<&'a str>,
}

/// The first line of a row: the name, or how many a list has.
#[must_use]
pub fn title(file: &CrewMadeFile) -> String {
    match (file.kind, file.count) {
        (Kind::List, Some(1)) => "1 more file".to_owned(),
        (Kind::List, Some(count)) => format!("{count} more files"),
        (Kind::List, None) => "More files".to_owned(),
        _ => file.name.clone(),
    }
}

fn kind_word(kind: Kind) -> &'static str {
    match kind {
        Kind::Pdf => "PDF",
        Kind::Picture | Kind::Drawing => "Picture",
        Kind::Table => "Table",
        Kind::Document => "Document",
        Kind::Slides => "Slides",
        Kind::Text => "Text",
        Kind::Page => "Web page",
        Kind::Video => "Video",
        Kind::Sound => "Sound",
        Kind::Packed => "Packed files",
        Kind::Folder => "Folder",
        Kind::Program | Kind::List | Kind::Other => "File",
    }
}

/// "48 MB", for a file that takes a while to bring.
fn heavy(size: u64) -> Option<String> {
    match size {
        ..HEAVY => None,
        HEAVY..1_000_000_000 => Some(format!("{} MB", size / 1_000_000)),
        _ => Some(format!("{:.1} GB", size as f64 / 1e9)),
    }
}

/// "PDF" of "Invoice.pdf".
fn ending(name: &str) -> Option<String> {
    let (stem, ending) = name.rsplit_once('.')?;
    (!stem.is_empty() && !ending.is_empty()).then(|| ending.to_uppercase())
}

/// What stands under the name. None for a list, whose first line says it all. `narrow` is a phone so
/// small that a whole sentence has no room beside a button.
#[must_use]
pub fn words(row: &Row, who: Who<'_>, narrow: bool) -> Option<String> {
    let file = &row.file;
    match file.state {
        Is::Gone if file.elsewhere => return Some("It is not there any more.".to_owned()),
        Is::Gone if who.past => return Some(format!("It is not in {}'s old folder any more.", who.maker)),
        Is::Gone => return Some(format!("It is not in {}'s folder any more.", who.maker)),
        Is::Away if narrow => return Some("It can't be reached right now.".to_owned()),
        Is::Away => return Some("Your computer can't reach this file right now.".to_owned()),
        Is::Changed | Is::Here => {}
    }
    let called = ending(&file.name).filter(|_| !file.fits);
    match (file.kind, called) {
        (Kind::Program, Some(called)) => return Some(format!("It is called {called}, but it is a program.")),
        (Kind::Program, None) => return Some("A program. Troupe doesn't open it.".to_owned()),
        (_, Some(called)) if narrow => return Some(format!("It is called {called}, but isn't one.")),
        (_, Some(called)) => return Some(format!("It is called {called}, but it is something else.")),
        (_, None) if !file.fits => return Some("It is something else than its name says.".to_owned()),
        _ => {}
    }
    if file.state == Is::Changed {
        return Some(match who.changer {
            Some(name) if !narrow => format!("{name} changed it later."),
            Some(_) => "Changed later.".to_owned(),
            None => "Changed since then.".to_owned(),
        });
    }
    if file.kind == Kind::List {
        return None;
    }
    let from = match (who.past, who.other) {
        (true, _) => Some(format!("from {}'s old folder", who.maker)),
        (false, true) => Some(format!("from {}", who.maker)),
        (false, false) => None,
    };
    let what = match (&file.was_name, file.kind, file.count) {
        (Some(was), ..) => format!("was {was}"),
        (None, Kind::Folder, Some(1)) => "1 file".to_owned(),
        (None, Kind::Folder, Some(count)) => format!("{count} files"),
        (None, kind, _) => kind_word(kind).to_owned(),
    };
    let edited = (row.edited && file.was_name.is_none() && file.kind != Kind::Folder).then(|| "changed".to_owned());
    let parts: Vec<String> = [Some(what), edited, heavy(file.size), from].into_iter().flatten().collect();
    Some(parts.join(" \u{b7} "))
}

/// What stands there instead on a device that has no button for the file, because the computer hands
/// out none so large. `short` on a phone, where both have two lines.
#[must_use]
pub fn too_big(file: &CrewMadeFile, who: Who<'_>, short: bool) -> Option<String> {
    let is_file = file.fits && !matches!(file.kind, Kind::Program | Kind::Folder | Kind::List);
    if !is_file || file.size <= BRINGS || !matches!(file.state, Is::Here | Is::Changed) {
        return None;
    }
    let folder = format!("in {}'s {}", who.maker, if who.past { "old folder" } else { "folder" });
    Some(match (short, file.elsewhere) {
        (false, false) => format!("This file is too big to bring here. It is {folder} on your computer."),
        (false, true) => "This file is too big to bring here. It is on your computer.".to_owned(),
        (true, false) => format!("Too big to bring here. It is {folder}."),
        (true, true) => "Too big to bring here. It is on your computer.".to_owned(),
    })
}

/// What the button of a row does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    /// Over the talk.
    Open,
    /// In the computer's own app for it.
    OwnApp,
    /// In the computer's file manager: a folder, or a file that is too large to bring.
    Show,
    /// The files of a folder or a list, each with a row.
    List,
    Copy,
    Again,
}

/// `here` when this device is the computer that has the file. None when nothing can be done with it at
/// once.
#[must_use]
pub fn press(file: &CrewMadeFile, here: bool) -> Option<Press> {
    match (file.state, file.kind) {
        (Is::Gone, _) => return None,
        (Is::Away, _) => return Some(Press::Again),
        (_, Kind::List) => return Some(Press::List),
        (_, Kind::Folder) => return Some(if here { Press::Show } else { Press::List }),
        _ if !file.fits => return None,
        _ if file.size > BRINGS => return here.then_some(Press::Show),
        _ => {}
    }
    Some(match file.kind {
        Kind::Pdf if file.size <= PDF_SHOWS => Press::Open,
        Kind::Picture if shown_as(file) == Shown::Picture => Press::Open,
        Kind::Text | Kind::Page => Press::Open,
        Kind::Table if is_words(&file.name) => Press::Open,
        // These run things or can load some, and nobody looked at what a kind without a name is.
        Kind::Program | Kind::Drawing | Kind::Other => Press::Copy,
        _ if here && opens_in_own_app(&file.name) => Press::OwnApp,
        _ => Press::Copy,
    })
}

/// Whether a table is plain words.
fn is_words(name: &str) -> bool {
    ending(name).is_some_and(|ending| matches!(ending.as_str(), "CSV" | "TSV"))
}

/// The words of a button. One that has something else by now to open says so.
#[must_use]
pub fn press_words(press: Press, file: &CrewMadeFile) -> &'static str {
    let changed = file.state == Is::Changed && !matches!(file.kind, Kind::Folder | Kind::List);
    match press {
        Press::Open | Press::OwnApp if changed => "Open the new one",
        Press::Show if file.kind != Kind::Folder => "Show in folder",
        Press::Open | Press::OwnApp | Press::Show | Press::List => "Open",
        Press::Copy if changed => "Save the new one",
        Press::Copy => SAVE,
        Press::Again => TRY_AGAIN,
    }
}

/// What the "⋯" of a row offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum More {
    Copy,
    /// Ask the teammate about it.
    Ask,
    /// In the computer's file manager.
    Show,
}

/// `asks` when its maker can still be asked. Nothing for a file that is not there.
#[must_use]
pub fn more(file: &CrewMadeFile, here: bool, asks: bool) -> Vec<More> {
    if matches!(file.state, Is::Gone | Is::Away) || file.kind == Kind::List {
        return Vec::new();
    }
    let press = press(file, here);
    let brings = file.size <= BRINGS && file.kind != Kind::Folder;
    let copy = (brings && press != Some(Press::Copy)).then_some(More::Copy);
    let show = (here && file.path.is_some() && press != Some(Press::Show)).then_some(More::Show);
    [copy, asks.then_some(More::Ask), show].into_iter().flatten().collect()
}

/// Whether the row shows the file itself in place of the icon of its kind. `light` in a browser and
/// on a phone.
#[must_use]
pub fn has_picture(file: &CrewMadeFile, light: bool) -> bool {
    let most = if light { PICTURE_LIGHT } else { PICTURE };
    file.state == Is::Here && file.fits && file.size <= most && matches!(shown_as(file), Shown::Pdf | Shown::Picture)
}

/// The name whose ending gives a row its icon. What is not what it is called does not get that.
#[must_use]
pub fn icon_name(file: &CrewMadeFile) -> &str {
    if file.fits && file.kind != Kind::Program { &file.name } else { "" }
}

#[cfg(test)]
#[path = "crew_made_tests.rs"]
mod tests;
