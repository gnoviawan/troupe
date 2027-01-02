//! A message's attachments (`MediaBlocks` in `ChatMessage.tsx`): its pictures (`picture`), which
//! open the image viewer, other files as cards with their kind's glyph (`FileCard`), and embedded
//! text in a scrolling block (`ResourceText`). The user's message and replies draw them, and so do tool results.

use std::rc::Rc;

use model::chat_media::{Attachment, ChatImage};
use rune::{El, col, row, text};
use theme::Tokens;
use theme::icons as i;

use super::picture::{Pictures, TILE, marked, picture};
use crate::ThinBar as _;
use crate::type_::MONO_XS_RELAXED;

/// Opens the image viewer on a set of images at one of them.
pub type OnImageOpen<S> = Rc<dyn Fn(&mut S, Vec<ChatImage>, usize)>;

/// `getMediaCategory`'s glyph for a file card.
fn file_glyph(mime: Option<&str>) -> &'static rune::Icon {
    let mime = mime.unwrap_or("application/octet-stream");
    if mime.starts_with("image/") {
        &i::IMAGE_ICON
    } else if mime.starts_with("video/") {
        &i::VIDEO_ICON
    } else if mime.starts_with("audio/") {
        &i::MUSIC2_ICON
    } else if mime.starts_with("application/") || mime.starts_with("text/") {
        &i::FILE_TEXT
    } else {
        &i::PAPERCLIP
    }
}

/// `FileCard` in the grid: a square with the kind's 16 point glyph, named on hover. A PDF
/// shows its name under the glyph too, so several attached documents can be told apart.
pub fn file_card(t: &Tokens, key: &str, name: &str, mime: Option<&str>) -> El {
    let shown = crate::composer::attach::humanize_name(name);
    let under = (mime == Some(model::acp::pdf_block::PDF_MIME)).then(|| shown.clone());
    marked(t, key, [TILE, TILE], file_glyph(mime), shown, under.as_deref())
}

/// `ResourceText`: embedded text in a bordered, scrolling block at most 288 points tall.
pub fn resource_text(t: &Tokens, key: &str, name: &str, words: &str) -> El {
    let c = &t.colors;
    col()
        .key(key.to_owned())
        .label(name.to_owned())
        .w_full()
        .max_h(288.0)
        .radius(4.0)
        .border(1.0, c.border.alpha(0.4))
        .fill(c.background.alpha(0.6))
        .px(8.0)
        .py(6.0)
        .scroll(rune::ScrollSpec { stick_bottom: false })
        .child(text(words.to_owned()).font(MONO_XS_RELAXED).color(c.foreground.alpha(0.9)).wrap().selectable(true))
        .thin_bar(t)
}

/// Where the pictures and files of a message stand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stands {
    /// At the right, over what a person wrote.
    Own,
    /// At the left, under what an answer says.
    Reply,
    /// In what a tool gave back, where pictures are squares only.
    Result,
}

/// The squares of one message, on as many lines as they need.
pub fn tiles(tiles: Vec<El>, stands: Stands) -> El {
    let line = row().flex_wrap().gap(8.0).children(tiles);
    if stands == Stands::Own { line.justify_end() } else { line }
}

/// The attachments of one message (or one tool result block), keyed under `key`: tiles and
/// cards in a wrapping row, then embedded text. A picture that is alone is larger. One viewer
/// pages through all of its images. None when there is nothing to draw.
pub fn media_blocks<S: 'static>(t: &'static Tokens, key: &str, attachments: &[Attachment], from: Pictures<'_, S>, stands: Stands) -> Option<El> {
    if attachments.is_empty() {
        return None;
    }
    let set: Rc<[ChatImage]> = model::chat_media::images_of(attachments).into();
    let is_tile = |item: &&Attachment| !matches!(item, Attachment::Text { .. });
    let alone = stands != Stands::Result && attachments.iter().filter(is_tile).count() == 1;
    let mut image_at = 0;
    let mut squares = Vec::new();
    let mut texts = Vec::new();
    for (n, item) in attachments.iter().enumerate() {
        let item_key = format!("{key}-att{n}");
        match item {
            Attachment::Image(_) => {
                squares.push(picture(t, &item_key, &set, image_at, from, alone));
                image_at += 1;
            }
            Attachment::Video(clip) | Attachment::Audio(clip) => {
                let element_key = match (&clip.kind, &clip.source) {
                    (model::chat_media::ClipKind::Video, model::chat_media::ClipSource::Web(_)) => {
                        super::playable::page_key(&item_key, clip.source.key())
                    }
                    _ => clip.source.key().to_owned(),
                };
                let face = match from.clips {
                    Some(clips) => (clips.face)(clip, &item_key),
                    None if clip.kind == model::chat_media::ClipKind::Video => super::playable::ClipFace::Prompt,
                    None => super::playable::ClipFace::Quiet,
                };
                let play = from.clips.map(|clips| clips.play.clone()).unwrap_or_else(|| Rc::new(|_, _| {}));
                if let Some(view) = super::playable::view(t, &element_key, clip, face, &play, true) {
                    squares.push(view);
                }
            }
            Attachment::File { name, mime } => squares.push(file_card(t, &item_key, name, mime.as_deref())),
            Attachment::Text { name, text } => texts.push(resource_text(t, &item_key, name, text)),
        }
    }
    let mut out = col().key(key.to_owned()).gap(8.0);
    if stands == Stands::Own {
        out = out.items_end();
    }
    if !squares.is_empty() {
        out = out.child(tiles(squares, stands).py(2.0));
    }
    Some(out.children(texts))
}
