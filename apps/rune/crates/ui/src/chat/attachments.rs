//! A message's attachments (`MediaBlocks` in `ChatMessage.tsx`): its images as 96 point tiles
//! that open the image viewer (`ChatImageTile` at its `attachment` size), other files as
//! cards with their kind's glyph (`FileCard`), and embedded text in a scrolling block
//! (`ResourceText`). The user's message and replies draw them, and so do tool results.

use std::rc::Rc;

use model::chat_media::{Attachment, ChatImage};
use rune::{El, SurfaceFit, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use crate::ThinBar as _;
use crate::markdown::Images;
use crate::type_::MONO_XS_RELAXED;

/// Opens the image viewer on a set of images at one of them.
pub type OnImageOpen<S> = Rc<dyn Fn(&mut S, Vec<ChatImage>, usize)>;

/// The 96 point tile square (`size-24 rounded-lg`).
const TILE: f32 = 96.0;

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

/// `FileCard` in the grid: a muted square with the kind's 16 point glyph, named on hover. A PDF
/// shows its name under the glyph too, so several attached documents can be told apart.
pub fn file_card(t: &Tokens, key: &str, name: &str, mime: Option<&str>) -> El {
    let shown = crate::composer::attach::humanize_name(name);
    let glyph = icon(file_glyph(mime), 16.0).color(t.colors.muted_foreground).a11y_hidden();
    let face = if mime == Some(model::acp::pdf_block::PDF_MIME) {
        let words = text(shown.clone()).font(crate::type_::TEXT_XS).color(t.colors.muted_foreground).single_line().truncate().max_w(TILE - 16.0).a11y_hidden();
        col().gap(8.0).items_center().child(glyph).child(words)
    } else {
        glyph
    };
    el().key(key.to_owned())
        .size(TILE, TILE)
        .radius(8.0)
        .clip_rounded(8.0)
        .fill(t.colors.muted)
        .center()
        .help(shown.clone())
        .label(shown)
        .child(face)
}

/// `ChatImageTile`: the picture filling a 96 point rounded square, a button that opens the
/// viewer on `set` at `at`. Until the picture decodes, and when it cannot, the file card.
pub fn image_tile<S: 'static>(t: &Tokens, key: &str, set: &Rc<[ChatImage]>, at: usize, images: Option<&Images>, on_open: Option<&OnImageOpen<S>>) -> El {
    let image = &set[at];
    let picture = images.and_then(|images| images(image.source.key())).filter(|p| p.is_ready() && p.error().is_none() && p.size().is_some());
    let Some(picture) = picture else {
        return file_card(t, key, &image.name, Some("image/png"));
    };
    let name = crate::composer::attach::humanize_name(&image.name);
    let mut tile = el()
        .key(key.to_owned())
        .size(TILE, TILE)
        .radius(8.0)
        .clip_rounded(8.0)
        .fill(t.colors.muted)
        .pixels_fit(picture.pixels(), SurfaceFit::Fill)
        .help(name.clone())
        .cursor(rune::Cursor::ZoomIn);
    if let Some(open) = on_open {
        // One shared set per message; the viewer gets its own copy only when it opens.
        let (open, set) = (open.clone(), set.clone());
        tile = tile.role("button").label(format!("Open image: {name}")).on_press(move |s: &mut S| open(s, set.to_vec(), at));
    } else {
        tile = tile.role("image").label(name);
    }
    tile
}

/// `ResourceText`: embedded text in a bordered, scrolling block at most 288 points tall.
fn resource_text(t: &Tokens, key: &str, name: &str, words: &str) -> El {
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

/// The attachments of one message (or one tool result block), keyed under `key`: tiles and
/// cards in a wrapping row, then embedded text. One viewer pages through all of its images.
/// None when there is nothing to draw.
pub fn media_blocks<S: 'static>(t: &'static Tokens, key: &str, attachments: &[Attachment], images: Option<&Images>, on_open: Option<&OnImageOpen<S>>, clips: Option<&super::playable::Clips<S>>) -> Option<El> {
    if attachments.is_empty() {
        return None;
    }
    let set: Rc<[ChatImage]> = model::chat_media::images_of(attachments).into();
    let mut image_at = 0;
    let mut tiles = Vec::new();
    let mut texts = Vec::new();
    for (n, item) in attachments.iter().enumerate() {
        let item_key = format!("{key}-att{n}");
        match item {
            Attachment::Image(_) => {
                tiles.push(image_tile(t, &item_key, &set, image_at, images, on_open));
                image_at += 1;
            }
            Attachment::Video(clip) | Attachment::Audio(clip) => {
                let element_key = match (&clip.kind, &clip.source) {
                    (model::chat_media::ClipKind::Video, model::chat_media::ClipSource::Web(_)) => {
                        super::playable::page_key(&item_key, clip.source.key())
                    }
                    _ => clip.source.key().to_owned(),
                };
                let face = match clips {
                    Some(clips) => (clips.face)(clip, &item_key),
                    None if clip.kind == model::chat_media::ClipKind::Video => super::playable::ClipFace::Prompt,
                    None => super::playable::ClipFace::Quiet,
                };
                let play = clips.map(|clips| clips.play.clone()).unwrap_or_else(|| Rc::new(|_, _| {}));
                if let Some(view) = super::playable::view(t, &element_key, clip, face, &play, true) {
                    tiles.push(view);
                }
            }
            Attachment::File { name, mime } => tiles.push(file_card(t, &item_key, name, mime.as_deref())),
            Attachment::Text { name, text } => texts.push(resource_text(t, &item_key, name, text)),
        }
    }
    let mut out = col().key(key.to_owned()).gap(8.0);
    if !tiles.is_empty() {
        out = out.child(row().flex_wrap().gap(8.0).py(2.0).children(tiles));
    }
    Some(out.children(texts))
}
