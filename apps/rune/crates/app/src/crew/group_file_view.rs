//! What the files of a group look like: the chips in its box, and the pictures and files under a
//! message. The pieces are those of a chat (`ui::composer::attachments`, `ui::chat::attachments`).

use std::rc::Rc;

use model::chat_media::ChatImage;
use model::crew_group_files::{self as files, GroupFile};
use model::crew_rooms::Message;
use rune::{El, Tx, col, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::ButtonVariant;
use ui::chat::attachments::{Stands, resource_text, tiles};
use ui::chat::picture::{Pictures, picture};
use ui::composer::attach::format_size;
use ui::composer::attachments::{Chips, attachments, drop_overlay};
use ui::composer::view::{AttachAct, OnAttachment};
use ui::markdown::Images;
use ui::overlay::PANELS;

use super::group_files::Opened;
use super::group_transcript::Page;
use super::rooms::GroupRoom;
use crate::State;
use crate::composer::Host;

/// How wide a file is at most.
const CHIP: f32 = 260.0;
/// What the host calls a picture that came without a name.
const OF_THE_HOST: [&str; 4] = ["picture.jpg", "picture.png", "picture.webp", "picture.gif"];

/// What waits in the box to go with the message, and the cards its pictures open under a pointer.
pub(super) fn staged(s: &State, t: &'static Tokens, room: &GroupRoom, host: &Host, phone: bool) -> (Option<El>, Vec<El>) {
    let mut layer = Vec::new();
    let Some(draft) = s.draft(host) else { return (None, layer) };
    let at = host.clone();
    let act: OnAttachment<State> = Rc::new(move |s: &mut State, act| s.composer_attachment(&at, act));
    let chips = Chips {
        key: &host.key(),
        attachments: &draft.attachments,
        thumbs: &s.attachment_thumbs(&draft.attachments),
        hover: draft.attachment_hover,
        phone,
        disabled: room.is_sending(),
    };
    let chips = attachments(t, &chips, &act, &mut layer);
    // On their way they stay, and cannot be taken out. They dim with the line that says so.
    let dims = room.sending_files().is_some();
    (chips.map(|chips| if dims { chips.opacity(0.6) } else { chips }), layer)
}

/// The box of a group or of Today as a place to drop files on. One that `takes` them says so while
/// they are held over it.
/// `corner` is the box's.
pub(super) fn drop_target(s: &State, t: &'static Tokens, takes: bool, host: &Host, boxed: El, corner: f32, layer: Vec<El>) -> El {
    let (dropped, hovered) = (host.clone(), host.clone());
    let is_over = takes && s.draft(host).is_some_and(|draft| draft.drop_active);
    let target = col()
        .key(format!("{}-tray", host.key()))
        .w_full()
        .child(boxed)
        .on_drop_files(move |s: &mut State, files, _| s.composer_attachment(&dropped, AttachAct::Drop(files.to_vec())))
        .on_drop_hover(move |s: &mut State, over, _| s.composer_attachment(&hovered, AttachAct::DropHover(over)))
        .children(is_over.then(|| drop_overlay(t, &host.key(), corner)));
    layer.into_iter().fold(target, |target, card| target.portal(PANELS, card))
}

/// The files of a message: its pictures as in a chat, then the others, each with its words under it
/// while it is open. None for a message without any. A teammate reads the names that came from a
/// phone, so those stand there whole, also that of a picture.
pub(super) fn files(p: &Page, message: &Message) -> Option<El> {
    if message.files.is_empty() {
        return None;
    }
    let (pictures, others): (Vec<&GroupFile>, Vec<&GroupFile>) = message.files.iter().partition(|file| file.is_picture());
    let set: Rc<[ChatImage]> = pictures.iter().map(|file| file.image(&p.group.id)).collect();
    let (open, again) = (crate::chat_lightbox::opener(), crate::chat_lightbox::again(p.s));
    let alone = pictures.len() == 1;
    let shown = pictures.iter().enumerate().map(|(n, file)| {
        let key = format!("crew-file-{}", file.id);
        let images = pictures_of(p.s, is_near(p, &key));
        let from = Pictures { images: images.as_ref(), open: Some(&open), again: again.as_ref(), clips: None, phone: p.phone };
        picture(p.t, &key, &set, n, from, alone)
    });
    let shown = (!pictures.is_empty()).then(|| tiles(shown.collect(), Stands::Own));
    let named = pictures.iter().filter(|file| message.via.is_some() && !OF_THE_HOST.contains(&file.name.as_str()));
    let named = named.map(|file| {
        let words = text(file.name.clone()).font(p.small(400.0)).color(p.t.colors.muted_foreground).wrap_anywhere();
        words.max_w(CHIP).key(format!("crew-file-{}-name", file.id))
    });
    let shown = shown.into_iter().chain(named);
    let others = others.into_iter().map(|file| other(p, file, message.via.is_some()));
    Some(col().key(format!("crew-files-{}", message.id)).min_w(0.0).gap(8.0).items_end().children(shown).children(others))
}

/// Whether a picture is asked for: it is on screen, or less than a window away from it. Its place is
/// as large before. A talk that opens is laid out from its top first, and only then goes to its end,
/// so what is near its top is not near the screen.
fn is_near(p: &Page, key: &str) -> bool {
    near(p.s, &p.talk, super::group_transcript::ENTRIES, key)
}

/// The same in the talk `talk`, whose rows are in the element `rows`.
pub(super) fn near(s: &State, talk: &str, rows: &str, key: &str) -> bool {
    let Some([_, window]) = rune::memo::layout_size("overlay-root") else { return false };
    let ends = move |[_, y, _, h]: [f32; 4]| y + h < 2.0 * window;
    let follows = !s.session.chat.reader.is_away(talk);
    if follows && rune::memo::window_layout_in_with(&ui::chat::scroll_key(talk), rows, ends) != Some(true) {
        return false;
    }
    near_window(key)
}

/// Whether an element is less than a window away from being seen.
pub(super) fn near_window(key: &str) -> bool {
    let Some([_, window]) = rune::memo::layout_size("overlay-root") else { return false };
    let near = move |[_, y, _, h]: [f32; 4]| y + h > -window && y < 2.0 * window;
    rune::memo::window_layout_with(key, near) == Some(true)
}

/// The pictures that are here. One that is `near` and not here yet is asked for.
fn pictures_of(s: &State, near: bool) -> Option<Images> {
    let store = s.session.chat.images.clone()?;
    Some(Rc::new(move |src: &str| if near { store.get(src) } else { store.kept(src) }))
}

/// A file that is no picture: its name and size, and under it what it says once it was pressed.
fn other(p: &Page, file: &GroupFile, whole: bool) -> El {
    let opened = p.room.opened.get(&file.id);
    let under = match opened {
        None | Some(Opened::Reading) => None,
        Some(Opened::Failed) => Some(quiet(p, files::NOT_READ)),
        Some(Opened::Here(bytes)) => Some(content(p, file, bytes)),
    };
    col().key(format!("crew-file-{}-all", file.id)).min_w(0.0).gap(6.0).items_end().child(chip(p, file, opened, whole)).children(under)
}

fn chip(p: &Page, file: &GroupFile, opened: Option<&Opened>, whole: bool) -> El {
    let c = &p.t.colors;
    let size = format_size(file.size);
    let glyph = match opened {
        Some(Opened::Reading) => ui::Spinner::new().size(16.0).label("Opening the file").build(c.muted_foreground, false),
        _ => icon(&i::FILE_TEXT, 16.0).color(c.muted_foreground),
    };
    let name = text(file.name.clone()).font(p.small(500.0)).color(c.foreground);
    let words = col()
        .shrink()
        .min_w(0.0)
        .child(if whole { name.wrap_anywhere() } else { name.single_line().truncate() })
        .child(text(size.clone()).font(p.small(400.0)).color(c.muted_foreground).single_line());
    let (group, id) = (p.group.id.clone(), file.id.clone());
    let chip = row().key(format!("crew-file-{}", file.id)).role("button").label(format!("{}, {size}", file.name)).help(file.name.clone());
    // In Crew it opens over the conversation (`viewer`), so there is nothing under it to open.
    let chip = if p.s.in_crew() { chip } else { chip.expanded(matches!(opened, Some(Opened::Here(_)))) };
    chip
        .focusable(true)
        .focus_ring(2.0, 2.0, c.focus_ring)
        .max_w(CHIP)
        .min_h(if p.phone { 48.0 } else { 44.0 })
        .px(10.0)
        .py(4.0)
        .gap(10.0)
        .items_center()
        .radius(8.0)
        .border(1.0, c.border)
        .fill(c.background)
        .hover(c.row_hover)
        .child(glyph)
        .child(words)
        .on_press(move |s: &mut State| s.press_group_file(&group, &id))
}

/// What an opened file says, and the way to keep a copy.
fn content(p: &Page, file: &GroupFile, bytes: &[u8]) -> El {
    let shown = match files::words(bytes) {
        Ok(words) => resource_text(p.t, &format!("crew-file-{}-text", file.id), &file.name, words),
        Err(why) => quiet(p, why),
    };
    let (group, saved) = (p.group.id.clone(), file.clone());
    let save = p
        .small_button(files::SAVE.to_owned(), ButtonVariant::Ghost)
        .build(p.t)
        .key(format!("crew-file-{}-save", file.id))
        .on_press(move |s: &mut State, tx: &mut Tx| s.save_group_file(&group, &saved, tx));
    col().min_w(0.0).w_full().gap(4.0).items_start().child(shown).child(super::talk::flush(save, p.phone))
}

fn quiet(p: &Page, words: &str) -> El {
    text(words.to_owned()).role("status").font(p.small(400.0)).color(p.t.colors.muted_foreground).wrap()
}
