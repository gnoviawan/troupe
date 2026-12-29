//! The file that is open over a page of Crew: where it is looked for, what came of that, and what is
//! done with it. `viewer_view` draws it. Whoever has a file to show hands it over as a [`Handed`]
//! (`State::view_file`): the files a teammate made, a link in an answer, the files of a group, and those
//! of a request that waits.
//!
//! A path is asked for as a link always was (`file_link`): `/fs/info`, or `/fs/read` where this
//! device may not ask that, then the words by `/fs/read` and the bytes by `/fs/raw`. A picture goes to
//! the viewer the chats have (`chat_lightbox`) and comes back here only when it cannot be shown.

use std::rc::Rc;

use client::http::HttpError;
use model::chat_media::{ChatImage, ImageSource};
use model::crew::CrewPage;
use model::crew_sources::Source;
use model::crew_table::{self, Letters, Table};
use model::crew_viewer::{self as say, Shown, Trouble};
use model::editor::Unavailable;
use model::editor::media::{MediaKind, mime_for_path};
use model::file_links::{self, Answer, Probe, Step};
use rune::Tx;
use serde_json::Value;
use ui::chat::lightbox::LIGHTBOX;
use ui::viewers::{Content, Effect, Load, PdfDoc, Viewers};

use super::today::link_live;
pub(crate) use super::viewer_file::Handed;
use crate::State;
use crate::host::Fetch;

#[path = "viewer_page.rs"]
mod page;

/// The overlay the viewer opens under.
pub(crate) const VIEWER: &str = "crew-viewer";
/// How often an open file is asked whether it is still the same, in seconds.
const LOOK_AGAIN: f64 = 5.0;
/// The most text that is read to be shown, in bytes, as the host has it for a path.
const MOST_TEXT: u64 = 1024 * 1024;
/// What the host hands out of a file that is asked for by ids, in bytes.
const MOST_BY_IDS: u64 = 100 * 1024 * 1024;
const NOT_SAVED: &str = "The file was not saved";

/// What a question to the host is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Whether the file is there.
    Look,
    Words,
    /// Whether it is still the same.
    Again,
    /// The address under which a browser may show it.
    Page,
}

/// What stands in the frame.
pub(super) enum Stage {
    Coming,
    Words(String),
    /// The pages are in [`ViewerUi::pages`].
    Pages,
    /// A csv, and the words it was read from.
    Table(Rc<Table>, String),
    /// A web page, under the address a browser opens.
    Page(String),
    Not(Trouble),
}

impl Stage {
    fn is_shown(&self) -> bool {
        !matches!(self, Self::Coming | Self::Not(_))
    }
}

/// What became of a file while it was open.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Since {
    #[default]
    Same,
    Changed,
    Gone,
}

/// What tells one state of a file from the next.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Mark {
    size: u64,
    changed: f64,
}

impl Mark {
    fn of(value: &Value) -> Option<Self> {
        Some(Self { size: value.get("size")?.as_u64()?, changed: value.get("modifiedAt")?.as_f64()? })
    }
}

pub(super) struct Open {
    /// The number of this reading. An answer for an earlier one is dropped.
    ticket: u64,
    pub file: Handed,
    pub kind: Shown,
    pub stage: Stage,
    pub since: Since,
    pub letters: Letters,
    /// The place it was found at.
    pub found: Option<String>,
    probe: Option<Probe>,
    mark: Option<Mark>,
    /// The bytes under this path or key are awaited.
    waits: Option<String>,
    /// The page it was opened over.
    over: Over,
    /// When it is asked for again. None while an answer is on its way, or when nobody may ask.
    look: Option<f64>,
    /// The connection went while it was coming.
    lost: bool,
    /// The computer's own app opens it as soon as it is found, and nothing shows until then.
    outside: bool,
}

type Over = (bool, CrewPage, bool, Option<String>);

/// A copy whose bytes are here. The question where to keep it needs a frame.
struct Kept {
    name: String,
    mime: String,
    bytes: Vec<u8>,
}

#[derive(Default)]
pub(crate) struct ViewerUi {
    open: Option<Open>,
    /// The number of the last reading.
    last: u64,
    /// The pages of a PDF, as Code's viewer has them.
    pub(super) pages: Viewers,
    /// The bytes of this place are fetched to keep a copy of them.
    saving: Option<String>,
    copy: Option<Kept>,
    /// The picture the chats' viewer shows for this one.
    picture: Option<Handed>,
    /// What the file is by now that is shown or on its way, when somebody told so.
    newer: Option<Handed>,
}

impl ViewerUi {
    pub(super) fn open(&self) -> Option<&Open> {
        self.open.as_ref()
    }

    /// The picture that is on its way in the chats' viewer.
    pub(super) fn picture(&self) -> Option<&Handed> {
        self.picture.as_ref()
    }

    /// "Show the new one" can show it.
    pub(super) fn has_newer(&self) -> bool {
        self.newer.is_some()
    }

    pub(super) fn is_saving(&self) -> bool {
        self.saving.is_some()
    }

    /// The overlay is gone.
    pub(crate) fn closed(&mut self) {
        self.open = None;
        self.newer = None;
        self.saving = None;
        self.pages.files.clear();
    }

    /// The old link took every answer it owed.
    pub(crate) fn relink(&mut self) {
        self.saving = None;
        if let Some(open) = &mut self.open {
            open.lost |= matches!(open.stage, Stage::Coming);
            open.look = (open.mark.is_some() || matches!(open.stage, Stage::Page(_))).then_some(0.0);
        }
    }
}

impl Open {
    fn new(ticket: u64, file: Handed, over: Over) -> Self {
        Self {
            ticket,
            kind: file.shown(),
            file,
            stage: Stage::Coming,
            since: Since::Same,
            letters: Letters::Same,
            found: None,
            probe: None,
            mark: None,
            waits: None,
            over,
            look: None,
            lost: false,
            outside: false,
        }
    }

    /// What the pages are kept under. No name of a file is in it, because that key is in the log.
    pub fn page_key(&self) -> String {
        page_key(self.ticket)
    }

    /// It is asked for by ids, so what it was found at is a key.
    pub fn is_by_ids(&self) -> bool {
        self.file.source().is_some()
    }

    /// Where it is on the computer, for what is done with it there.
    pub fn path(&self) -> Option<&str> {
        let path = if self.is_by_ids() { &self.file.path } else { &self.found };
        path.as_deref()
    }

    /// Whether the computer hands its bytes to this device, so that a copy can be kept. It gives those
    /// of what is asked for by ids, of pictures, videos and PDFs, and of text as words.
    pub fn can_save(&self) -> bool {
        match self.stage {
            Stage::Words(_) | Stage::Pages | Stage::Table(..) | Stage::Page(_) => true,
            Stage::Coming | Stage::Not(Trouble::TooBig) => false,
            Stage::Not(why) => why.is_there() && (self.is_by_ids() || mime_for_path(&self.file.name).is_some()),
        }
    }
}

fn page_key(ticket: u64) -> String {
    format!("crew-viewer-{ticket}")
}

fn trouble(why: &HttpError) -> Trouble {
    match why {
        HttpError::Network(_) => Trouble::Offline,
        HttpError::Refused { code, message, .. } => Trouble::of(code, message),
        HttpError::InProgress => Trouble::Unread,
    }
}

/// The last part of a path.
fn name_of(path: &str) -> String {
    path.rsplit(['/', '\\']).find(|part| !part.is_empty()).unwrap_or(path).to_owned()
}

/// The page on screen, without what only came in on it.
fn over(s: &State) -> Over {
    (s.in_crew(), s.crew.crew_page.clone(), s.crew_ui.about, s.crew_ui.groups.about.clone())
}

impl State {
    /// Show `file` over the page. The page stays as it is under it.
    pub(crate) fn view_file(&mut self, file: Handed) {
        let kind = file.shown();
        self.crew_ui.viewer.newer = None;
        if kind == Shown::Picture {
            return self.view_picture(file);
        }
        log::info!("[crew.viewer] opens a file, shown as {kind:?}");
        let over = over(self);
        let mut open = Open::new(0, file, over);
        let has_path = !open.is_by_ids() || open.file.path.is_some();
        open.outside = kind == Shown::OtherApp && has_path && say::opens_in_own_app(&open.file.name) && super::about::folder_actions_offered(self);
        let shows = !open.outside;
        self.crew_ui.viewer.open = Some(open);
        if shows {
            self.overlays.open(VIEWER);
        }
        self.read_viewed();
    }

    /// A link to a file in an answer of `session`, which may name it from one of the two folders of
    /// `roots`.
    pub(crate) fn view_linked_file(&mut self, session: Option<&str>, link: &str, roots: (Option<&str>, Option<&str>)) {
        let member = session.and_then(|id| self.crew_chat_member(id)).map(|m| m.name.clone());
        match file_links::candidates(link, roots.0, roots.1) {
            Ok(places) => {
                let by = places.first().and_then(|place| self.folder_owner(place));
                let name = places.first().map(|place| name_of(place)).unwrap_or_default();
                self.view_file(Handed { places, name, by, ..Handed::default() });
            }
            Err(why) => {
                log::info!("[crew.viewer] a link names no file here: {why:?}");
                let file = Handed { name: name_of(file_links::extract_candidate(link)), by: member, ..Handed::default() };
                self.stand_viewer(file, Stage::Not(why.into()), Since::Same);
            }
        }
    }

    /// A file that was sent to a group.
    pub(super) fn view_group_file(&mut self, group: &str, file: &str) {
        let room = self.crew_ui.rooms.group(group);
        let messages = room.map(|room| room.room.messages()).unwrap_or_default();
        let sent = messages.iter().find_map(|m| m.files.iter().find(|f| f.id == file).map(|f| (f.name.clone(), m.at)));
        let Some((name, at)) = sent else { return };
        let at = (at > 0).then_some(at as f64);
        self.view_file(Handed { at, ..Handed::of(&Source::Group { group: group.to_owned(), file: file.to_owned() }, &name) });
    }

    /// Whose folder the file at `path` is in. What somebody has there for a group or for the phone is
    /// not told as theirs.
    pub(super) fn folder_owner(&self, path: &str) -> Option<String> {
        let within = |home: &str| {
            let rest = path.strip_prefix(home.trim_end_matches('/'))?.strip_prefix('/')?;
            let first = rest.split_once('/').map(|(first, _)| first);
            (!matches!(first, Some("groups" | "phone"))).then_some(())
        };
        let owner = |m: &&model::crew::CrewMemberView| super::about::member_home_path(self, m).is_some_and(|home| within(&home).is_some());
        self.crew.members.iter().find(owner).map(|m| m.name.clone())
    }

    /// The file `was` is another one by now, or gone. One that is open stays as it is and says so, and
    /// "Show the new one" shows `now`.
    pub(crate) fn viewed_file_changed(&mut self, was: &Source, now: Option<Handed>) {
        let ui = &mut self.crew_ui.viewer;
        let is_it = |file: &Handed| file.source().is_some_and(|source| source.is_same_file(was));
        if ui.picture.as_ref().is_some_and(is_it) {
            ui.newer = now;
        } else if let Some(open) = ui.open.as_mut().filter(|open| is_it(&open.file)) {
            // Of a web page nothing is on screen that could stay as it was.
            let is_lost = now.is_none() && matches!(open.stage, Stage::Page(_));
            if open.stage.is_shown() && !is_lost {
                open.since = if now.is_some() { Since::Changed } else { Since::Gone };
            }
            ui.newer = now;
            if is_lost {
                self.viewer_shows(Stage::Not(Trouble::Missing));
            }
        }
    }

    /// The viewer with `stage` in it, without asking anybody.
    pub(super) fn stand_viewer(&mut self, file: Handed, stage: Stage, since: Since) {
        let over = over(self);
        let ui = &mut self.crew_ui.viewer;
        ui.last += 1;
        let found = file.places.first().cloned();
        ui.open = Some(Open { found, stage, since, ..Open::new(ui.last, file, over) });
        self.overlays.open(VIEWER);
    }

    /// The same with a PDF that is here.
    pub(super) fn stand_pdf(&mut self, file: Handed, doc: PdfDoc, since: Since) {
        self.stand_viewer(file, Stage::Pages, since);
        let ui = &mut self.crew_ui.viewer;
        ui.pages.show_pdf(&page_key(ui.last), doc);
        ui.pages.images.get_or_insert_with(|| rune::ImageCache::new(std::sync::Arc::new(|| {})));
    }

    /// Ask for the open file from the start: as it opens, for "Try again" and "Show the new one", and
    /// when the connection is back.
    pub(super) fn read_viewed(&mut self) {
        let ui = &mut self.crew_ui.viewer;
        ui.pages.files.clear();
        ui.saving = None;
        ui.last += 1;
        let ticket = ui.last;
        let Some(open) = &mut ui.open else { return };
        if let Some(newer) = ui.newer.take() {
            open.kind = newer.shown();
            open.file = newer;
        }
        if open.kind == Shown::Picture {
            let file = open.file.clone();
            self.close(VIEWER);
            return self.view_picture(file);
        }
        *open = Open { outside: open.outside, ..Open::new(ticket, open.file.clone(), open.over.clone()) };
        if open.is_by_ids() {
            open.found = open.file.places.first().cloned();
            return self.show_found();
        }
        let (probe, step) = Probe::start(open.file.places.clone());
        open.probe = Some(probe);
        self.viewer_step(step);
    }

    fn viewer_step(&mut self, step: Step) {
        match step {
            Step::Info(path) => self.viewer_asks("info", &path, Ask::Look),
            Step::Read(path) => self.viewer_asks("read", &path, Ask::Look),
            Step::Open(path) => {
                if let Some(open) = &mut self.crew_ui.viewer.open {
                    open.found = Some(path);
                }
                self.show_found();
            }
            Step::Fail(why) => self.viewer_shows(Stage::Not(why.into())),
        }
    }

    fn viewer_asks(&mut self, route: &str, path: &str, ask: Ask) {
        let Some(ticket) = self.crew_ui.viewer.open.as_ref().map(|open| open.ticket) else { return };
        match &mut self.session.host {
            Some(host) => host.fetch(format!("/fs/{route}?path={}", ui::composer::encode_query(path)), Fetch::CrewViewer(ticket, ask)),
            None => self.viewer_shows(Stage::Not(Trouble::Offline)),
        }
    }

    /// The file is there. What it is decides what is asked for next.
    fn show_found(&mut self) {
        let Some(open) = &mut self.crew_ui.viewer.open else { return };
        let Some(place) = open.found.clone() else { return };
        if open.outside {
            // Nothing is on screen for it, so there is nothing to close.
            let path = open.path().map(ToOwned::to_owned);
            self.crew_ui.viewer.closed();
            if let Some(path) = path {
                crate::explorer_host::open_external(self, &path);
            }
            return;
        }
        let by_ids = open.is_by_ids();
        let size = open.mark.map(|mark| mark.size).or(open.file.size).unwrap_or(0);
        match open.kind {
            Shown::Program => self.viewer_shows(Stage::Not(Trouble::Program)),
            Shown::OtherApp => self.viewer_shows(Stage::Not(Trouble::Kind)),
            Shown::Pdf if size > MediaKind::Pdf.max_bytes() => {
                let may_come = by_ids && size <= MOST_BY_IDS;
                self.viewer_shows(Stage::Not(if may_come { Trouble::TooLong } else { Trouble::TooBig }));
            }
            Shown::Page => self.ask_page(size),
            Shown::Markdown | Shown::Table | Shown::Text if by_ids && size > MOST_TEXT => {
                self.viewer_shows(Stage::Not(if size > MOST_BY_IDS { Trouble::TooBig } else { Trouble::TooLong }));
            }
            Shown::Markdown | Shown::Table | Shown::Text if !by_ids => self.viewer_asks("read", &place, Ask::Words),
            Shown::Pdf | Shown::Markdown | Shown::Table | Shown::Text | Shown::Picture => {
                open.waits = Some(place.clone());
                match &mut self.session.host {
                    Some(host) => host.fetch_bytes(place),
                    None => self.viewer_shows(Stage::Not(Trouble::Offline)),
                }
            }
        }
    }

    fn viewer_shows(&mut self, stage: Stage) {
        let now = self.now;
        let has_newer = self.crew_ui.viewer.has_newer();
        let Some(open) = &mut self.crew_ui.viewer.open else { return };
        let stage = match stage {
            // The connection is there, so nobody waits for it.
            Stage::Not(Trouble::Offline) if self.session.status == client::link::Status::Live => Stage::Not(Trouble::Unread),
            stage => stage,
        };
        if let Stage::Not(why) = &stage {
            log::info!("[crew.viewer] a file is not shown: {why:?}");
        }
        open.waits = None;
        open.lost |= matches!(stage, Stage::Not(Trouble::Offline));
        open.look = match stage {
            Stage::Page(_) => Some(now + page::RENEW),
            _ => (open.mark.is_some() && stage.is_shown()).then_some(now + LOOK_AGAIN),
        };
        if has_newer && stage.is_shown() {
            open.since = Since::Changed;
        }
        open.stage = stage;
        if std::mem::take(&mut open.outside) {
            self.overlays.open(VIEWER);
        }
    }

    /// The host's answer to a question of the viewer.
    pub(crate) fn viewer_answered(&mut self, ticket: u64, ask: Ask, result: Result<Value, HttpError>) {
        let Some(open) = self.crew_ui.viewer.open.as_mut().filter(|open| open.ticket == ticket) else { return };
        match ask {
            Ask::Look => {
                if let Err(HttpError::Network(_)) = &result {
                    return self.viewer_shows(Stage::Not(Trouble::Offline));
                }
                let Some(probe) = &mut open.probe else { return };
                let reading = probe.reading();
                let answer = crate::file_link::answer(reading, &result);
                let step = probe.answer(answer);
                if matches!(answer, Answer::File | Answer::ReadOk) {
                    open.known(result.as_ref().ok().and_then(Mark::of));
                }
                match step {
                    // Whoever asked by reading has the words already, or why there are none.
                    Step::Open(path) if reading && matches!(open.kind, Shown::Markdown | Shown::Table | Shown::Text) => {
                        open.found = Some(path);
                        self.viewer_words(result);
                    }
                    step => self.viewer_step(step),
                }
            }
            Ask::Words => self.viewer_words(result),
            Ask::Page => self.page_answered(result),
            Ask::Again => {
                let now = self.now;
                match &result {
                    Ok(value) => {
                        let is = Mark::of(value);
                        open.since = if is.is_none() || is == open.mark { Since::Same } else { Since::Changed };
                        open.look = Some(now + LOOK_AGAIN);
                    }
                    Err(HttpError::Refused { code, .. }) if code == "FORBIDDEN" => open.look = None,
                    Err(why) => {
                        // Of anything else nobody knows, and it is asked again.
                        if trouble(why) == Trouble::Missing {
                            open.since = Since::Gone;
                        }
                        open.look = Some(now + LOOK_AGAIN);
                    }
                }
            }
        }
    }

    fn viewer_words(&mut self, result: Result<Value, HttpError>) {
        let Some(open) = &mut self.crew_ui.viewer.open else { return };
        let stage = match &result {
            Ok(value) => {
                open.known(Mark::of(value));
                match value.get("content").and_then(Value::as_str) {
                    Some(words) => open.reads(words.to_owned(), Letters::Same),
                    None => Stage::Not(Trouble::Unread),
                }
            }
            Err(why) => Stage::Not(trouble(why)),
        };
        self.viewer_shows(stage);
    }

    /// The bytes the host read under `key`. They are given back when the viewer did not ask for them.
    pub(crate) fn viewer_read(&mut self, key: &str, result: Result<Vec<u8>, (String, String)>) -> Option<Result<Vec<u8>, (String, String)>> {
        let ui = &mut self.crew_ui.viewer;
        if let Err((code, message)) = &result
            && ui.picture.as_ref().is_some_and(|file| file.places.first().is_some_and(|place| place == key))
        {
            // The store of the pictures hears of it too.
            self.picture_failed(Trouble::of(code, message));
            return Some(result);
        }
        if ui.saving.as_deref() == Some(key) {
            ui.saving = None;
            let name = ui.open.as_ref().map(|open| open.file.name.clone()).unwrap_or_default();
            match result {
                Ok(bytes) => ui.copy = Some(Kept { mime: mime_of(&name).to_owned(), name, bytes }),
                Err(_) => self.toast_error(NOT_SAVED, ""),
            }
            return None;
        }
        let Some(open) = ui.open.as_mut().filter(|open| open.waits.as_deref() == Some(key)) else { return Some(result) };
        let bytes = match result {
            Ok(bytes) => bytes,
            Err((code, message)) => {
                self.viewer_shows(Stage::Not(Trouble::of(&code, &message)));
                return None;
            }
        };
        open.waits = None;
        if open.kind != Shown::Pdf {
            let read = if open.kind == Shown::Table {
                crew_table::words(bytes)
            } else {
                String::from_utf8(bytes).ok().filter(|words| !words.contains('\0')).map(|words| (words, Letters::Same))
            };
            let stage = read.map_or(Stage::Not(Trouble::Kind), |(words, letters)| open.reads(words, letters));
            self.viewer_shows(stage);
        } else if let Some(why) = Trouble::of_pdf(&bytes) {
            self.viewer_shows(Stage::Not(why));
        } else {
            // It is parsed off this thread, and `viewer_tick` takes it in.
            let page_key = open.page_key();
            if ui.pages.images.is_none() {
                ui.pages.images = self.waker.clone().map(rune::ImageCache::new);
                ui.pages.waker = self.waker.clone();
            }
            ui.pages.open(&page_key, MediaKind::Pdf);
            ui.pages.loaded(&page_key, Ok(bytes));
        }
        None
    }

    fn view_picture(&mut self, file: Handed) {
        let Some(place) = file.places.first().cloned() else { return };
        if let Some(store) = &self.session.chat.images {
            match file.source() {
                // Its key stands for its very bytes, and its row or its card may have them.
                Some(Source::Made { .. } | Source::Asked { .. }) => store.ask_again(&place),
                _ => store.read_anew(&place),
            }
        }
        let image = ChatImage { name: file.name.clone(), source: ImageSource::File(place) };
        self.crew_ui.viewer.picture = Some(file);
        self.open_lightbox(vec![image], 0);
    }

    /// A picture could not be shown: the next place it may be at, or what is wrong.
    fn picture_failed(&mut self, why: Trouble) {
        let Some(mut file) = self.crew_ui.viewer.picture.take() else { return };
        if !self.overlays.is_open(LIGHTBOX) {
            return;
        }
        self.close_lightbox();
        if why == Trouble::Missing && file.places.len() > 1 {
            file.places.remove(0);
            return self.view_picture(file);
        }
        self.stand_viewer(file, Stage::Coming, Since::Same);
        self.viewer_shows(Stage::Not(why));
    }

    /// What the computer hands out the open file under although it has no way for its path: the row of
    /// the teammate who made it.
    pub(super) fn viewed_made(&self) -> Option<String> {
        let open = self.crew_ui.viewer.open.as_ref()?;
        let is_shut = matches!(open.stage, Stage::Not(why) if why.is_there() && why != Trouble::TooBig) && !open.can_save();
        let file = self.crew_ui.made.list.copy_of(open.path().filter(|_| is_shut)?)?;
        Some(model::crew_made::source(file, None).key())
    }

    /// Keep a copy of the open file on this device.
    pub(super) fn save_viewed_file(&mut self, tx: &mut Tx) {
        let made = self.viewed_made();
        let ui = &mut self.crew_ui.viewer;
        let Some(open) = ui.open.as_ref().filter(|open| (open.can_save() || made.is_some()) && ui.saving.is_none()) else { return };
        let bytes = match &open.stage {
            Stage::Words(words) | Stage::Table(_, words) if open.letters == Letters::Same => Some(words.as_bytes().to_vec()),
            Stage::Pages => ui.pages.files.get(&open.page_key()).and_then(|viewer| match &viewer.load {
                Load::Ready { content: Content::Pdf(doc), .. } => Some(doc.bytes().to_vec()),
                _ => None,
            }),
            _ => None,
        };
        let name = open.file.name.clone();
        if let Some(bytes) = bytes {
            let mime = mime_of(&name).to_owned();
            return crate::chat_lightbox::save_bytes(self, say::SAVE.to_owned(), name, bytes, NOT_SAVED.to_owned(), mime, tx);
        }
        let Some(place) = made.or_else(|| open.found.clone()) else { return };
        match &mut self.session.host {
            Some(host) => {
                ui.saving = Some(place.clone());
                host.fetch_bytes(place);
            }
            None => self.toast_error(NOT_SAVED, ""),
        }
    }

    /// Once a poll: what the page, the connection and the file did meanwhile. True when the view
    /// changed, and when to come again.
    pub(crate) fn viewer_tick(&mut self, now: f64, tx: &mut Tx) -> (bool, Option<f64>) {
        let mut changed = self.watch_picture();
        if let Some(copy) = self.crew_ui.viewer.copy.take() {
            crate::chat_lightbox::save_bytes(self, say::SAVE.to_owned(), copy.name, copy.bytes, NOT_SAVED.to_owned(), copy.mime, tx);
        }
        let (over, live) = (over(self), link_live(self));
        let Some(open) = &mut self.crew_ui.viewer.open else {
            if self.overlays.is_open(VIEWER) {
                self.close(VIEWER);
                changed = true;
            }
            return (changed, None);
        };
        if open.over != over {
            // Another page came under it.
            self.close(VIEWER);
            self.crew_ui.viewer.closed();
            return (true, None);
        }
        if !live {
            if matches!(open.stage, Stage::Coming) {
                self.viewer_shows(Stage::Not(Trouble::Offline));
                changed = true;
            }
        } else if std::mem::take(&mut open.lost) && matches!(open.stage, Stage::Coming | Stage::Not(Trouble::Offline)) {
            self.read_viewed();
            return (true, None);
        }
        let next_page = self.crew_ui.viewer.pages.take_turn(now);
        changed |= self.take_pages();
        let next_look = self.look_again(now, live && tx.window_visible());
        (changed, next_page.into_iter().chain(next_look).min_by(f64::total_cmp))
    }

    /// A picture that is here but is none, and one that somebody closed.
    fn watch_picture(&mut self) -> bool {
        let ui = &mut self.crew_ui.viewer;
        let Some(file) = &ui.picture else { return false };
        if !self.overlays.is_open(LIGHTBOX) {
            ui.picture = None;
            return false;
        }
        let place = file.places.first().map_or("", String::as_str);
        let kept = self.session.chat.images.as_ref().and_then(|store| store.kept(place));
        let is_broken = kept.is_some_and(|image| image.error().is_some());
        if is_broken {
            self.picture_failed(Trouble::Damaged);
        }
        is_broken
    }

    /// Takes in a PDF that was parsed and the pages that were drawn since the last poll.
    fn take_pages(&mut self) -> bool {
        let ui = &mut self.crew_ui.viewer;
        if ui.pages.files.is_empty() {
            return false;
        }
        let changed = ui.pages.pump();
        for effect in std::mem::take(&mut ui.pages.effects) {
            // The bytes are asked for by `show_found`.
            if let Effect::Log { level, message } = effect {
                crate::viewer_host::note(level, &message);
            }
        }
        let Some(open) = ui.open.as_ref().filter(|open| matches!(open.stage, Stage::Coming)) else { return changed };
        let stage = match ui.pages.files.get(&open.page_key()).map(|viewer| &viewer.load) {
            Some(Load::Ready { .. }) => Stage::Pages,
            Some(Load::Unavailable(Unavailable::Unreadable(why))) if why.contains("password") => Stage::Not(Trouble::Password),
            Some(Load::Unavailable(_)) => Stage::Not(Trouble::Damaged),
            Some(Load::Loading) | None => return changed,
        };
        self.viewer_shows(stage);
        true
    }

    /// Asks whether the open file is still the same, and says when to ask next.
    fn look_again(&mut self, now: f64, may: bool) -> Option<f64> {
        let open = self.crew_ui.viewer.open.as_mut()?;
        let due = open.look.filter(|_| may && open.stage.is_shown())?;
        if now < due {
            return Some(due);
        }
        open.look = None;
        if matches!(open.stage, Stage::Page(_)) {
            self.ask_page(0);
            return None;
        }
        let place = open.found.clone()?;
        self.viewer_asks("info", &place, Ask::Again);
        None
    }

    /// The viewer closes, and the page is as it was.
    pub(super) fn close_open_file(&mut self) {
        self.close(VIEWER);
    }
}

impl Open {
    /// What stands in the frame for the words of the file.
    fn reads(&mut self, words: String, letters: Letters) -> Stage {
        self.letters = letters;
        let is_table = self.kind == Shown::Table && letters == Letters::Same;
        match is_table.then(|| Table::of(&words)).flatten() {
            Some(table) => Stage::Table(Rc::new(table), words),
            None => Stage::Words(words),
        }
    }

    /// What the host said of the file it will be shown from.
    fn known(&mut self, mark: Option<Mark>) {
        if let Some(mark) = mark {
            self.mark = Some(mark);
            if mark.changed > 0.0 {
                self.file.at = Some(mark.changed);
            }
        }
    }
}

fn mime_of(name: &str) -> &'static str {
    mime_for_path(name).unwrap_or("text/plain")
}

#[cfg(test)]
#[path = "viewer_tests.rs"]
mod tests;
