//! A picture of the user's own for a teammate's face, as long as the form is open: the one that was
//! opened, what of it is in the square, and its way to the computer. The open tab says what the face
//! is, so nothing changes anywhere before Save.
//!
//! Of a picture only its size and its mark are in a log.

use std::cell::{OnceCell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use model::crew::CrewMemberView;
use model::crew_picture::{Crop, MAX_BYTES};
use model::picture_bytes::picture_bytes;
use rune::image::{ImageLimits, downsample_rgba, encode_png_rgba8};
use rune::{Image, ImageCache, Tx};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

use crate::State;
use crate::composer_attach::Arrival;
use crate::crew::members::Call;
use crate::sync::{CLOSED, Pending};

pub(super) const TOO_BIG: &str = "This picture is over 10 MB.";
pub(super) const UNREADABLE: &str = "Troupe can't open this picture. Try a JPG, PNG or WebP.";
const NOT_SENT: &str = "The picture wasn't saved. Try again.";
const DROPPED: &str = "The connection dropped. Try again.";

/// The longer side of an opened picture as it is kept here, in pixels. Zoomed in all the way, a photo
/// still has more of them in the square than are stored.
const SOURCE: u32 = 1536;
/// The side of what is stored, in pixels.
const STORED: u32 = 256;

type Pixels = (u32, u32, Vec<u8>);
/// What was opened, with the number of the read.
type Reads = Arc<Mutex<Vec<(u64, Result<Pixels, &'static str>)>>>;

/// An opened picture, upright, and what of it is in the square.
pub(crate) struct Photo {
    w: u32,
    h: u32,
    rgba: Arc<[u8]>,
    image: OnceCell<Image>,
    pub crop: Crop,
}

impl Photo {
    pub fn new((w, h, rgba): Pixels) -> Self {
        Self { w, h, rgba: rgba.into(), image: OnceCell::new(), crop: Crop::new(w, h) }
    }

    pub fn image(&self, cache: Option<&ImageCache>) -> Option<&Image> {
        if self.image.get().is_none() {
            let _ = self.image.set(cache?.rgba(self.w, self.h, self.rgba.clone()));
        }
        self.image.get()
    }

    /// What is in the square as a PNG, made of the opened picture in one step.
    pub fn cut(&self) -> Option<Vec<u8>> {
        let [x, y, side] = self.crop.square().map(|n| n as usize);
        let rows = self.rgba.chunks_exact(self.w as usize * 4).skip(y).take(side);
        let square: Vec<u8> = rows.flat_map(|row| &row[x * 4..(x + side) * 4]).copied().collect();
        let side = side as u32;
        if side <= STORED {
            // The computer makes a small one larger.
            return encode_png_rgba8(side, side, &square).ok();
        }
        let small = downsample_rgba(side, side, &square, STORED, STORED).ok()?;
        encode_png_rgba8(STORED, STORED, &small).ok()
    }
}

/// What Save does to the picture a teammate has.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Change {
    Nothing,
    /// The character is the face again.
    Gone,
    /// The computer has the picture under this mark.
    Stored(String),
    /// The picture has to go to the computer first.
    Send,
}

/// The picture side of an open form.
#[derive(Default)]
pub(crate) struct OwnFace {
    /// The Picture tab is open.
    pub tab: bool,
    /// The mark of the picture the teammate has.
    saved: Option<String>,
    /// That one was taken out here.
    removed: bool,
    photo: Option<Photo>,
    /// The mark of what is in the square, once the computer has it.
    stored: Option<String>,
    pub problem: Option<&'static str>,
    /// A file is dragged over the place to drop one.
    pub over: bool,
    /// What went to the computer, with the number of that.
    sending: Option<(u64, Vec<u8>)>,
    /// How many were opened. Only the last one counts.
    opened: u64,
    reads: Reads,
    /// What the browser's picker, or a drop on its page, read.
    pub inbox: Rc<RefCell<Vec<Arrival>>>,
}

impl OwnFace {
    pub fn of(member: Option<&CrewMemberView>, taken: bool) -> Self {
        let saved = member.and_then(|m| m.rest.get("picture")?.as_str()).filter(|_| taken).map(str::to_owned);
        Self { tab: saved.is_some(), saved, ..Self::default() }
    }

    pub fn photo(&self) -> Option<&Photo> {
        self.photo.as_ref()
    }

    /// The mark of the saved picture while it is still on its way into the square.
    pub fn awaited(&self) -> Option<&str> {
        self.saved.as_deref().filter(|_| !self.removed && self.photo.is_none())
    }

    pub fn change(&self) -> Change {
        let shows = self.tab && self.photo.is_some();
        match &self.stored {
            _ if self.tab && self.awaited().is_some() => Change::Nothing,
            None if shows => Change::Send,
            Some(mark) if shows && self.saved.as_ref() != Some(mark) => Change::Stored(mark.clone()),
            _ if !shows && self.saved.is_some() => Change::Gone,
            _ => Change::Nothing,
        }
    }

    /// Writes the change into a teammate on the way to the computer.
    pub fn fill(&self, member: &mut Value) {
        match self.change() {
            Change::Stored(mark) => member["picture"] = json!(mark),
            Change::Gone => member["picture"] = Value::Null,
            Change::Nothing | Change::Send => {}
        }
    }

    /// The computer did not take the teammate. A picture waits there only for some days, so it goes again.
    pub fn refused(&mut self) {
        if self.stored != self.saved {
            self.stored = None;
        }
    }

    fn change_crop(&mut self, f: impl FnOnce(&mut Crop)) {
        let Some(photo) = &mut self.photo else { return };
        let before = photo.crop;
        f(&mut photo.crop);
        if photo.crop != before {
            self.stored = None;
        }
    }

    pub(super) fn show(&mut self, pixels: Pixels) {
        self.photo = Some(Photo::new(pixels));
        self.stored = None;
        self.problem = None;
    }
}

/// Where a picture comes from.
enum Source {
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    File(PathBuf),
    Bytes(Vec<u8>),
}

fn limits() -> ImageLimits {
    ImageLimits::new().with_max_source_side(20_000)
}

/// On white, as a picture with holes in it would show the page through them.
fn on_white((w, h, mut rgba): Pixels) -> Pixels {
    for pixel in rgba.chunks_exact_mut(4).filter(|pixel| pixel[3] < 255) {
        let share = u16::from(pixel[3]);
        for ink in &mut pixel[..3] {
            *ink = ((u16::from(*ink) * share + 255 * (255 - share)) / 255) as u8;
        }
        pixel[3] = 255;
    }
    (w, h, rgba)
}

fn cannot_open(e: rune::image::ImageError) -> &'static str {
    log::info!("[crew.faces] a picture did not open: {e}");
    UNREADABLE
}

/// The picture in `bytes`, turned as the camera says, and no larger than is kept here. Its size is
/// looked at before its pixels are.
pub(super) fn open(bytes: &[u8]) -> Result<Pixels, &'static str> {
    if bytes.len() > MAX_BYTES {
        return Err(TOO_BIG);
    }
    rune::image::raster_rgba_contain(picture_bytes(bytes), SOURCE, SOURCE, limits()).map(on_white).map_err(cannot_open)
}

/// The same in a browser, which decodes what it can show beside the page.
#[cfg(target_arch = "wasm32")]
async fn open_in_browser(bytes: &[u8]) -> Result<Pixels, &'static str> {
    if bytes.len() > MAX_BYTES {
        return Err(TOO_BIG);
    }
    rune::image::decode_rgba_scaled(picture_bytes(bytes), SOURCE, limits()).await.map(on_white).map_err(cannot_open)
}

#[cfg(not(target_arch = "wasm32"))]
fn open_file(path: &std::path::Path) -> Result<Pixels, &'static str> {
    use std::io::Read as _;
    let mut bytes = Vec::new();
    let read = std::fs::File::open(path).and_then(|file| file.take(MAX_BYTES as u64 + 1).read_to_end(&mut bytes));
    read.map_err(|e| {
        log::info!("[crew.faces] a picture's file was not read: {}", e.kind());
        UNREADABLE
    })?;
    open(&bytes)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PictureCall {
    /// The picture of the open form, with its number, and how the form was being saved.
    Add(u64, bool),
    /// One that is drawn somewhere, by its mark.
    Get(String),
}

impl State {
    /// The picture side of the form, where something in it may change.
    fn open_face(&mut self) -> Option<&mut OwnFace> {
        if self.crew.read_only || !self.crew.takes.pictures {
            return None;
        }
        self.crew_ui.editor.as_mut().filter(|e| !e.saving).map(|e| &mut e.own)
    }

    pub(super) fn face_tab(&mut self, picture: bool) {
        if let Some(own) = self.open_face() {
            (own.tab, own.problem) = (picture, None);
        }
    }

    /// Choose a picture: the system's picker, or the browser's.
    pub(super) fn pick_face_picture(&mut self, tx: &mut Tx) {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = tx;
            let Some(wake) = self.waker.clone() else { return };
            let Some(own) = self.open_face() else { return };
            if !crate::composer_attach_web::pick(Arrival::default(), crate::composer_attach::PickKind::Picture, own.inbox.clone(), wake) {
                own.problem = Some(UNREADABLE);
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            if self.open_face().is_none() {
                return;
            }
            let options = rune::FileDialogOptions { title: "Choose a picture".into(), ..Default::default() };
            tx.open_file(options.filter("Pictures", &["jpg", "jpeg", "png", "webp"]), |s: &mut State, answer, _| match answer {
                Ok(Some(path)) => s.open_face_picture(Source::File(path)),
                Ok(None) => {}
                Err(e) => {
                    log::warn!("[crew.faces] the file picker failed: {e}");
                    if let Some(own) = s.open_face() {
                        own.problem = Some(UNREADABLE);
                    }
                }
            });
        }
    }

    /// Files dropped on the tab. One of them can be the face.
    pub(super) fn drop_face_picture(&mut self, files: &[PathBuf]) {
        if let Some(own) = self.open_face() {
            own.over = false;
        }
        if let Some(file) = files.first() {
            self.open_face_picture(Source::File(file.clone()));
        }
    }

    pub(super) fn face_drop_hover(&mut self, over: bool) {
        if let Some(own) = self.open_face() {
            own.over = over;
        }
    }

    /// A pasted picture. False when there is none, and the words go where they were meant to.
    pub(in crate::crew) fn paste_face_picture(&mut self, content: &rune::ClipboardContent) -> bool {
        if self.open_face().is_none() {
            return false;
        }
        let from = match (content.files().first(), content.image()) {
            (Some(file), _) => Source::File(file.clone()),
            (None, Some(image)) if content.text().trim().is_empty() => Source::Bytes(image.png().to_vec()),
            _ => return false,
        };
        self.open_face_picture(from);
        true
    }

    /// Opens a picture beside the page, and shows it when it is there.
    fn open_face_picture(&mut self, from: Source) {
        let wake = self.waker.clone();
        let Some(own) = self.open_face() else { return };
        (own.tab, own.problem) = (true, None);
        own.opened += 1;
        let (number, reads) = (own.opened, own.reads.clone());
        let land = move |opened: Result<Pixels, &'static str>| {
            reads.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push((number, opened));
        };
        #[cfg(target_arch = "wasm32")]
        wasm_bindgen_futures::spawn_local(async move {
            land(match &from {
                Source::Bytes(bytes) => open_in_browser(bytes).await,
                Source::File(_) => Err(UNREADABLE),
            });
            if let Some(wake) = wake {
                wake();
            }
        });
        #[cfg(not(target_arch = "wasm32"))]
        {
            let work = move || match &from {
                Source::File(path) => open_file(path),
                Source::Bytes(bytes) => open(bytes),
            };
            match wake {
                Some(wake) => drop(std::thread::spawn(move || {
                    land(work());
                    wake();
                })),
                None => land(work()),
            }
        }
    }

    pub(super) fn move_face_picture(&mut self, f: impl FnOnce(&mut Crop)) {
        if let Some(own) = self.open_face() {
            own.change_crop(f);
        }
    }

    pub(super) fn remove_face_picture(&mut self) {
        if let Some(own) = self.open_face() {
            (own.photo, own.stored, own.problem, own.removed) = (None, None, None, true);
            own.opened += 1;
        }
    }

    /// Where a drop on the browser's page goes while the tab is on screen.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn face_drops(&self) -> Option<Rc<RefCell<Vec<Arrival>>>> {
        let own = &self.crew_ui.editor.as_ref().filter(|e| !e.saving)?.own;
        (own.tab && self.crew.takes.pictures && !self.crew.read_only).then(|| own.inbox.clone())
    }

    /// Fetches the pictures that are drawn, and shows those that were opened in the form. Whether the
    /// form looks different now.
    pub(crate) fn crew_pictures_tick(&mut self) -> bool {
        if self.session.status == client::link::Status::Live && self.crew.loaded {
            for mark in self.crew_faces.wanted_pictures() {
                let payload = json!({ "picture": mark });
                self.call(WsRequestType::CrewPictureGet, payload, Pending::Crew(Call::Picture(PictureCall::Get(mark))));
            }
        }
        let Some(own) = self.open_face() else { return false };
        let picked = std::mem::take(&mut *own.inbox.borrow_mut());
        if let Some(file) = picked.into_iter().filter_map(|arrival| arrival.files.into_iter().next()).next_back() {
            if file.size > MAX_BYTES {
                (own.tab, own.problem) = (true, Some(TOO_BIG));
                return true;
            }
            self.open_face_picture(Source::Bytes(file.bytes));
        }
        let Some(own) = self.open_face() else { return false };
        let reads = std::mem::take(&mut *own.reads.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
        let mut changed = false;
        let last = own.opened;
        for (_, opened) in reads.into_iter().filter(|(number, _)| *number == last) {
            match opened {
                Ok(pixels) => own.show(pixels),
                Err(problem) => own.problem = Some(problem),
            }
            changed = true;
        }
        self.show_saved_picture() || changed
    }

    /// Puts the picture a teammate has into the square, once it is here.
    pub(in crate::crew) fn show_saved_picture(&mut self) -> bool {
        let Some(mark) = self.open_face().and_then(|own| own.awaited().map(str::to_owned)) else { return false };
        let Some(pixels) = self.crew_faces.picture_bytes(&mark).and_then(|png| open(&png).ok()) else { return false };
        let Some(own) = self.open_face() else { return false };
        let problem = own.problem;
        own.show(pixels);
        (own.stored, own.problem) = (Some(mark), problem);
        true
    }

    /// Sends the picture of the form ahead of the teammate who has it. True when the form waits for
    /// that.
    pub(in crate::crew) fn send_face_picture(&mut self, retry: bool) -> bool {
        let Some(e) = self.crew_ui.editor.as_mut().filter(|e| e.own.change() == Change::Send) else { return false };
        let Some(png) = e.own.photo().and_then(Photo::cut) else {
            e.error = Some(NOT_SENT.to_owned());
            return true;
        };
        log::info!("[crew.faces] sending a picture, {} bytes", png.len());
        let number = crate::ids::random_u64();
        let payload = json!({ "data": ui::composer::base64(&png) });
        e.own.sending = Some((number, png));
        (e.saving, e.error) = (true, None);
        self.crew_ui.mutation_pending = true;
        self.call(WsRequestType::CrewPictureAdd, payload, Pending::Crew(Call::Picture(PictureCall::Add(number, retry))));
        true
    }

    pub(in crate::crew) fn crew_picture_reply(&mut self, call: PictureCall, result: Result<Option<Value>, WsError>) {
        match call {
            PictureCall::Get(mark) => self.picture_came(&mark, result),
            PictureCall::Add(number, retry) => {
                self.crew_ui.mutation_pending = false;
                self.picture_stored(number, retry, result);
                // The save that follows may hold the role back again.
                self.flush_queued_about_role();
            }
        }
    }

    fn picture_came(&mut self, mark: &str, result: Result<Option<Value>, WsError>) {
        let png = match result {
            Ok(value) => value.as_ref().and_then(|value| value["data"].as_str()).and_then(ui::composer::base64_decode),
            Err(e) if e.code == CLOSED => return self.crew_faces.ask_for_pictures_again(),
            Err(e) => {
                log::warn!("[crew.faces] a picture was not read: {}", e.code);
                None
            }
        };
        self.crew_faces.picture_landed(mark, png);
    }

    fn picture_stored(&mut self, number: u64, retry: bool, result: Result<Option<Value>, WsError>) {
        let sent = |e: &&mut crate::crew::hire_form::Editor| e.own.sending.as_ref().is_some_and(|(sent, _)| *sent == number);
        let Some(e) = self.crew_ui.editor.as_mut().filter(sent) else { return };
        e.saving = false;
        let png = e.own.sending.take().map(|(_, png)| png);
        let mark = result.map(|value| value.and_then(|value| value["picture"].as_str().map(str::to_owned)));
        match mark {
            Ok(Some(mark)) => {
                e.own.stored = Some(mark.clone());
                self.crew_faces.picture_landed(&mark, png);
                self.save_crew_member(retry);
            }
            Ok(None) => e.error = Some(NOT_SENT.to_owned()),
            Err(refused) => {
                log::warn!("[crew.faces] the picture was not stored: {}", refused.code);
                let words = if refused.code == CLOSED { DROPPED } else { NOT_SENT };
                e.error = Some(words.to_owned());
            }
        }
    }
}

#[cfg(test)]
#[path = "own_tests.rs"]
mod tests;
