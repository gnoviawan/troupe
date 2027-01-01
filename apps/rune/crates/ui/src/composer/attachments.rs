//! The composer's staged attachments and the overlay a file drag shows over it.

use rune::{El, Shadow, SurfaceFit, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use super::Attachment;
use super::view::{AttachAct, OnAttachment};
use crate::base::diff_stat_counts::tabular;
use crate::overlay::{HoverCard, Placement};
use crate::paint::{PILL, hairline};
use crate::pointer::{self, TOUCH_TARGET};
use crate::type_::{TEXT_SM_MEDIUM, TEXT_TOUCH, TEXT_XS};

/// A picture `w` by `h` points at most, its aspect kept; a muted box until it decodes.
pub fn picture(image: Option<&rune::Image>, w: f32, h: f32) -> El {
    let Some((image, [iw, ih])) = image.and_then(|i| i.size().map(|n| (i, n))) else {
        return el().w(w).h(h);
    };
    let scale = (w / iw.max(1) as f32).min(h / ih.max(1) as f32);
    el().w(iw as f32 * scale).h(ih as f32 * scale).pixels(image.pixels())
}

/// A tile's side: an image's square, a file's height.
const TILE: f32 = 56.0;
/// The side of a picture for a finger. The target of the cross takes its upper right quarter, and a
/// tap on the rest opens the picture.
const PICTURE_TOUCH: f32 = 72.0;

/// What is staged in one message box.
pub struct Chips<'a> {
    /// The box's key, which its chips begin with.
    pub key: &'a str,
    pub attachments: &'a [Attachment],
    /// Each attachment's picture, when it has one and it has decoded.
    pub thumbs: &'a [Option<rune::Image>],
    /// The image chip whose hover card shows.
    pub hover: Option<usize>,
    pub phone: bool,
    /// None of them can be removed now.
    pub disabled: bool,
}

/// `AttachmentPreviewGroup`: a tile per staged attachment, over the prompt. A picture shows
/// itself; it opens in a hover card on the desktop and in the full-screen viewer on a phone tap.
/// Any other file shows its name and size. On a phone the tiles are one row to swipe: under each
/// other, a few long names would cover the talk while the keyboard is open.
pub fn attachments<S: 'static>(t: &'static Tokens, chips: &Chips<'_>, act: &OnAttachment<S>, layer: &mut Vec<El>) -> Option<El> {
    if chips.attachments.is_empty() {
        return None;
    }
    let tiles: Vec<El> = chips
        .attachments
        .iter()
        .enumerate()
        .map(|(n, a)| if a.has_preview() { image_tile(t, chips, act, n, a, layer) } else { file_tile(t, chips, act, n, a) })
        .collect();
    let line = row().key(row_key(chips.key)).w_full().gap(8.0).pt(8.0).px(8.0).items_end();
    if !chips.phone {
        return Some(line.flex_wrap().children(tiles));
    }
    // The point under the tiles keeps their edge inside what the scroller cuts.
    Some(line.min_w(0.0).pb(1.0).scroll_x().scroll_x_wheel(true).scroll_edge_fade(16.0).children(tiles.into_iter().map(|tile| tile.shrink_by(0.0))))
}

/// The key of the row of tiles in the box `key`.
pub fn row_key(key: &str) -> String {
    format!("{key}-attachments")
}

/// The key of the tile `n` in the box `key`.
pub fn tile_key(key: &str, n: usize) -> String {
    format!("{key}-attachment-{n}")
}

fn tile(t: &Tokens, chips: &Chips<'_>, n: usize, a: &Attachment) -> El {
    row()
        .key(tile_key(chips.key, n))
        .h(TILE)
        .radius(8.0)
        .fill(t.colors.muted)
        .box_shadow(Shadow { spread: 0.5, color: t.colors.popover_edge, ..Shadow::default() })
        .help(a.name().to_owned())
}

fn touch(chips: &Chips<'_>) -> bool {
    chips.phone || pointer::coarse()
}

/// The remove button: `visual` (`side` points) in the box a finger needs on a coarse pointer.
fn remove<S: 'static>(chips: &Chips<'_>, act: &OnAttachment<S>, n: usize, a: &Attachment, visual: El, side: f32) -> El {
    let act = act.clone();
    let reach = if touch(chips) { TOUCH_TARGET } else { side };
    pointer::hit_area(visual, side, side, reach, reach)
        .key("remove")
        .role("button")
        .label(format!("Remove {}", super::attach::aria_label(a.name())))
        .focusable(!chips.disabled)
        .on_press(move |s: &mut S| act(s, AttachAct::Remove(n)))
}

fn image_tile<S: 'static>(t: &'static Tokens, chips: &Chips<'_>, act: &OnAttachment<S>, n: usize, a: &Attachment, layer: &mut Vec<El>) -> El {
    let c = &t.colors;
    let thumb = chips.thumbs.get(n).cloned().flatten();
    let (side, edge) = if touch(chips) { (PICTURE_TOUCH, 5.0) } else { (TILE, 4.0) };
    let mut image = row()
        .key("info")
        .size(side, side)
        .clip_rounded(8.0)
        .role("button")
        .label(super::attach::aria_label(a.name()));
    if let Some(thumb) = thumb.as_ref().filter(|i| i.is_ready()) {
        image = image.child(el().size(side, side).pixels_fit(thumb.pixels(), SurfaceFit::Fill));
    }
    let image = image.child(hairline(t, 8.0));
    let image = if chips.phone {
        let open = act.clone();
        image.on_press(move |s: &mut S| open(s, AttachAct::View(n)))
    } else {
        let hover = act.clone();
        HoverCard::new(format!("{}-attachment-{n}-preview", chips.key), image)
            .placement(Placement::Top)
            .open(chips.hover == Some(n))
            .on_toggle(move |s: &mut S, on| hover(s, AttachAct::Hover(n, on)))
            .child(row().w_full().h(128.0).center().child(picture(thumb.as_ref(), 222.0, 128.0)))
            .build(t, layer)
    };
    let x = row().size(18.0, 18.0).center().radius(PILL).fill(c.background).child(icon(&i::X, 11.0).color(c.foreground));
    let remove = remove(chips, act, n, a, x, 18.0);
    tile(t, chips, n, a).size(side, side).child(image).child(row().size(18.0, 18.0).pin(None, Some(edge), Some(edge), None).child(remove))
}

fn file_tile<S: 'static>(t: &'static Tokens, chips: &Chips<'_>, act: &OnAttachment<S>, n: usize, a: &Attachment) -> El {
    let c = &t.colors;
    let glyph = if super::attach::is_image_mime(a.mime_type()) { &i::IMAGE_ICON } else { &i::FILE_TEXT };
    let (name_font, size_font) = if chips.phone { (TEXT_TOUCH, TEXT_TOUCH) } else { (TEXT_XS, TEXT_XS) };
    let words = col()
        .min_w(0.0)
        .child(text(a.chip_name()).font(name_font).color(c.foreground).single_line().truncate().max_w(160.0))
        .children(a.size().map(|n| text(super::attach::format_size(n)).font(tabular(size_font)).color(c.muted_foreground).single_line()));
    let lead = row().size(32.0, 32.0).center().radius(4.0).fill(c.card).child(icon(glyph, 16.0).color(c.muted_foreground));
    let x = row()
        .size(20.0, 20.0)
        .center()
        .radius(6.0)
        .hover(c.foreground.alpha(0.06))
        .child(icon(&i::X, 12.0).color(c.muted_foreground));
    tile(t, chips, n, a)
        .pl(10.0)
        .pr(8.0)
        .gap(10.0)
        .items_center()
        .child(lead)
        .child(words)
        .child(col().h_full().pt(8.0).child(remove(chips, act, n, a, x, 20.0)))
}

/// `ComposerDropOverlay`: over the card and the row under it while a file drag is on it.
pub fn drop_overlay(t: &Tokens, key: &str, radius: f32) -> El {
    let c = &t.colors;
    row()
        .key(format!("{key}-drop-overlay"))
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .center()
        .gap(8.0)
        .radius(radius)
        .border(2.0, c.primary.alpha(0.6))
        // The draft under it must not shine through these words.
        .fill(c.background.alpha(0.95))
        .child(icon(&i::PAPERCLIP, 16.0).color(c.primary))
        .child(text("Drop files to attach").font(TEXT_SM_MEDIUM).color(c.foreground))
}
