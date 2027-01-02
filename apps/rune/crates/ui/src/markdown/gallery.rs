//! A run of consecutive still images as one horizontal strip (`ChatImageGallery`).
//!
//! `remarkTermulMedia` turns two or more image-only paragraphs into one gallery. A video, an
//! empty destination or any other content breaks the run. One image stays a normal picture.

use std::rc::Rc;

use model::chat_media::{ChatImage, markdown_image};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use rune::{El, SurfaceFit, el, row, text};

use super::{Hooks, Live};
use crate::type_::TEXT_XS;

/// One tile: the destination and alt as written, after reference resolution.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub url: String,
    pub alt: String,
}

enum Piece<'a> {
    Text(&'a str),
    Gallery(Vec<Item>),
}

/// The square (`size-28`) and the gap (`gap-2`).
const TILE: f32 = 112.0;
const GAP: f32 = 8.0;

/// True when `src` holds a gallery, so the reply draws a strip instead of one Markdown.
pub(super) fn has_strip(src: &str) -> bool {
    src.contains("![") && split(src)
        .iter()
        .any(|piece| matches!(piece, Piece::Gallery(_)))
}

fn options() -> Options {
    Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS
}

/// Blank lines, and a block quote's `>` markers, do not break a run. Anything else does
/// (`groupImageRuns` only joins image-only paragraph siblings).
fn gap_is_blank(gap: &str) -> bool {
    gap.lines().all(|line| {
        let trimmed = line.trim();
        trimmed.is_empty() || trimmed.chars().all(|c| c == '>')
    })
}

struct Para {
    start: usize,
    end: usize,
    images: Vec<Item>,
    only: bool,
}

fn paragraphs(src: &str) -> Vec<Para> {
    let mut out = Vec::new();
    let mut start = None;
    let mut end = 0usize;
    let mut images = Vec::new();
    let mut only = true;
    let mut in_image = false;
    let mut url = String::new();
    let mut alt = String::new();
    // A paragraph inside a quote or a list stays there. Pulling it out would drop the container.
    let mut depth = 0i32;
    for (event, range) in Parser::new_ext(src, options()).into_offset_iter() {
        match event {
            Event::Start(Tag::Paragraph) if depth == 0 => {
                start = Some(range.start);
                end = range.end;
                images.clear();
                only = true;
                in_image = false;
            }
            Event::End(TagEnd::Paragraph) if start.is_some() => {
                if let Some(start) = start.take() {
                    out.push(Para {
                        start,
                        end: end.max(range.end),
                        images: std::mem::take(&mut images),
                        only,
                    });
                }
            }
            Event::Start(Tag::Image { dest_url, .. }) if start.is_some() => {
                in_image = true;
                // Link chips hide an explicit destination behind `termul-explicit:`.
                url = super::chips::image_source(dest_url.as_ref()).to_owned();
                alt.clear();
            }
            Event::End(TagEnd::Image) if in_image => {
                in_image = false;
                let trimmed = url.trim();
                if trimmed.is_empty()
                    || model::chat_media::markdown_kind(trimmed)
                        != model::chat_media::MarkdownKind::Image
                {
                    only = false;
                } else {
                    images.push(Item {
                        url: trimmed.to_owned(),
                        alt: alt.trim().to_owned(),
                    });
                }
            }
            Event::Text(value) if in_image => alt.push_str(&value),
            Event::SoftBreak | Event::HardBreak if start.is_some() && !in_image => {}
            Event::Text(value) if start.is_some() && value.trim().is_empty() => {}
            Event::Start(_) if start.is_none() => depth += 1,
            Event::End(_) if start.is_none() => depth = depth.saturating_sub(1),
            _ if start.is_some() && !in_image => only = false,
            _ => {}
        }
    }
    out
}

fn split(src: &str) -> Vec<Piece<'_>> {
    let paras = paragraphs(src);
    let mut pieces = Vec::new();
    let mut cursor = 0usize;
    let mut index = 0usize;
    while index < paras.len() {
        if !paras[index].only || paras[index].images.is_empty() {
            index += 1;
            continue;
        }
        let mut last = index;
        let mut images = paras[index].images.clone();
        while last + 1 < paras.len()
            && paras[last + 1].only
            && !paras[last + 1].images.is_empty()
            && gap_is_blank(&src[paras[last].end..paras[last + 1].start])
        {
            last += 1;
            images.extend(paras[last].images.iter().cloned());
        }
        if images.len() >= 2 {
            if cursor < paras[index].start {
                let text = &src[cursor..paras[index].start];
                if !text.is_empty() {
                    pieces.push(Piece::Text(text));
                }
            }
            pieces.push(Piece::Gallery(images));
            cursor = paras[last].end;
        }
        index = last + 1;
    }
    if cursor < src.len() {
        let text = &src[cursor..];
        if !text.is_empty() {
            pieces.push(Piece::Text(text));
        }
    }
    pieces
}

/// The strip and the prose around it. Text pieces draw as the reply's ordinary Markdown.
pub(super) fn view<S: 'static>(
    t: &'static theme::Tokens,
    key: &str,
    src: &str,
    live: Live,
    streaming: bool,
    hooks: &Hooks<S>,
) -> El {
    let pieces = split(src);
    let last = pieces.len().saturating_sub(1);
    // A link before the images still resolves a definition that the split left in a later piece.
    let defs = super::segments::definition_prefix(src);
    let children = pieces.into_iter().enumerate().map(|(n, piece)| {
        let piece_live = Live {
            parse: live.parse && n == last,
            fade: live.fade,
        };
        match piece {
            Piece::Text(text) => {
                let text = if defs.is_empty() {
                    text.to_owned()
                } else {
                    format!("{defs}{text}")
                };
                super::render_markdown(
                    t,
                    &format!("{key}-md{n}"),
                    text,
                    piece_live,
                    streaming,
                    hooks,
                )
                .key(format!("md{n}"))
            }
            Piece::Gallery(items) => {
                strip(t, &format!("{key}-gallery{n}"), &items, hooks).key(format!("gallery{n}"))
            }
        }
    });
    rune::col()
        .key(key.to_owned())
        .w_full()
        .min_w(0.0)
        .children(children)
}

fn strip<S: 'static>(t: &'static theme::Tokens, key: &str, items: &[Item], hooks: &Hooks<S>) -> El {
    let cwd = hooks
        .chat_media
        .as_ref()
        .and_then(|media| media.cwd.clone());
    let resolved: Vec<ChatImage> = items
        .iter()
        .filter_map(|item| {
            let source = markdown_image(&item.url, cwd.as_deref())?;
            Some(ChatImage {
                name: item.alt.clone(),
                source,
            })
        })
        .collect();
    let set: Rc<[ChatImage]> = resolved.into();
    let mut at = 0usize;
    let tiles = items.iter().enumerate().map(|(n, item)| {
        let source = markdown_image(&item.url, cwd.as_deref());
        let tile = match &source {
            Some(source) => {
                let index = at;
                at += 1;
                tile(
                    t,
                    &format!("{key}-tile{n}"),
                    item,
                    source.key(),
                    &set,
                    index,
                    hooks,
                )
            }
            None => alt_tile(t, &format!("{key}-tile{n}"), &item.alt, None),
        };
        tile
    });
    row()
        .key(key.to_owned())
        .w_full()
        .min_w(0.0)
        .gap(GAP)
        .py(GAP)
        .scroll_x()
        .role("group")
        .label(format!("{} images", items.len()))
        .children(tiles)
}

fn tile<S: 'static>(
    t: &'static theme::Tokens,
    key: &str,
    item: &Item,
    source_key: &str,
    set: &Rc<[ChatImage]>,
    index: usize,
    hooks: &Hooks<S>,
) -> El {
    let picture = (hooks.images)(source_key)
        .filter(|image| image.is_ready() && image.error().is_none() && image.size().is_some());
    let Some(picture) = picture else {
        return alt_tile(t, key, &item.alt, None);
    };
    let name = if item.alt.is_empty() {
        "Image preview".to_owned()
    } else {
        item.alt.clone()
    };
    let mut tile = el()
        .key(key.to_owned())
        .size(TILE, TILE)
        .radius(12.0)
        .clip_rounded(12.0)
        .fill(t.colors.muted)
        .pixels_fit(picture.pixels(), SurfaceFit::Fill)
        .help(name.clone())
        .cursor(rune::Cursor::ZoomIn);
    if let Some(media) = &hooks.chat_media {
        let (open, set) = (media.open.clone(), set.clone());
        tile = tile
            .role("button")
            .label(format!("Open image: {name}"))
            .on_press(move |s: &mut S| open(s, set.to_vec(), index));
    } else {
        tile = tile.role("image").label(name);
    }
    tile
}

fn alt_tile(t: &theme::Tokens, key: &str, alt: &str, title: Option<&str>) -> El {
    let label = if alt.is_empty() { "image" } else { alt };
    let mut tile = el()
        .key(key.to_owned())
        .size(TILE, TILE)
        .radius(12.0)
        .fill(t.colors.muted.alpha(0.5))
        .padding(8.0)
        .center();
    if let Some(title) = title {
        tile = tile.help(title.to_owned());
    }
    tile.child(
        el().max_w(256.0)
            .radius(4.0)
            .border(1.0, t.colors.border.alpha(0.4))
            .fill(t.colors.muted.alpha(0.4))
            .px(6.0)
            .py(2.0)
            .child(
                text(label.to_owned())
                    .font(TEXT_XS)
                    .color(t.colors.muted_foreground)
                    .truncate(),
            ),
    )
}

#[cfg(test)]
#[path = "gallery_tests.rs"]
mod tests;
