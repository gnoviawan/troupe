//! The file a request would send, on the request's card. Everybody who draws a card has it from here.
//! Its frame has its size before anything of the file is here, and the whole picture lies in it, so
//! nothing on the card moves when it comes. What the card can't show is said in the frame.
//!
//! A yes is for the files that the card had as it was drawn ([`PicturesUi::drawn`]), and never for
//! what the list has by the time of the press: the computer refuses a yes that names other ones. How
//! many the person really had before them is another thing ([`PicturesUi::seen`]) and only said.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use model::crew_requests::{ApprovalRequest, FileKind, FileState, RequestFile};
use model::crew_sources::Source;
use model::crew_viewer::{LAST_WORD, Shown};
use rune::{Align, Cursor, El, Image, Span, SurfaceFit, TextStyle, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::paint::hairline;
use ui::type_::{TEXT_SM_MEDIUM, sans};
use ui::{Button, ButtonSize, ButtonVariant};

use super::approval_finding::over_buttons;
use super::talk::file_name;
use super::viewer::Handed;
use crate::State;
use crate::composer::Host;

#[path = "approval_pages.rs"]
mod pages;

/// The frame beside the words, over them on a phone, where it is as wide as they are, and beside them
/// in a narrow pane of Code.
const WIDE: [f32; 2] = [168.0, 210.0];
const SMALL: [f32; 2] = [72.0, 90.0];
const GAP: f32 = 16.0;
const CORNER: f32 = 8.0;
/// The least room for words beside the frame. Under it the frame is the small one.
const WORDS: f32 = 200.0;
/// What a card and its pane take of a pane's width.
const AROUND: f32 = 70.0;
/// Between two things over the buttons.
const LINES_GAP: f32 = 12.0;
/// How high the arrows are, and how high a finger needs them.
const BAR: f32 = 28.0;
const TOUCH_BAR: f32 = 44.0;

/// How long the frame waits for a file before it says so.
pub(super) const MOMENT: f64 = 1.0;

/// How long a file has been coming.
#[derive(Clone, Copy, Default)]
pub(super) struct Coming {
    /// Its first look. None until there was one, and a scene that holds the first moment has one
    /// that lies ahead.
    pub since: Option<f64>,
    /// Longer than [`MOMENT`].
    pub long: bool,
}

#[derive(Default)]
pub struct PicturesUi {
    /// The file in the frame, by its request. Without one here it is the first.
    at: BTreeMap<String, String>,
    /// The files that were there to see in a frame.
    seen: RefCell<BTreeSet<String>>,
    /// The files on each card as it was drawn last.
    drawn: RefCell<BTreeMap<String, Vec<String>>>,
    /// How wide the contents of a card are, by the list it stands in.
    widths: BTreeMap<String, f32>,
    pub(super) pages: pages::Pages,
    /// The files that a frame waits for.
    pub(super) coming: RefCell<BTreeMap<String, Coming>>,
}

impl PicturesUi {
    /// Forgets what no waiting request of `requests` has any more.
    pub(super) fn keep(&mut self, requests: &[ApprovalRequest]) {
        let waits = |id: &String| requests.iter().any(|r| r.is_pending() && r.request_id == *id);
        self.at.retain(|id, _| waits(id));
        self.drawn.get_mut().retain(|id, _| waits(id));
        let files: BTreeSet<&String> = requests.iter().flat_map(|r| &r.files).map(|file| &file.id).collect();
        self.seen.get_mut().retain(|id| files.contains(id));
        self.coming.get_mut().retain(|id, _| files.contains(id));
        self.pages.keep(|key| matches!(Source::of_key(key), Some(Source::Asked { file, .. }) if files.contains(&file)));
    }
}

/// The key under which the bytes of `file` are read, kept and opened, here and in the viewer.
fn source(r: &ApprovalRequest, file: &RequestFile) -> Source {
    Source::Asked { request: r.request_id.clone(), file: file.id.clone() }
}

/// What stands in the frame.
enum Stand {
    Coming,
    Here(Image),
    /// Why there is no picture, and what a press does.
    Not(String, Press),
}

enum Press {
    Nothing,
    /// Opens this address, after a question.
    Address(String),
    Again,
}

/// The first page of a PDF, or the picture. The outer None is one that is on its way.
fn image(s: &State, r: &ApprovalRequest, file: &RequestFile) -> Option<Option<Image>> {
    let key = source(r, file).key();
    if file.kind == FileKind::Pdf {
        return s.crew_ui.approval.pictures.pages.get(&key);
    }
    let store = s.session.chat.images.as_ref()?;
    if store.has_failed(&key) {
        return Some(None);
    }
    let image = store.kept(&key)?;
    if image.error().is_some() {
        return Some(None);
    }
    image.is_ready().then_some(Some(image))
}

/// The host has it for this device, and it can't be read here.
fn is_broken(s: &State, r: &ApprovalRequest, file: &RequestFile) -> bool {
    file.state == FileState::Ready && matches!(image(s, r, file), Some(None))
}

fn stand(s: &State, r: &ApprovalRequest, file: &RequestFile) -> Stand {
    if let Some(says) = file.trouble() {
        return Stand::Not(says, file.address().map_or(Press::Nothing, |at| Press::Address(at.to_owned())));
    }
    if file.state != FileState::Ready {
        return Stand::Coming;
    }
    match image(s, r, file) {
        Some(Some(image)) => Stand::Here(image),
        Some(None) => Stand::Not(file.not_read(), Press::Again),
        None => Stand::Coming,
    }
}

/// Whether something goes along that this card can't show, so that the yes says "Post anyway".
pub(super) fn hides_a_file(s: &State, r: &ApprovalRequest) -> bool {
    r.hides_a_file() || r.framed().any(|file| is_broken(s, r, file))
}

/// What a yes of the card is for. The buttons take no press for a moment after it is another thing.
/// A file that only came to be read is the same one.
pub(super) fn stands_for(s: &State, r: &ApprovalRequest) -> String {
    if r.files.is_empty() {
        return String::new();
    }
    let ids: Vec<&str> = r.files.iter().map(|file| file.id.as_str()).collect();
    format!(" {} {}", hides_a_file(s, r), ids.join(" "))
}

/// The least width of the yes, so that the buttons beside it stay where they are when it comes to
/// say "Post anyway". None for a card without a frame.
pub(super) fn yes_width(r: &ApprovalRequest) -> Option<f32> {
    r.framed().next()?;
    // The sides of a button of the usual size.
    Some(rune::text::measure(r.anyway(), &[], TEXT_SM_MEDIUM, None).0.ceil() + 32.0)
}

/// Where the frame stands.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Beside,
    /// Over the words, on a phone.
    Over,
    Small,
}

/// A card's frame, with the file in it.
struct Frame<'a> {
    s: &'a State,
    t: &'static Tokens,
    r: &'a ApprovalRequest,
    list: &'a str,
    place: Place,
    file: &'a RequestFile,
    /// Its number among those that have a frame, and how many have one.
    at: usize,
    of: usize,
}

impl<'a> Frame<'a> {
    /// None for a request without a file to show, which is every one of an older computer.
    fn new(s: &'a State, t: &'static Tokens, r: &'a ApprovalRequest, phone: bool, list: &'a str) -> Option<Self> {
        let of = r.framed().count();
        let picked = s.crew_ui.approval.pictures.at.get(&r.request_id);
        let at = r.framed().position(|file| Some(&file.id) == picked).unwrap_or(0);
        let file = r.framed().nth(at)?;
        let place = match room(s, r, list) {
            _ if phone => Place::Over,
            Some(room) if room < WIDE[0] + GAP + WORDS => Place::Small,
            _ => Place::Beside,
        };
        Some(Self { s, t, r, list, place, file, at, of })
    }

    fn key(&self, part: &str) -> String {
        format!("crew-approval-picture{part}-{}", self.r.request_id)
    }

    /// That this is another one than was here, on a phone: right over the buttons, where the eye is
    /// after a press. The frame gives them the room, so the buttons stay where they are.
    fn new_over_buttons(&self) -> Option<(String, f32)> {
        let says = self.file.new_words().filter(|_| self.place == Place::Over)?;
        let width = self.s.crew_ui.approval.pictures.widths.get(self.list).copied().unwrap_or(320.0);
        let (_, height) = rune::text::measure(&says, &[], over_buttons_font(), Some(width));
        Some((says, height))
    }

    fn height(&self) -> f32 {
        match self.place {
            Place::Beside => WIDE[1],
            Place::Small => SMALL[1],
            Place::Over => WIDE[1] - self.new_over_buttons().map_or(0.0, |(_, height)| height + LINES_GAP),
        }
    }

    fn words_font(&self) -> TextStyle {
        match self.place {
            Place::Beside => sans(12.0, 400.0, 16.0),
            Place::Over => sans(15.0, 400.0, 22.0),
            // They stand under the row, as wide as the card.
            Place::Small => sans(14.0, 400.0, 20.0),
        }
    }

    fn view(&self) -> El {
        let t = self.t;
        let frame = col().key(self.key("")).h(self.height()).shrink_by(0.0).radius(CORNER).clip_rounded(CORNER).fill(t.colors.foreground.alpha(0.06));
        let frame = match self.place {
            Place::Beside => frame.w(WIDE[0]),
            Place::Small => frame.w(SMALL[0]),
            Place::Over => frame.w_full(),
        };
        let says = self.file.new_words().filter(|_| self.place == Place::Beside);
        let says = says.map(|says| self.new_words(says, sans(12.0, 400.0, 16.0)).px(10.0).py(8.0));
        let arrows = (self.of > 1 && self.place != Place::Small).then(|| self.arrows());
        frame.child(self.inside()).children(says).children(arrows).child(hairline(t, CORNER))
    }

    fn new_words(&self, says: String, font: TextStyle) -> El {
        text(says).key(self.key("-new")).role("alert").font(font).color(self.t.colors.warning).wrap()
    }

    /// Notes whether the frame waits for its file. True when that takes long.
    fn waits(&self, is_coming: bool) -> bool {
        let mut coming = self.s.crew_ui.approval.pictures.coming.borrow_mut();
        if is_coming {
            return coming.entry(self.file.id.clone()).or_default().long;
        }
        coming.remove(&self.file.id);
        false
    }

    /// The picture, whole and as large as its place. None is blown up.
    fn inside(&self) -> El {
        let c = &self.t.colors;
        let area = col().key(self.key("-open")).w_full().grow(1.0).min_h(0.0).center();
        let name = &self.file.name;
        let stand = stand(self.s, self.r, self.file);
        let is_long = self.waits(matches!(stand, Stand::Coming));
        let coming = |area: El| {
            let glyph = if self.file.kind == FileKind::Pdf { &i::FILE_TEXT } else { &i::IMAGE_ICON };
            // The icon has the middle, with and without words under it.
            let half = || col().w_full().h(0.0).grow(1.0).items_center();
            let words = (is_long && self.place != Place::Small).then(|| {
                let words = text(self.file.still_coming()).key(self.key("-says")).role("status").font(self.words_font());
                words.color(c.muted_foreground).wrap().align(Align::Center).px(10.0).pt(8.0)
            });
            area.role("group")
                .label(name.clone())
                .child(half())
                .child(icon(glyph, 16.0).color(c.muted_foreground).shrink_by(0.0).a11y_hidden())
                .child(half().children(words))
        };
        let id = self.r.request_id.clone();
        let file = self.file.id.clone();
        if self.file.state == FileState::Ready {
            // Also when it is here: the store lets go of what nobody asks for.
            self.s.crew_request_file_wanted(self.r, self.file);
        }
        match stand {
            Stand::Coming => coming(area),
            Stand::Here(image) => {
                self.s.crew_ui.approval.pictures.seen.borrow_mut().insert(self.file.id.clone());
                let [w, h] = image.size().unwrap_or([1, 1]).map(|side| side.max(1) as f32);
                let picture = el().key(self.key("-shown")).w_full().grow(1.0).min_h(0.0).max_w(w).max_h(h).pixels_fit(image.pixels(), SurfaceFit::Fit);
                area.child(picture)
                    .cursor(Cursor::ZoomIn)
                    .help(name.clone())
                    .role("button")
                    .label(format!("Open {}: {name}", self.file.noun()))
                    .focusable(true)
                    .on_press(move |s: &mut State| s.crew_open_request_file(&id, &file))
            }
            // Its words stand under the small frame.
            Stand::Not(..) if self.place == Place::Small => coming(area),
            Stand::Not(says, press) => self.trouble(area, &says, press),
        }
    }

    fn trouble(&self, area: El, says: &str, press: Press) -> El {
        let c = &self.t.colors;
        let wide = self.place == Place::Over;
        let font = self.words_font();
        let line = |says: &str| {
            let words = text(says.to_owned()).role("status").font(font).color(c.foreground).wrap_anywhere();
            if self.place == Place::Small { words } else { words.align(Align::Center) }
        };
        // Where it is has a line of its own, so that no address breaks inside a word.
        let place = self.file.place().and_then(|place| says.split_once(&place)).zip(self.file.whole_place());
        let words = match place {
            None => line(says).key(self.key("-says")),
            Some(((before, after), place)) => {
                let is_link = matches!(press, Press::Address(_));
                let link = is_link.then(|| Span::new(0, place.len()).color(c.foreground).underline(c.muted_foreground));
                let place = file_name(place, LAST_WORD, font, c.foreground).key(self.key("-place")).max_w_full().spans(link.into_iter().collect::<Vec<_>>());
                let after = after.trim_start_matches(['.', ' ']);
                let lines = col().w_full().min_w(0.0).gap(4.0).child(line(before.trim_end()).key(self.key("-says"))).child(place);
                let lines = lines.children((!after.is_empty()).then(|| line(after)));
                if self.place == Place::Small { lines.items_start() } else { lines.items_center() }
            }
        };
        let words = if self.place == Place::Small { words } else { words.px(if wide { 24.0 } else { 10.0 }) };
        let id = self.r.request_id.clone();
        let file = self.file.id.clone();
        let area = area.radius(CORNER).focus_ring(2.0, -2.0, c.focus_ring);
        match press {
            Press::Nothing => area.child(words),
            Press::Address(address) => area
                .child(words)
                .role("link")
                .label(says.to_owned())
                .help(address.clone())
                .focusable(true)
                .hover(c.row_hover)
                .on_press(move |s: &mut State| s.request_link_open(&address)),
            Press::Again => {
                let again = text("Try again").font(TextStyle { weight: 500.0, ..font }).color(c.foreground).single_line();
                area.child(col().gap(6.0).center().child(words).child(again))
                    .role("button")
                    .label(format!("{says} Try again"))
                    .focusable(true)
                    .hover(c.row_hover)
                    .on_press(move |s: &mut State| s.crew_request_file_again(&id, &file))
            }
        }
    }

    /// "1 of 4" between two arrows, in the frame and never over the picture.
    fn arrows(&self) -> El {
        let phone = self.place == Place::Over;
        let arrow = |glyph: &'static rune::Icon, words: &str, to: Option<&RequestFile>, part: &str| {
            let button = Button::icon_only(glyph, words, if phone { ButtonSize::IconLg } else { ButtonSize::IconSm });
            // Without more reach than it shows, or a press on the picture would hit it.
            let button = if phone { button } else { button.side(24.0) };
            let button = button.variant(ButtonVariant::Ghost).disabled(to.is_none()).build(self.t).key(self.key(part));
            let (id, to) = (self.r.request_id.clone(), to.map(|file| file.id.clone()));
            match to {
                Some(to) => button.on_press(move |s: &mut State| {
                    s.crew_ui.approval.pictures.at.insert(id.clone(), to.clone());
                }),
                None => button,
            }
        };
        let before = self.at.checked_sub(1).and_then(|at| self.r.framed().nth(at));
        let count = text(format!("{} of {}", self.at + 1, self.of)).key(self.key("-at")).font(self.words_font()).color(self.t.colors.muted_foreground).single_line();
        row()
            .w_full()
            .h(if phone { TOUCH_BAR } else { BAR })
            .shrink_by(0.0)
            .px(if phone { 0.0 } else { 2.0 })
            .items_center()
            .justify_between()
            .child(arrow(&i::CHEVRON_LEFT, "The one before", before, "-before"))
            .child(count)
            .child(arrow(&i::CHEVRON_RIGHT, "The next one", self.r.framed().nth(self.at + 1), "-next"))
    }

    /// What has no room in the small frame: the arrows, and what is to be said.
    fn under(&self) -> Vec<El> {
        if self.place != Place::Small {
            return Vec::new();
        }
        let says = match stand(self.s, self.r, self.file) {
            Stand::Not(says, press) => {
                Some(self.trouble(col().key(self.key("-press")).w_full(), &says, press))
            }
            Stand::Coming | Stand::Here(_) => self.file.new_words().map(|says| self.new_words(says, self.words_font())),
        };
        let arrows = (self.of > 1).then(|| row().child(self.arrows().w(120.0)));
        arrows.into_iter().chain(says).collect()
    }
}

/// How wide the contents of the card are in `list`, as they were drawn last, and before that what
/// its pane leaves them. None when nobody knows, as for the first card in a new window.
fn room(s: &State, r: &ApprovalRequest, list: &str) -> Option<f32> {
    if let Some(width) = s.crew_ui.approval.pictures.widths.get(list) {
        return Some(*width);
    }
    let chat = || s.session.composer.widths.get(&Host::Chat(r.session_id.clone())).copied();
    let pane = if s.in_crew() { None } else { chat() };
    let pane = pane.unwrap_or_else(|| s.crew_ui.pane_width.get());
    (pane > 0.0).then_some(pane - AROUND)
}

/// Lines over the buttons on a phone, the only place where the frame gives them its room.
const fn over_buttons_font() -> TextStyle {
    super::approval_finding::words_font(true)
}

/// The contents of a card with the files that go along: beside the words, on a phone over them.
/// `words` is what the card has without them, the field for another text included.
pub(super) fn beside(s: &State, t: &'static Tokens, r: &ApprovalRequest, words: Option<El>, phone: bool, list: &str) -> Option<El> {
    if !r.files.is_empty() {
        let ids = r.files.iter().map(|file| file.id.clone()).collect();
        s.crew_ui.approval.pictures.drawn.borrow_mut().insert(r.request_id.clone(), ids);
    }
    let Some(frame) = Frame::new(s, t, r, phone, list) else { return words };
    let picture = frame.view();
    let inside = if phone {
        col().gap(10.0).child(picture).children(words)
    } else {
        let gap = if frame.place == Place::Small { 12.0 } else { GAP };
        let words = col().grow(1.0).min_w(0.0).children(words);
        col().gap(10.0).child(row().w_full().gap(gap).items_start().child(picture).child(words)).children(frame.under())
    };
    let list = list.to_owned();
    let inside = inside.w_full().on_layout_tx(move |s: &mut State, [_, _, width, _], tx| {
        let known = s.crew_ui.approval.pictures.widths.insert(list.clone(), width);
        if known.is_some_and(|known| (known - width).abs() < 0.5) {
            tx.live_only();
        }
    });
    Some(col().w_full().child(inside))
}

/// Over the buttons: how many of several were seen, and on a phone that one is new.
pub(super) fn lines(s: &State, t: &'static Tokens, r: &ApprovalRequest, phone: bool, list: &str) -> Vec<El> {
    let id = &r.request_id;
    let seen = s.crew_ui.approval.pictures.seen.borrow();
    let seen = r.framed().filter(|file| seen.contains(&file.id)).count();
    let count = r.seen_words(seen).map(|words| {
        over_buttons(words, phone).color(t.colors.muted_foreground).wrap().role("status").key(format!("crew-approval-seen-{id}"))
    });
    let frame = Frame::new(s, t, r, phone, list);
    let new = frame.and_then(|frame| frame.new_over_buttons().map(|(says, height)| frame.new_words(says, over_buttons_font()).min_h(height)));
    count.into_iter().chain(new).collect()
}

/// Whether the card has a frame, so that its contents always have one place.
pub(super) fn has_frame(r: &ApprovalRequest) -> bool {
    r.framed().next().is_some()
}

impl State {
    /// Notes since when each frame waits. True when one begins to say so.
    pub(super) fn crew_pictures_wait_tick(&mut self, now: f64, tx: &mut rune::Tx) -> bool {
        let mut told = false;
        for file in self.crew_ui.approval.pictures.coming.get_mut().values_mut().filter(|file| !file.long) {
            let since = *file.since.get_or_insert(now);
            file.long = now >= since + MOMENT;
            told |= file.long;
            if !file.long && since <= now {
                tx.wake_at(since + MOMENT);
            }
        }
        told
    }

    /// The ids of the files that the card of `id` had as it was drawn, for the host to compare with
    /// those it has. None for a request without files, as an older host has them all.
    pub(crate) fn crew_files_answered(&self, id: &str) -> Option<Vec<String>> {
        self.crew_ui.approvals.get(id).filter(|r| !r.files.is_empty())?;
        // A card that was not drawn showed nothing, and then no yes counts for it.
        Some(self.crew_ui.approval.pictures.drawn.borrow().get(id).cloned().unwrap_or_default())
    }

    /// The files of each request that waits, before a new list takes its place.
    pub(super) fn crew_files_known(&self) -> BTreeMap<String, BTreeSet<String>> {
        let waiting = self.crew_ui.approvals.pending().filter(|r| !r.files.is_empty());
        waiting.map(|r| (r.request_id.clone(), r.files.iter().map(|file| file.id.clone()).collect())).collect()
    }

    /// A file that took the place of one in `known` comes into the frame, as the first of them.
    pub(super) fn crew_files_changed(&mut self, known: &BTreeMap<String, BTreeSet<String>>) {
        let approval = &mut self.crew_ui.approval;
        approval.pictures.keep(&self.crew_ui.approvals.requests);
        for (id, had) in known {
            let new = self.crew_ui.approvals.get(id).and_then(|r| r.framed().find(|file| !had.contains(&file.id)));
            if let Some(file) = new {
                log::info!("[crew.approvals] a file of a request is another one now");
                approval.pictures.at.insert(id.clone(), file.id.clone());
            }
        }
    }

    /// A press on the picture. The viewer reads it under the same key, so it opens what is on the card.
    pub(crate) fn crew_open_request_file(&mut self, request: &str, file: &str) {
        let Some(r) = self.crew_ui.approvals.get(request) else { return };
        let Some(file) = r.files.iter().find(|one| one.id == file) else { return };
        let kind = if file.kind == FileKind::Pdf { "pdf" } else { "picture" };
        let handed = Handed {
            by: self.crew_approval_member(r).map(|member| member.name.clone()),
            kind: Some(Shown::told(kind, &file.name)),
            size: file.size,
            ..Handed::of(&source(r, file), &file.name)
        };
        self.view_file(handed);
    }

    /// "Try again" on a file that the computer has and that did not come.
    fn crew_request_file_again(&mut self, request: &str, file: &str) {
        let key = Source::Asked { request: request.to_owned(), file: file.to_owned() }.key();
        self.crew_ui.approval.pictures.pages.again(&key);
        if let Some(store) = &self.session.chat.images {
            store.ask_again(&key);
        }
    }

    /// A file is asked for by being drawn.
    fn crew_request_file_wanted(&self, r: &ApprovalRequest, file: &RequestFile) {
        let key = source(r, file).key();
        if file.kind == FileKind::Pdf {
            self.crew_ui.approval.pictures.pages.want(&key);
        } else if let Some(store) = &self.session.chat.images {
            store.get(&key);
        }
    }
}

#[cfg(test)]
#[path = "approval_picture_tests.rs"]
mod tests;
