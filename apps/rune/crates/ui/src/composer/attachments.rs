//! The composer's staged attachments and the overlay a file drag shows over it.

use rune::{El, Shadow, SurfaceFit, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use super::Attachment;
use super::view::{AttachAct, Hooks, Place, Spec};
use crate::base::diff_stat_counts::tabular;
use crate::overlay::{HoverCard, Placement};
use crate::paint::PILL;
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

/// `AttachmentPreviewGroup`: a tile per staged attachment, over the prompt. A picture shows
/// itself; it opens in a hover card on the desktop and in the full-screen viewer on a phone tap.
/// Any other file shows its name and size.
pub(super) fn attachments<S: 'static>(t: &'static Tokens, spec: &Spec, hooks: &Hooks<S>, layer: &mut Vec<El>) -> Option<El> {
    if spec.attachments.is_empty() {
        return None;
    }
    let tiles: Vec<El> = spec
        .attachments
        .iter()
        .enumerate()
        .map(|(n, a)| if a.has_preview() { image_tile(t, spec, hooks, n, a, layer) } else { file_tile(t, spec, hooks, n, a) })
        .collect();
    Some(row().key(format!("{}-attachments", spec.key)).w_full().gap(8.0).pt(8.0).px(8.0).flex_wrap().children(tiles))
}

fn tile(t: &Tokens, spec: &Spec, n: usize, a: &Attachment) -> El {
    row()
        .key(format!("{}-attachment-{n}", spec.key))
        .h(TILE)
        .radius(8.0)
        .fill(t.colors.muted)
        .box_shadow(Shadow { spread: 0.5, color: t.colors.popover_edge, ..Shadow::default() })
        .help(a.name().to_owned())
}

fn touch(spec: &Spec) -> bool {
    spec.place == Place::Phone || pointer::coarse()
}

/// The remove button: `visual` (`side` points) in the box a finger needs on a coarse pointer.
fn remove<S: 'static>(spec: &Spec, hooks: &Hooks<S>, n: usize, a: &Attachment, visual: El, side: f32) -> El {
    let act = hooks.attachment.clone();
    let reach = if touch(spec) { TOUCH_TARGET } else { side };
    pointer::hit_area(visual, side, side, reach, reach)
        .key("remove")
        .role("button")
        .label(format!("Remove {}", super::attach::aria_label(a.name())))
        .focusable(!spec.disabled)
        .on_press(move |s: &mut S| act(s, AttachAct::Remove(n)))
}

fn image_tile<S: 'static>(t: &'static Tokens, spec: &Spec, hooks: &Hooks<S>, n: usize, a: &Attachment, layer: &mut Vec<El>) -> El {
    let c = &t.colors;
    let phone = spec.place == Place::Phone;
    let thumb = spec.thumbs.get(n).cloned().flatten();
    let mut image = row()
        .key("info")
        .size(TILE, TILE)
        .clip_rounded(8.0)
        .role("button")
        .label(super::attach::aria_label(a.name()));
    if let Some(thumb) = thumb.as_ref().filter(|i| i.is_ready()) {
        image = image.child(el().size(TILE, TILE).pixels_fit(thumb.pixels(), SurfaceFit::Fill));
    }
    // A hairline keeps a picture apart from the tile whatever its colours.
    let image = image.child(el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).radius(8.0).border(1.0, c.foreground.alpha(0.1)));
    let image = if phone {
        let open = hooks.attachment.clone();
        image.on_press(move |s: &mut S| open(s, AttachAct::View(n)))
    } else {
        let hover = hooks.attachment.clone();
        HoverCard::new(format!("{}-attachment-{n}-preview", spec.key), image)
            .placement(Placement::Top)
            .open(spec.attachment_hover == Some(n))
            .on_toggle(move |s: &mut S, on| hover(s, AttachAct::Hover(n, on)))
            .child(row().w_full().h(128.0).center().child(picture(thumb.as_ref(), 222.0, 128.0)))
            .build(t, layer)
    };
    let x = row().size(18.0, 18.0).center().radius(PILL).fill(c.background).child(icon(&i::X, 11.0).color(c.foreground));
    let remove = remove(spec, hooks, n, a, x, 18.0);
    if touch(spec) {
        // A finger opens the picture or removes it: the button stands beside the picture.
        return tile(t, spec, n, a).items_center().child(image).child(row().w(TOUCH_TARGET).center().child(remove));
    }
    tile(t, spec, n, a).w(TILE).child(image).child(row().size(18.0, 18.0).pin(None, Some(4.0), Some(4.0), None).child(remove))
}

fn file_tile<S: 'static>(t: &'static Tokens, spec: &Spec, hooks: &Hooks<S>, n: usize, a: &Attachment) -> El {
    let c = &t.colors;
    let phone = spec.place == Place::Phone;
    let glyph = if super::attach::is_image_mime(a.mime_type()) { &i::IMAGE_ICON } else { &i::FILE_TEXT };
    let (name_font, size_font) = if phone { (TEXT_TOUCH, TEXT_TOUCH) } else { (TEXT_XS, TEXT_XS) };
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
    tile(t, spec, n, a)
        .pl(10.0)
        .pr(8.0)
        .gap(10.0)
        .items_center()
        .child(lead)
        .child(words)
        .child(col().h_full().pt(8.0).child(remove(spec, hooks, n, a, x, 20.0)))
}

/// `ComposerDropOverlay`: over the card and the row under it while a file drag is on it.
pub(super) fn drop_overlay(t: &Tokens, key: &str, radius: f32) -> El {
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
        .fill(c.background.alpha(0.8))
        .child(icon(&i::PAPERCLIP, 16.0).color(c.primary))
        .child(text("Drop files to attach").font(TEXT_SM_MEDIUM).color(c.foreground))
}
