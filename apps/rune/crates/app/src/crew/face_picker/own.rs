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
use model::crew_picture::{Crop, MAX_BYTES, MAX_ZOOM};
use model::picture_bytes::picture_bytes;
use rune::image::{ImageLimits, downsample_rgba, encode_png_rgba8};
use rune::{Image, ImageCache, Tx, Waker};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

use crate::State;
use crate::composer_attach::Arrival;
use crate::crew::hire_form::Editor;
use crate::crew::members::Call;
use crate::sync::{CLOSED, Pending};

pub(super) const TOO_BIG: &str = "This picture is over 10 MB.";
pub(super) const UNREADABLE: &str = "Troupe can't open this picture. Try a JPG, PNG or WebP.";
const NOT_SENT: &str = "The picture wasn't saved. Try again.";
pub(in crate::crew) const DROPPED: &str = "The connection dropped. Try again.";

/// The side of what is stored, in pixels.
const STORED: u32 = 256;
/// The short side of an opened picture as it is kept here. Zoomed in all the way, the square has as
/// many pixels as are stored.
const SHORT: u32 = STORED * MAX_ZOOM as u32;
/// Its long side is never longer, so a picture takes 17 MB at most, in a phone's browser too. One that
/// is longer than four squares in a row has fewer than `SHORT` pixels across.
const LONG: u32 = 4096;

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
    /// A picture still opens, and is not seen yet.
    Opens,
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
    /// The number of the picture that opens. Only the last one that was chosen counts.
    opening: Option<u64>,
    /// Save was pressed meanwhile and goes on by itself. It holds what [`State::save_crew_member`] was
    /// told.
    then_save: Option<bool>,
    /// This form's own, which is how a file dialog knows who opened it.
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

    /// A chosen picture is not in the square yet.
    pub fn opens(&self) -> bool {
        self.opening.is_some()
    }

    /// A picture was chosen here.
    pub fn picked(&self) -> bool {
        self.photo.is_some() || self.opens()
    }

    /// A Save was pressed while a picture opened, and nothing of it was sent yet.
    pub fn waits(&self) -> bool {
        self.then_save.is_some()
    }

    /// Ends the wait of a Save that was pressed while a picture opened. Whether one waited.
    pub fn stop_waiting(&mut self) -> bool {
        self.then_save.take().is_some()
    }

    pub fn change(&self) -> Change {
        let shows = self.tab && self.photo.is_some();
        match &self.stored {
            _ if self.tab && self.opens() => Change::Opens,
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
            Change::Nothing | Change::Send | Change::Opens => {}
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

    pub(super) fn begin(&mut self, number: u64) {
        (self.tab, self.opening) = (true, Some(number));
    }

    fn cannot(&mut self, problem: &'static str) {
        (self.opening, self.problem) = (None, Some(problem));
    }

    /// Opens a picture beside the page. [`State::crew_pictures_tick`] shows it when it is there.
    fn read(&mut self, from: Source, wake: Option<Waker>) {
        let number = crate::ids::random_u64();
        self.opening = Some(number);
        let reads = self.reads.clone();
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

    /// Takes what was read since the last poll. Whether the form looks different now.
    fn take_reads(&mut self) -> bool {
        let reads = std::mem::take(&mut *self.reads.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
        let mut changed = false;
        for (number, opened) in reads {
            if self.opening != Some(number) {
                continue;
            }
            self.opening = None;
            match opened {
                Ok(pixels) => self.show(pixels),
                Err(problem) => self.problem = Some(problem),
            }
            changed = true;
        }
        changed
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

/// How long the long side of the picture in `bytes` is kept.
fn kept_side(bytes: &[u8]) -> Result<u32, rune::image::ImageError> {
    let [w, h] = rune::image::probe_raster(bytes, limits())?.encoded_size;
    let (long, short) = (w.max(h), w.min(h).max(1));
    let side = if short > SHORT { (u64::from(long) * u64::from(SHORT) / u64::from(short)) as u32 } else { long };
    Ok(side.clamp(1, LONG))
}

/// The picture in `bytes`, turned as the camera says, and no larger than is kept here. Its size is
/// looked at before its pixels are.
pub(super) fn open(bytes: &[u8]) -> Result<Pixels, &'static str> {
    if bytes.len() > MAX_BYTES {
        return Err(TOO_BIG);
    }
    let bytes = picture_bytes(bytes);
    let side = kept_side(bytes).map_err(cannot_open)?;
    rune::image::raster_rgba_contain(bytes, side, side, limits()).map(on_white).map_err(cannot_open)
}

/// The same in a browser, which decodes what it can show beside the page.
#[cfg(target_arch = "wasm32")]
async fn open_in_browser(bytes: &[u8]) -> Result<Pixels, &'static str> {
    if bytes.len() > MAX_BYTES {
        return Err(TOO_BIG);
    }
    let bytes = picture_bytes(bytes);
    let side = kept_side(bytes).map_err(cannot_open)?;
    rune::image::decode_rgba_scaled(bytes, side, limits()).await.map(on_white).map_err(cannot_open)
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

/// A new choice in the form also takes back what a Save said of the picture before it.
fn forget_problem(e: &mut Editor) {
    if e.error.as_deref() == e.own.problem {
        e.error = None;
    }
    e.own.problem = None;
}

impl State {
    fn can_change_face(&self) -> bool {
        !self.crew.read_only && self.crew.takes.pictures
    }

    /// The form, where something in its picture side may change.
    fn open_face_form(&mut self) -> Option<&mut Editor> {
        if !self.can_change_face() {
            return None;
        }
        self.crew_ui.editor.as_mut().filter(|e| !e.saving)
    }

    fn open_face(&mut self) -> Option<&mut OwnFace> {
        self.open_face_form().map(|e| &mut e.own)
    }

    /// The same for what was chosen before. It lands in a form too that waits for it to be saved.
    fn landing_form(&mut self) -> Option<&mut Editor> {
        self.crew_ui.editor.as_mut().filter(|e| !e.saving || e.own.then_save.is_some())
    }

    pub(super) fn face_tab(&mut self, picture: bool) {
        if let Some(e) = self.open_face_form() {
            forget_problem(e);
            e.own.tab = picture;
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
                own.cannot(UNREADABLE);
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let Some(asked) = self.open_face().map(|own| own.reads.clone()) else { return };
            let options = rune::FileDialogOptions { title: "Choose a picture".into(), ..Default::default() };
            let options = options.filter("Pictures", &["jpg", "jpeg", "png", "webp"]);
            tx.open_file(options, move |s: &mut State, answer, _| s.face_picture_picked(&asked, answer));
        }
    }

    /// The system's picker answered the form that `asked`. Another one may be on screen by now.
    #[cfg(not(target_arch = "wasm32"))]
    fn face_picture_picked(&mut self, asked: &Reads, answer: rune::FileDialogResult) {
        if !self.can_change_face() {
            return;
        }
        let wake = self.waker.clone();
        let ui = &mut self.crew_ui;
        let forms = ui.editor.iter_mut().chain(&mut ui.code_tabs.aside).chain(&mut ui.code_tabs.left);
        let Some(e) = forms.filter(|e| !e.saving).find(|e| Arc::ptr_eq(&e.own.reads, asked)) else { return };
        match answer {
            Ok(Some(path)) => {
                forget_problem(e);
                e.own.tab = true;
                e.own.read(Source::File(path), wake);
            }
            Ok(None) => {}
            Err(error) => {
                log::warn!("[crew.faces] the file picker failed: {error}");
                e.own.cannot(UNREADABLE);
            }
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

    /// A pasted picture, whatever words it brings along. False when there is none.
    pub(in crate::crew) fn paste_face_picture(&mut self, content: &rune::ClipboardContent) -> bool {
        if self.open_face().is_none() {
            return false;
        }
        let from = match (content.files().first(), content.image()) {
            (Some(file), _) => Source::File(file.clone()),
            (None, Some(image)) => Source::Bytes(image.png().to_vec()),
            (None, None) => return false,
        };
        self.open_face_picture(from);
        true
    }

    /// The form's picture opens, and stands in the square when it is there.
    fn open_face_picture(&mut self, from: Source) {
        let wake = self.waker.clone();
        let Some(e) = self.open_face_form() else { return };
        forget_problem(e);
        e.own.tab = true;
        e.own.read(from, wake);
    }

    pub(super) fn move_face_picture(&mut self, f: impl FnOnce(&mut Crop)) {
        if let Some(own) = self.open_face().filter(|own| !own.opens()) {
            own.change_crop(f);
        }
    }

    pub(super) fn remove_face_picture(&mut self) {
        if let Some(e) = self.open_face_form() {
            forget_problem(e);
            let own = &mut e.own;
            (own.photo, own.stored, own.opening, own.removed) = (None, None, None, true);
        }
    }

    /// Where a drop on the browser's page goes while the tab is on screen.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn face_drops(&self) -> Option<Rc<RefCell<Vec<Arrival>>>> {
        let own = &self.crew_ui.editor.as_ref().filter(|e| !e.saving)?.own;
        (own.tab && self.can_change_face()).then(|| own.inbox.clone())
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
        let arrivals = self.landing_form().map(|e| std::mem::take(&mut *e.own.inbox.borrow_mut())).unwrap_or_default();
        let mut changed = false;
        for arrival in arrivals {
            changed |= self.face_file_came(arrival);
        }
        changed |= self.landing_form().is_some_and(|e| e.own.take_reads());
        changed |= self.go_on_saving();
        self.show_saved_picture() || changed
    }

    /// What the browser says of a file that was chosen: that it is being read, and then the file. Whether
    /// the form looks different now.
    fn face_file_came(&mut self, arrival: Arrival) -> bool {
        let wake = self.waker.clone();
        let Some(e) = self.landing_form() else { return false };
        if arrival.reading {
            forget_problem(e);
            e.own.begin(arrival.epoch);
            return true;
        }
        let own = &mut e.own;
        if own.opening != Some(arrival.epoch) {
            return false;
        }
        match arrival.files.into_iter().next() {
            Some(file) if file.size > MAX_BYTES => own.cannot(TOO_BIG),
            Some(file) => own.read(Source::Bytes(file.bytes), wake),
            None => own.cannot(UNREADABLE),
        }
        true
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
    /// that, or for the picture to open.
    pub(in crate::crew) fn send_face_picture(&mut self, retry: bool) -> bool {
        let Some(e) = &mut self.crew_ui.editor else { return false };
        match e.own.change() {
            Change::Opens => {
                log::info!("[crew.faces] a save waits for a picture to open");
                e.own.then_save = Some(retry);
                (e.saving, e.error) = (true, None);
                return true;
            }
            Change::Send => {}
            Change::Nothing | Change::Gone | Change::Stored(_) => return false,
        }
        let Some(png) = e.own.photo().and_then(Photo::cut) else {
            self.face_refused(NOT_SENT);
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

    /// The Save that waited for a picture goes on once it is open, or ends with what is wrong with it.
    /// Whether one did.
    fn go_on_saving(&mut self) -> bool {
        if self.crew_ui.mutation_pending {
            return false;
        }
        let Some(e) = self.crew_ui.editor.as_mut().filter(|e| !e.own.opens()) else { return false };
        let Some(retry) = e.own.then_save.take() else { return false };
        e.saving = false;
        match e.own.problem {
            // An edit has the square in view, which says it.
            Some(_) if e.id.is_some() => {}
            Some(problem) => self.face_refused(problem),
            None => self.save_crew_member(retry),
        }
        true
    }

    /// The form was not saved for its picture. A hire in Code that is not on screen says it in a notice
    /// too, as any hire that was refused does.
    fn face_refused(&mut self, words: &str) {
        let (behind, open) = (self.left_code_hire(), self.hire_tab_open());
        let Some(e) = &mut self.crew_ui.editor else { return };
        (e.saving, e.error) = (false, Some(words.to_owned()));
        if !behind {
            return;
        }
        let title = format!("{} couldn't be hired", e.name.text.trim());
        if !open {
            crate::crew::editor::close_editor(self);
        }
        self.toast_error(&title, words);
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
        let sent = |e: &&mut Editor| e.own.sending.as_ref().is_some_and(|(sent, _)| *sent == number);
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
            Ok(None) => self.face_refused(NOT_SENT),
            Err(refused) => {
                log::warn!("[crew.faces] the picture was not stored: {}", refused.code);
                self.face_refused(if refused.code == CLOSED { DROPPED } else { NOT_SENT });
            }
        }
    }
}

#[cfg(test)]
#[path = "own_tests.rs"]
mod tests;
