//! What a tool shows and the reader only looks at, opens or turns over: boxes, lists, links,
//! pictures, popovers, carousels and flashcards.

use openui_lang::{Element, Value};
use rune::{Beat, Easing, El, Sequence, SurfaceFit, Span, col, el, row, text};

use super::draw::{Pen, list, on_line, reached, string, washed};
use super::tool::{aligned, name, nodes, number, on, space};
use super::{CardEdit, glyph, is_web, paint};
use crate::markdown::LinkTarget;
use crate::overlay::floating::{Placement, Popover};
use crate::paint::shadows;
use crate::type_::{TEXT_SM, TEXT_SM_MEDIUM, TEXT_XS, TEXT_XS_MEDIUM, TITLE_LG, floored};

/// The widest a popover's panel grows, so it fits a phone.
const POPOVER_W: f32 = 288.0;

/// The words in `e` and everything under it, as one line.
pub(super) fn plain(e: &Element) -> String {
    fn walk(value: &Value, out: &mut String) {
        match value {
            Value::Str(s) => {
                if !out.is_empty() {
                    out.push(' ');
                }
                out.push_str(s);
            }
            Value::List(items) => items.iter().for_each(|v| walk(v, out)),
            Value::Element(e) => {
                for prop in ["text", "label", "title", "description", "children"] {
                    if let Some(v) = e.props.get(prop) {
                        walk(v, out);
                    }
                }
            }
            _ => {}
        }
    }
    let mut out = String::new();
    walk(&Value::List(list(e, "children").to_vec()), &mut out);
    out.chars().take(120).collect()
}

/// A marker short enough to sit in a disc: a step's number or letter.
fn is_step(marker: &str) -> bool {
    (1..=2).contains(&marker.len()) && marker.bytes().all(|b| b.is_ascii_alphanumeric())
}

impl<S: 'static> Pen<'_, S> {
    /// `Box`: a flex container with its own fill, size and corners.
    pub fn boxed(&self, e: &Element, path: &str) -> El {
        let across = string(e, "direction") == "row";
        let (mut out, fill) = self.on_ground(&string(e, "background"), || {
            let children = nodes(e).into_iter().enumerate().filter_map(|(n, v)| {
                let child = self.value(v, &format!("{path}.{n}"))?.key(format!("{n}"));
                Some(if across { child.shrink().min_w(0.0) } else { child })
            });
            let gap = space(e, "gap").unwrap_or(if across { 0.0 } else { 12.0 });
            let line = if across { row() } else { col() };
            line.min_w(0.0).gap(gap).children(children)
        });
        out = aligned(out, &string(e, "align"));
        out = match string(e, "justify").as_str() {
            "center" => out.justify_center(),
            "end" => out.justify_end(),
            "between" => out.justify_between(),
            _ => out,
        };
        if on(e, "wrap") {
            out = out.flex_wrap();
        }
        if let Some(padding) = space(e, "padding") {
            out = out.padding(padding);
        }
        if let Some(fill) = fill {
            out = out.fill(fill);
        }
        if let Some(radius) = paint::radius(e) {
            out = out.radius(radius).clip_rounded(radius);
        }
        if on(e, "border") {
            out = out.border(1.0, self.t.colors.border);
        }
        out = paint::tall(paint::wide(out, paint::length(e, "width")), paint::length(e, "height"));
        match number(e, "flex") {
            Some(share) if share > 0.0 => out.grow(share as f32).flex_basis(0.0),
            _ => out,
        }
    }

    pub fn link(&self, e: &Element) -> El {
        let (label, url) = (string(e, "text"), string(e, "url").trim().to_owned());
        if !is_web(&url) {
            return text(label).font(floored(TEXT_SM)).color(self.fore()).wrap().selectable(true);
        }
        let host = || url.split("://").nth(1).and_then(|rest| rest.split('/').next()).unwrap_or(&url).to_owned();
        let label = if label.is_empty() { host() } else { label };
        let ink = self.t.colors.primary;
        let open = self.hooks.on_link.clone();
        let words = text(label.clone()).font(floored(TEXT_SM_MEDIUM)).color(ink).wrap().shrink();
        let link = row()
            .role("link")
            .label(label)
            .help(url.clone())
            .self_start()
            .max_w_full()
            .gap(2.0)
            .items_center()
            .radius(4.0)
            .focusable(true)
            .focus_ring(2.0, 1.0, self.t.colors.focus_ring)
            .child(words)
            .children(glyph::glyph("arrow-up-right", 14.0).map(|g| g.color(ink).a11y_hidden()))
            .on_press(move |s: &mut S, tx: &mut rune::Tx| open(s, LinkTarget::Url(url.clone()), tx));
        reached(link)
    }

    /// A line or two of inline Markdown.
    fn inline(&self, words: String, path: &str, font: rune::TextStyle, ink: rune::Color) -> El {
        let font = floored(font);
        if words.contains(['*', '`', '[']) {
            let hooks = crate::markdown::Hooks { body_font: Some(font), ..self.hooks.clone() };
            return self.markdown_with(words, path, &hooks);
        }
        text(words).font(font).color(ink).wrap().selectable(true)
    }

    /// `List`: a marker beside each entry, and with `timeline` a line that joins them.
    pub fn entries(&self, e: &Element, path: &str) -> El {
        let c = &self.t.colors;
        let items = list(e, "items");
        let kind = string(e, "marker");
        let timeline = on(e, "timeline");
        let own = |v: &Value| match v {
            Value::Element(item) if item.name == "ListItem" => string(item, "marker"),
            _ => String::new(),
        };
        // A time or a range of days needs a column of words; the rest fit a disc's width.
        let wide = items.iter().map(own).any(|m| m.chars().count() > 2 && !glyph::known(&m));
        let hidden = kind == "none" && items.iter().all(|v| own(v).is_empty()) && !timeline;
        let last = items.len().saturating_sub(1);
        let rows = items.iter().enumerate().filter_map(|(n, v)| {
            let custom = own(v);
            let mark = if !wide && is_step(&custom) || (custom.is_empty() && kind == "number") {
                let shown = if custom.is_empty() { (n + 1).to_string() } else { custom };
                let disc = row().size(20.0, 20.0).center().radius(999.0);
                let disc = if timeline || kind != "number" { disc.fill(c.muted) } else { disc };
                on_line(disc.child(text(shown).font(floored(TEXT_XS_MEDIUM)).color(if timeline { c.foreground } else { self.quiet() })))
            } else if let Some(drawn) = Some(&custom).filter(|m| m.len() > 2 && glyph::known(m)).and_then(|m| glyph::glyph(m, 14.0)) {
                on_line(drawn.color(self.quiet()).a11y_hidden())
            } else if !custom.is_empty() {
                text(custom).font(floored(TEXT_XS_MEDIUM)).color(self.quiet()).wrap().pt((floored(TEXT_SM).line_height - floored(TEXT_XS).line_height) / 2.0)
            } else if kind == "none" && !timeline {
                el()
            } else {
                on_line(el().size(5.0, 5.0).radius(999.0).fill(self.quiet()))
            };
            let mut side = col().items_center().gap(4.0).w(if wide { 64.0 } else { 20.0 }).child(if wide && !timeline { mark.self_start() } else { mark });
            if timeline && n < last {
                side = side.child(el().w(1.0).grow(1.0).fill(c.border).a11y_hidden());
            }
            let place = format!("{path}.{n}");
            let body = match v {
                Value::Element(item) if item.name == "ListItem" => {
                    let described = string(item, "description");
                    let rich = !described.is_empty() || !list(item, "children").is_empty();
                    let title = self.inline(string(item, "title"), &format!("{place}.t"), if rich { TEXT_SM_MEDIUM } else { TEXT_SM }, self.fore());
                    let mut body = col().grow(1.0).min_w(0.0).gap(2.0).child(title);
                    if !described.is_empty() {
                        body = body.child(self.inline(described, &format!("{place}.d"), TEXT_SM, self.quiet()));
                    }
                    let inner: Vec<El> = nodes(item).into_iter().enumerate().filter_map(|(m, v)| Some(self.value(v, &format!("{place}.{m}"))?.key(format!("{m}")))).collect();
                    if inner.is_empty() { body } else { body.child(col().min_w(0.0).pt(6.0).gap(8.0).children(inner)) }
                }
                Value::Element(_) => col().grow(1.0).min_w(0.0).child(self.value(v, &place)?),
                v => col().grow(1.0).min_w(0.0).child(self.inline(super::draw::words(v), &place, TEXT_SM, self.fore())),
            };
            let body = if timeline && n < last { body.pb(12.0) } else { body };
            let line = row().key(format!("{n}")).role("listitem").w_full().min_w(0.0).gap(8.0).items_stretch();
            Some(if hidden { line.child(body) } else { line.child(side).child(body) })
        });
        col().role("list").w_full().min_w(0.0).gap(if timeline { 4.0 } else { 6.0 }).children(rows)
    }

    /// `Quote`, as a reply's own quotes draw.
    pub fn quote(&self, e: &Element, path: &str) -> El {
        let mut quoted = String::new();
        for line in string(e, "text").lines() {
            quoted += &format!("> {line}\n");
        }
        let mut out = col().w_full().min_w(0.0).gap(4.0).child(self.markdown(quoted, path));
        let cite = string(e, "cite");
        if !cite.is_empty() {
            out = out.child(text(cite).font(floored(TEXT_XS)).color(self.quiet()).wrap().pl(20.0).selectable(true));
        }
        out
    }

    pub fn icon(&self, e: &Element) -> Option<El> {
        let size = match string(e, "size").as_str() {
            "sm" => 14.0,
            "lg" => 24.0,
            "xl" => 32.0,
            _ => 18.0,
        };
        let ink = paint::ink(self.t, &string(e, "color")).unwrap_or_else(|| self.fore());
        Some(glyph::glyph(&string(e, "name"), size)?.color(ink).a11y_hidden())
    }

    /// `Image`: the picture at `src` once it has loaded, cropped to its frame (its own shape
    /// without a `ratio`), and a press shows it whole. Until then, and for one that cannot load, its frame and what it is of.
    pub fn image(&self, src: &str, alt: String, ratio: Option<f64>, radius: f32, whole: bool, path: &str) -> El {
        let c = &self.t.colors;
        let media = self.hooks.chat_media.as_ref();
        let source = model::chat_media::markdown_image(src, None).filter(|s| !matches!(s, model::chat_media::ImageSource::File(_)));
        let ready = source.as_ref().and_then(|s| (self.hooks.images)(s.key())).filter(|p| p.is_ready() && p.error().is_none() && p.size().is_some());
        let own = || ready.as_ref().and_then(|p| p.size()).filter(|[w, h]| *w > 0 && *h > 0).map(|[w, h]| f64::from(w) / f64::from(h));
        let ratio = ratio.or_else(own).unwrap_or(16.0 / 9.0);
        let frame = el().key(self.keyed(path)).w_full().aspect_ratio(ratio.clamp(0.2, 5.0) as f32).radius(radius).clip_rounded(radius).fill(c.muted.alpha(0.5));
        let name = if alt.is_empty() { "Image".to_owned() } else { alt };
        let (Some(picture), Some(source)) = (ready, source) else {
            let caption = text(name.clone()).font(floored(TEXT_XS)).color(c.muted_foreground).truncate().max_w_full();
            let empty = col().w_full().h_full().center().gap(6.0).padding(12.0).children(glyph::glyph("image", 20.0).map(|g| g.color(c.muted_foreground).a11y_hidden())).child(caption);
            return frame.role("image").label(name).child(empty);
        };
        let frame = frame.pixels_fit(picture.pixels(), if whole { SurfaceFit::Fit } else { SurfaceFit::Fill });
        match media {
            Some(media) => {
                let (open, image) = (media.open.clone(), model::chat_media::ChatImage { name: name.clone(), source });
                frame.role("button").label(format!("Open image: {name}")).cursor(rune::Cursor::ZoomIn).on_press(move |s: &mut S| open(s, vec![image.clone()], 0))
            }
            None => frame.role("image").label(name),
        }
    }

    /// A slot that takes text, a component, or a list of either in one line.
    fn slot(&self, e: &Element, prop: &str, path: &str) -> El {
        match e.props.get(prop) {
            Some(Value::List(parts)) => {
                let parts = parts.iter().enumerate().filter_map(|(n, v)| Some(self.value(v, &format!("{path}.{n}"))?.key(format!("{n}")).shrink()));
                col().min_w(0.0).gap(8.0).children(parts)
            }
            Some(v @ Value::Element(_)) => self.value(v, path).unwrap_or_else(el),
            Some(v) => self.inline(super::draw::words(v), path, TEXT_SM, self.fore()),
            None => el(),
        }
    }

    pub fn popover(&self, e: &Element, path: &str) -> El {
        let c = &self.t.colors;
        let open = self.floats(path);
        let words = string(e, "trigger");
        let label = if words.is_empty() { "Show details".to_owned() } else { words.clone() };
        let face = if words.is_empty() {
            self.slot(e, "trigger", &format!("{path}.t"))
        } else {
            let end = words.len();
            text(words).font(floored(TEXT_SM)).color(self.fore()).spans(vec![Span::new(0, end).underline(self.quiet())]).wrap()
        };
        let trigger = row()
            .role("button")
            .label(label.clone())
            .min_w(0.0)
            .radius(4.0)
            .focusable(true)
            .focus_ring(2.0, 2.0, c.focus_ring)
            .child(face)
            .on_press(self.float(path, !open));
        let trigger = reached(trigger);
        let mut out = Popover::new(self.keyed(path), trigger).label(label).placement(Placement::BottomStart).width(POPOVER_W).padding(12.0).open(open).on_close(self.float(path, false));
        if open {
            let (body, _) = self.on_ground("canvas", || self.slot(e, "content", &format!("{path}.c")));
            out = out.child(body);
        }
        // Inside a row, as whatever holds the words gives its child a key of its own, and the panel finds
        // them by this one.
        let words = self.with_layer(|layer| out.build(self.t, layer)).max_w_full().shrink();
        row().self_start().min_w(0.0).max_w_full().child(words)
    }

    /// `Carousel`: its items on one line that scrolls.
    pub fn carousel(&self, e: &Element, path: &str) -> El {
        let width = number(e, "itemWidth").unwrap_or(240.0).clamp(80.0, 640.0) as f32;
        let items = nodes(e).into_iter().enumerate().filter_map(|(n, v)| {
            let item = self.value(v, &format!("{path}.{n}"))?;
            Some(col().key(format!("{n}")).w(width).role("listitem").child(item))
        });
        let track = row().role("list").gap(space(e, "gap").unwrap_or(12.0)).items_stretch().children(items);
        row().key(self.keyed(path)).w_full().min_w(0.0).scroll_x().child(track)
    }

    /// `Flashcard`: one face at a time; a press turns it over.
    pub fn flashcard(&self, e: &Element, path: &str) -> El {
        let c = &self.t.colors;
        let widget = self.widget(e, path);
        let turned = self.view.pick(&widget, Some(0)) == Some(1);
        let (side, prop) = if turned { ("Answer", "back") } else { ("Question", "front") };
        let face = match e.props.get(prop) {
            Some(Value::List(_) | Value::Element(_)) => self.slot(e, prop, &format!("{path}.{prop}")),
            _ => text(string(e, prop)).font(TITLE_LG).color(c.foreground).wrap(),
        };
        let hint = Some(string(e, "hint")).filter(|h| !h.is_empty() && !turned).unwrap_or_else(|| "Tap to flip".to_owned());
        let edit = self.edit();
        washed(self.t, col())
            .key(self.keyed(path))
            .role("button")
            .label(format!("{side}: {}", string(e, prop)))
            .w_full()
            .min_h(160.0)
            .padding(16.0)
            .gap(12.0)
            .radius(12.0)
            .fill(if turned { c.muted.alpha(0.4) } else { c.card })
            .border(1.0, c.border)
            .focusable(true)
            .focus_ring(2.0, 2.0, c.focus_ring)
            .child(col().key(side).grow(1.0).w_full().min_w(0.0).center().child(face))
            .child(text(hint).font(floored(TEXT_XS)).color(c.muted_foreground).wrap().self_center())
            .on_press(move |s: &mut S| edit(s, CardEdit::Open { widget: widget.clone(), item: Some(usize::from(!turned)) }))
    }

    /// `Celebration`: confetti once its condition turns true under the reader's hand. A reply
    /// drawn again with the condition already true stays quiet until they touch the card.
    pub fn celebration(&self, e: &Element, path: &str) -> Option<El> {
        if !on(e, "when") || !self.view.touched() {
            return None;
        }
        let inks = paint::series(self.t);
        let pieces = FLIGHTS.iter().enumerate().map(|(n, flight)| {
            let size = if n % 3 == 0 { (6.0, 10.0) } else { (7.0, 7.0) };
            el().key(format!("{n}")).absolute(0.0, 0.0).size(size.0, size.1).radius(1.5).fill(inks[n % inks.len()]).sequence(Sequence::new(flight).delay((n % 4) as f64 * 0.04))
        });
        let source = el().size(0.0, 0.0).children(pieces);
        Some(row().key(self.keyed(path)).w_full().h(0.0).justify_center().a11y_hidden().child(source))
    }

    /// `YouTube`: the video's picture; a press opens it at YouTube.
    pub fn video(&self, e: &Element, path: &str) -> Option<El> {
        let id = video_id(&string(e, "video"))?;
        let title = Some(string(e, "title")).filter(|t| !t.is_empty()).unwrap_or_else(|| "YouTube video".to_owned());
        let picture = self.image(&format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"), title.clone(), Some(16.0 / 9.0), 12.0, false, path);
        let c = &self.t.colors;
        let play = row().size(52.0, 52.0).center().radius(999.0).fill(c.control_fill).children(glyph::glyph("play", 22.0).map(|g| g.color(c.foreground).a11y_hidden()));
        let play = shadows(play, &self.t.shadows.shadow_control);
        let open = self.hooks.on_link.clone();
        let url = format!("https://www.youtube.com/watch?v={id}");
        let cover = row()
            .key(format!("{}-play", self.keyed(path)))
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .center()
            .role("link")
            .label(format!("Play on YouTube: {title}"))
            .focusable(true)
            .focus_ring(2.0, 2.0, c.focus_ring)
            .child(play)
            .on_press(move |s: &mut S, tx: &mut rune::Tx| open(s, LinkTarget::Url(url.clone()), tx));
        let caption = text(title).font(floored(TEXT_XS)).color(self.quiet()).wrap();
        Some(col().w_full().min_w(0.0).gap(6.0).child(el().w_full().child(picture).child(cover)).child(caption))
    }

    /// Whether `value` is a child whose width is its content's.
    pub fn hugs(value: &Value) -> bool {
        match value {
            Value::Element(e) => matches!(name(value), "Badge" | "IconButton" | "Icon" | "Link" | "Popover" | "SegmentedControl") || (e.name == "Button" && !on(e, "block")),
            _ => false,
        }
    }
}

/// The id in a YouTube address, or an id as written.
fn video_id(video: &str) -> Option<String> {
    let video = video.trim();
    let ok = |id: &str| (id.len() == 11 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')).then(|| id.to_owned());
    if let Some(id) = ok(video) {
        return Some(id);
    }
    let rest = video.split_once("://").map_or(video, |(_, rest)| rest);
    let (host, rest) = rest.split_once('/')?;
    let host = host.trim_start_matches("www.").trim_start_matches("m.");
    let head = |s: &str| s.split(['?', '&', '#', '/']).next().and_then(ok);
    match host {
        "youtu.be" => head(rest),
        "youtube.com" | "youtube-nocookie.com" => match rest.split_once('/') {
            Some(("embed" | "shorts" | "live" | "v", id)) => head(id),
            _ => rest.split(['?', '&']).find_map(|q| q.strip_prefix("v=")).and_then(head),
        },
        _ => None,
    }
}

/// One piece's flight: up and out, then falling as it fades.
const fn flight(x: f32, up: f32, spin: f32) -> [Beat; 4] {
    [
        Beat::new(0.0).opacity(0.0).scale(0.4),
        Beat::new(0.08).opacity(1.0).scale(1.0).translate(x * 0.2, -up * 0.35).rotate(spin * 0.2).easing(Easing::LINEAR),
        Beat::new(0.55).opacity(1.0).scale(1.0).translate(x * 0.8, -up).rotate(spin * 0.6),
        Beat::new(1.5).opacity(0.0).scale(0.9).translate(x * 1.1, up * 0.6).rotate(spin),
    ]
}

static FLIGHTS: [[Beat; 4]; 24] = [
    flight(-150.0, 60.0, -7.0),
    flight(-130.0, 110.0, 6.0),
    flight(-118.0, 80.0, -5.0),
    flight(-104.0, 140.0, 8.0),
    flight(-92.0, 50.0, -6.0),
    flight(-78.0, 120.0, 5.0),
    flight(-66.0, 90.0, -8.0),
    flight(-52.0, 150.0, 7.0),
    flight(-40.0, 70.0, -5.0),
    flight(-28.0, 130.0, 6.0),
    flight(-16.0, 100.0, -7.0),
    flight(-6.0, 160.0, 5.0),
    flight(6.0, 80.0, -6.0),
    flight(16.0, 145.0, 8.0),
    flight(28.0, 105.0, -5.0),
    flight(40.0, 155.0, 7.0),
    flight(52.0, 65.0, -8.0),
    flight(66.0, 125.0, 6.0),
    flight(78.0, 95.0, -7.0),
    flight(92.0, 140.0, 5.0),
    flight(104.0, 55.0, -6.0),
    flight(118.0, 115.0, 8.0),
    flight(130.0, 85.0, -5.0),
    flight(150.0, 135.0, 7.0),
];

#[cfg(test)]
#[path = "blocks_tests.rs"]
mod tests;
