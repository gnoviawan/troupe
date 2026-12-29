//! One file that a teammate made, as a row: its picture or the icon of its kind, its name, what it is
//! or what became of it, a button and a "⋯". It is 64 high in every state, so nothing under it moves.

use model::crew_made::{self as made, Press, Room, Row, Who};
use model::crew_viewer::LAST_WORD;
use rune::{El, Image, col, el, icon, text};
use theme::icons as i;
use troupe_protocol::ws::{CrewMadeFile, CrewMadeKind as Kind, CrewMadeState as Is};
use ui::{Button, ButtonSize, ButtonVariant};

use crate::crew::about::folder_actions_offered;
use super::open::Held;
use crate::crew::talk::{Look, file_name};
use crate::crew::works_group::Spot;
use crate::State;

pub(super) const WIDEST: f32 = 460.0;
pub(super) const HIGH: f32 = 64.0;
/// The side of the picture.
const SIDE: f32 = 48.0;
const CORNER: f32 = 6.0;
/// Under this width a phone has no room for a sentence beside a button.
const NARROW: f32 = 360.0;

/// Where a row stands.
pub(super) struct Under<'a> {
    pub s: &'a State,
    pub look: Look,
    /// Whose answer it is under.
    pub member: Option<&'a str>,
    pub group: Option<&'a str>,
    /// The talk it scrolls with, and the key of what is in that.
    pub talk: Option<(String, String)>,
}

impl<'a> Under<'a> {
    pub fn answer(s: &'a State, look: Look, chat: &'a str, spot: Spot<'a>) -> Self {
        let member = s.crew_chat_member(chat).map(|member| member.id.as_str());
        let (group, talk) = match spot {
            Spot::Group(page) => (Some(page.group.id.as_str()), Some((page.talk.clone(), crate::crew::group_transcript::ENTRIES.to_owned()))),
            Spot::Chat(_) if s.in_crew() => (None, Some((chat.to_owned(), crate::crew::transcript::rows_key(chat)))),
            Spot::Chat(_) => (None, None),
        };
        Self { s, look, member, group, talk }
    }

    /// Whether its picture is worth asking for.
    fn is_near(&self, key: &str) -> bool {
        match &self.talk {
            Some((talk, rows)) => crate::crew::group_file_view::near(self.s, talk, rows, key),
            None => crate::crew::group_file_view::near_window(key),
        }
    }

    fn words(&self, row: &Row, room: Room) -> Option<String> {
        let (s, file) = (self.s, &row.file);
        let maker = s.maker_name(file);
        let past = s.crew.loaded && !s.crew.members.iter().any(|member| member.id == file.member_id);
        let other = self.member.is_some_and(|member| member != file.member_id);
        let changer = file.changed_by.as_deref().and_then(|id| s.crew.members.iter().find(|member| member.id == id));
        let who = Who { maker: &maker, other, past, changer: changer.map(|member| member.name.as_str()) };
        let too_big = if folder_actions_offered(s) { None } else { made::too_big(file, who, self.look.phone) };
        too_big.or_else(|| made::words(row, who, room))
    }
}

fn room(look: Look) -> Room {
    match rune::memo::layout_size("overlay-root") {
        _ if !look.phone => Room::Wide,
        Some([w, _]) if w < NARROW => Room::Narrow,
        _ => Room::Phone,
    }
}

/// `item` is its number in the folder or the list whose files are shown.
pub(super) fn card(under: &Under, row: &Row, item: Option<u32>) -> El {
    let (look, file) = (under.look, &row.file);
    let c = &look.t.colors;
    let key = row_key(file, item);
    let lost = matches!(file.state, Is::Gone | Is::Away);
    let title = made::title(file);
    let held = Held { file: file.clone(), item, group: under.group.map(str::to_owned) };
    let room = room(look);
    // The narrowest phone has 117 px for the name, which is twelve letters and the "…".
    let last_word = if room == Room::Narrow { 12 } else { LAST_WORD };
    // Where the line breaks, the dot between two facts stays with the first.
    let said = under.words(row, room).map(|words| words.replace(" \u{b7}", "\u{a0}\u{b7}"));
    let said = said.map(|words| text(words).font(look.small(400.0)).color(c.muted_foreground).wrap_anywhere().max_lines(2));
    let words = col()
        .key("words")
        .grow(1.0)
        .min_w(0.0)
        .child(file_name(&title, last_word, look.body(500.0), if lost { c.muted_foreground } else { c.foreground }))
        .children(said);
    let press = made::press(file, folder_actions_offered(under.s));
    let busy = under.s.crew_ui.made.handing.is_busy(&held);
    let open = press.map(|press| button(under, &key, &held, press, busy, room));
    let more = (!made::more(file, folder_actions_offered(under.s), under.s.can_ask_about(&held)).is_empty()).then(|| more(look, &key, &title, &held));
    let ends: Vec<El> = [open, more].into_iter().flatten().collect();
    // As wide as the row is without its buttons. A screen reader and the keyboard have the button.
    let front = rune::row()
        .key(format!("{key}-front"))
        .role("presentation")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .pl(7.0)
        .gap(10.0)
        .items_center()
        .child(picture(under, &key, file, item))
        .child(words);
    let out = rune::row().key(key);
    let (out, front) = match press.filter(|_| !busy) {
        Some(press) => {
            let out = if look.phone { out } else { out.hover(c.foreground.alpha(0.03)) };
            (out, front.on_background_press(move |s: &mut State| s.press_made(&held, press)))
        }
        None => (out, front),
    };
    out
        .role("listitem")
        .w_full()
        .h(HIGH)
        .pr(7.0)
        .gap(10.0)
        .items_center()
        .radius(10.0)
        .fill(c.card)
        .border(1.0, c.border)
        .child(front)
        .children((!ends.is_empty()).then(|| rune::row().key("ends").gap(2.0).items_center().shrink_by(0.0).children(ends)))
}

/// The key of a row. A number and not the name, which would leave this page with it.
pub(super) fn row_key(file: &CrewMadeFile, item: Option<u32>) -> String {
    match item {
        Some(item) => format!("crew-made-row-{}-{item}", file.id),
        None => format!("crew-made-row-{}", file.id),
    }
}

/// The place of the picture: the icon of the kind, until the file itself is there.
fn picture(under: &Under, key: &str, file: &CrewMadeFile, item: Option<u32>) -> El {
    let t = under.look.t;
    let place = el()
        .key("picture")
        .size(SIDE, SIDE)
        .shrink_by(0.0)
        .radius(CORNER)
        .clip_rounded(CORNER)
        .fill(t.colors.foreground.alpha(0.06))
        .a11y_hidden();
    let shown = made::has_picture(file, under.s.made_light(under.look.phone)).then(|| under.s.made_picture(file, item, || under.is_near(key))).flatten();
    let shown = shown.as_ref().filter(|image| is_drawn(image)).and_then(|image| Some((image, image.size()?)));
    if let Some((image, size)) = shown {
        let [x, y, w, h] = covers(size, file.kind == Kind::Pdf);
        let picture = el().key(format!("{key}-picture")).pin(Some(x), Some(y), None, None).size(w, h).pixels(image.pixels());
        return place.child(picture).child(ui::paint::hairline(t, CORNER));
    }
    let glyph = match file.kind {
        Kind::Folder | Kind::List => i::folder(&file.name, false, false, t.dark),
        _ => i::file(made::icon_name(file), t.dark),
    };
    place.center().child(icon(glyph, 24.0))
}

fn is_drawn(image: &Image) -> bool {
    image.is_ready() && image.error().is_none()
}

/// Where a picture of `size` is drawn so that it covers its place: from the left and from the top, then
/// its width and height. A page and a long picture show where they begin.
fn covers(size: [u32; 2], page: bool) -> [f32; 4] {
    let [w, h] = size.map(|side| side.max(1) as f32);
    let scale = SIDE / w.min(h);
    let (w, h) = (w * scale, h * scale);
    let top = if page || h > 2.0 * w { 0.0 } else { (SIDE - h) / 2.0 };
    [((SIDE - w) / 2.0).round(), top.round(), w, h]
}

fn button(under: &Under, key: &str, held: &Held, press: Press, busy: bool, room: Room) -> El {
    let look = under.look;
    let words = made::press_words(press, &held.file);
    let glyph = match press {
        Press::Again if look.phone => Some(&i::REFRESH_CW),
        Press::Copy if look.phone => Some(&i::DOWNLOAD),
        // A word would leave the name three letters there.
        Press::Open if room == Room::Narrow => Some(&i::EYE),
        Press::OwnApp if room == Room::Narrow => Some(&i::EXTERNAL_LINK),
        Press::Show | Press::List if room == Room::Narrow => Some(&i::FOLDER_OPEN),
        _ => None,
    };
    let button = match glyph {
        Some(glyph) => Button::icon_only(glyph, words, ButtonSize::IconLg).loading(busy),
        None => {
            // Beside it stands what became of the file, and a phone has no room for both.
            let short = match press {
                Press::Open | Press::OwnApp if look.phone => "Open",
                _ => words,
            };
            Button::new(short).size(if look.phone { ButtonSize::Touch } else { ButtonSize::Xs }).disabled(busy)
        }
    };
    let held = held.clone();
    button
        .variant(ButtonVariant::Secondary)
        .build(look.t)
        .label(format!("{words}: {}", made::title(&held.file)))
        .min_h(if look.phone { 44.0 } else { 28.0 })
        .shrink_by(0.0)
        .key(format!("{key}-press"))
        .on_press(move |s: &mut State| s.press_made(&held, press))
}

fn more(look: Look, key: &str, title: &str, held: &Held) -> El {
    let (anchor, held) = (format!("{key}-more"), held.clone());
    let size = if look.phone { ButtonSize::IconLg } else { ButtonSize::IconXs };
    let button = Button::icon_only(&i::MORE_HORIZONTAL, format!("More for {title}"), size).variant(ButtonVariant::Ghost);
    let button = if look.phone { button } else { button.side(28.0) };
    button
        .rest_ink(look.t.colors.muted_foreground)
        .build(look.t)
        .shrink_by(0.0)
        .key(anchor.clone())
        .on_press(move |s: &mut State| s.open_made_menu(held.clone(), anchor.clone()))
}

/// What brings the files past the first three, and puts them away again.
pub(super) fn rest(look: Look, key: &str, rest: usize, open: bool) -> El {
    let words = match rest {
        _ if open => "Show fewer".to_owned(),
        1 => "1 more file".to_owned(),
        _ => format!("{rest} more files"),
    };
    let toggled = key.to_owned();
    let button = Button::new(words)
        .variant(ButtonVariant::Ghost)
        .size(if look.phone { ButtonSize::Touch } else { ButtonSize::Xs })
        .rest_ink(look.t.colors.muted_foreground)
        .build(look.t)
        .expanded(open)
        .key(format!("{key}-rest"))
        .on_press(move |s: &mut State| s.session.chat.reader.toggle_tool(&toggled));
    rune::row().key("rest").child(crate::crew::talk::flush(button, look.phone))
}
