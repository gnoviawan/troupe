//! `Bubble`, `BubbleContent`, `BubbleGroup` and `BubbleReactions` (`components/ui/bubble.tsx`):
//! a chat message's rounded box in seven variants. `ghost` spans the row with no box. Text is
//! 14 px on a 1.625 line (`leading-relaxed`).

use rune::{Color, El, InlineIcon, Link, LinkPaint, Pixels, col, row, text};
use theme::icons as i;
use theme::Tokens;

use crate::paint::{PILL, pad, shadows};
use crate::type_::{TEXT_XS, sans};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BubbleVariant {
    #[default]
    Default,
    Secondary,
    Muted,
    Tinted,
    Outline,
    Ghost,
    Destructive,
}

impl BubbleVariant {
    pub fn name(self) -> &'static str {
        match self {
            BubbleVariant::Default => "default",
            BubbleVariant::Secondary => "secondary",
            BubbleVariant::Muted => "muted",
            BubbleVariant::Tinted => "tinted",
            BubbleVariant::Outline => "outline",
            BubbleVariant::Ghost => "ghost",
            BubbleVariant::Destructive => "destructive",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BubbleAlign {
    #[default]
    Start,
    End,
}

pub const BUBBLE_TEXT: rune::TextStyle = sans(14.0, 400.0, 22.75);
const PAD: [f32; 4] = [10.0, 16.0, 10.0, 16.0];
const RADIUS: f32 = 16.0;

/// The box of a [`BubbleVariant::Muted`] bubble around words that are more than plain text.
pub fn bubble_around(t: &Tokens, words: El) -> El {
    pad(col(), PAD).radius(RADIUS).fill(t.colors.muted).child(words)
}

/// A link chip in a bubble: its label range, target and favicon (or the globe).
pub struct BubbleLink {
    pub range: std::ops::Range<usize>,
    pub url: String,
    pub icon: Option<Pixels>,
}

/// A composer token's chip in a bubble (`SkillChip`, `FileChip`, ...): its label range, its
/// leading glyph in `ink`, and the file it opens when it is a button (`OpenableChip`).
pub struct BubbleChip {
    pub range: std::ops::Range<usize>,
    pub glyph: ChipGlyph,
    pub ink: Color,
    pub link: Option<ChipLink>,
    /// The chip's framed look (`rounded-md border bg-… px-1`): its wash and its border ring.
    /// None is a bare inline chip (`FileChip`, `ToolChip`).
    pub paint: Option<ChipPaint>,
    /// A static chip's tooltip (`title`); a linked chip's comes from its link.
    pub help: Option<String>,
}

/// A chip's wash and border (`bg-primary/10 border-primary/35`, the note hues).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChipPaint {
    pub bg: Color,
    pub ring: Color,
    pub ring_width: f32,
}

/// A chip's leading mark: a 12 px glyph, or a note's 6 px colour dot (one pixel, rounded).
pub enum ChipGlyph {
    Icon(&'static rune::Icon),
    Dot(Pixels),
}

/// What a chip that is a button opens: the link its press hands the bubble's handler, its
/// tooltip and its accessible name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChipLink {
    pub url: String,
    pub help: String,
    pub label: String,
}

pub struct Bubble {
    body: String,
    spans: Vec<rune::Span>,
    links: Vec<BubbleLink>,
    chips: Vec<BubbleChip>,
    variant: BubbleVariant,
    align: BubbleAlign,
    max_w: f32,
    reactions: Option<El>,
    selectable: bool,
    breaks_words: bool,
}

impl Bubble {
    pub fn new(body: impl Into<String>) -> Bubble {
        Bubble {
            body: body.into(),
            spans: Vec::new(),
            links: Vec::new(),
            chips: Vec::new(),
            variant: BubbleVariant::Default,
            align: BubbleAlign::Start,
            max_w: f32::INFINITY,
            reactions: None,
            selectable: false,
            breaks_words: false,
        }
    }
    pub fn variant(mut self, v: BubbleVariant) -> Self {
        self.variant = v;
        self
    }
    pub fn align(mut self, a: BubbleAlign) -> Self {
        self.align = a;
        self
    }
    /// `max-w-[80%]` of the row: pass the row's width times 0.8.
    pub fn max_w(mut self, w: f32) -> Self {
        self.max_w = w;
        self
    }
    /// Styled runs of the body (a sent message's pills).
    pub fn spans(mut self, spans: Vec<rune::Span>) -> Self {
        self.spans = spans;
        self
    }
    /// Link-chip ranges and icons in the body.
    pub fn links(mut self, links: Vec<BubbleLink>) -> Self {
        self.links = links;
        self
    }
    /// Lets people select the body's text (`El::selectable`).
    /// The body's composer-token chips.
    pub fn chips(mut self, chips: Vec<BubbleChip>) -> Self {
        self.chips = chips;
        self
    }
    pub fn selectable(mut self, on: bool) -> Self {
        self.selectable = on;
        self
    }
    /// A word longer than a line goes on in the next one, and stands not out of the bubble.
    pub fn breaks_words(mut self, on: bool) -> Self {
        self.breaks_words = on;
        self
    }
    /// A [`bubble_reactions`] pill hung over the bubble's bottom edge, 8 px in from its trailing
    /// edge (`-bottom-2.5 right-2`, the web's default side and align).
    pub fn reactions(mut self, r: El) -> Self {
        self.reactions = Some(r);
        self
    }

    pub fn build(self, t: &Tokens) -> El {
        self.build_inner(t, |words| words)
    }

    /// Build with the chips pressable. The handler receives the chip's full URL.
    pub fn build_with_links<S: 'static>(self, t: &Tokens, on_link: impl Fn(&mut S, &str, &mut rune::Tx) + 'static) -> El {
        self.build_inner(t, |words| words.on_link(on_link))
    }

    fn build_inner(self, t: &Tokens, wire: impl FnOnce(El) -> El) -> El {
        let c = &t.colors;
        let (fill, ink) = match self.variant {
            BubbleVariant::Default => (Some(c.primary_fill), c.primary_foreground),
            BubbleVariant::Secondary => (Some(c.secondary), c.secondary_foreground),
            BubbleVariant::Muted => (Some(c.muted), c.foreground),
            BubbleVariant::Tinted => (Some(c.secondary), c.foreground),
            BubbleVariant::Outline => (Some(c.background), c.foreground),
            BubbleVariant::Ghost => (None, c.foreground),
            BubbleVariant::Destructive => (Some(c.destructive_fill), c.destructive_foreground),
        };
        let words = if self.spans.is_empty() { text(self.body) } else { rune::rich(self.body, self.spans) };
        let mut words = words.font(BUBBLE_TEXT).color(ink).wrap().selectable(self.selectable);
        if self.breaks_words {
            words = words.wrap_anywhere();
        }
        for chip in self.links {
            let (icon, size) = match chip.icon {
                Some(pixels) => (InlineIcon::image(pixels).radius(2.0), 14.0),
                None => (InlineIcon::glyph(&i::GLOBE).color(c.muted_foreground), 12.0),
            };
            words = words
                .inline_icon(chip.range.start, icon.size(size).gap(4.0))
                .link(Link::new(chip.range.clone(), chip.url.clone()).hover(LinkPaint::new().underline(t.colors.primary)).help(chip.url));
        }
        for chip in self.chips {
            if let Some(paint) = chip.paint {
                // `inline-flex h-[1.3em] items-center gap-1 rounded-md border px-1`: the pill's
                // own leading mark, so no inline icon. Its ink is the chip's (`text-primary`):
                // unset, the pill would paint its icon in the bubble's foreground.
                let style = rune::PillStyle::new()
                    .bg(paint.bg)
                    .fg(chip.ink)
                    .ring(paint.ring, paint.ring_width)
                    .radius(6.0)
                    .pad_x(4.0)
                    .margin_x(0.0);
                words = match chip.glyph {
                    ChipGlyph::Icon(glyph) => words.pill(chip.range.clone(), style.icon(glyph)),
                    ChipGlyph::Dot(pixels) => words.pill_with_image(chip.range.clone(), style, pixels),
                };
            } else {
                let icon = match chip.glyph {
                    ChipGlyph::Icon(glyph) => InlineIcon::glyph(glyph).color(chip.ink).size(12.0).gap(4.0),
                    ChipGlyph::Dot(pixels) => InlineIcon::image(pixels).size(6.0).radius(3.0).gap(4.0),
                };
                words = words.inline_icon(chip.range.start, icon);
            }
            if let Some(help) = chip.help {
                words = words.text_help(chip.range.clone(), help);
            }
            if let Some(open) = chip.link {
                // `cursor-pointer underline-offset-2 hover:underline`, in the chip's own ink.
                let link = Link::new(chip.range.clone(), open.url).role("button").label(open.label).help(open.help);
                words = words.link(link.hover(LinkPaint::new().underline(chip.ink)));
            }
        }
        let words = wire(words);
        let mut content = col().child(words);
        if self.variant == BubbleVariant::Ghost {
            content = content.w_full();
        } else {
            let edge = if self.variant == BubbleVariant::Outline { 1.0 } else { 0.0 };
            content = pad(content, PAD.map(|side| side + edge))
                .radius(RADIUS)
                .max_w(self.max_w);
            if edge > 0.0 {
                content = content.border(1.0, c.border);
            }
        }
        if let Some(f) = fill {
            content = content.fill(f);
        }
        let mut bubble = col().child(content);
        if let Some(r) = self.reactions {
            // `absolute -bottom-2.5 right-2`: pinned, so the bubble's layout doesn't change.
            bubble = bubble.child(r.pin(None, None, Some(8.0), Some(-10.0)));
        }
        match self.align {
            // `w-fit`: a boxed bubble is as wide as its text, not its row, so the reactions'
            // `right-2` measures from the bubble's own edge. `ghost` spans the row (`w-full`).
            BubbleAlign::Start if self.variant != BubbleVariant::Ghost => bubble.self_start(),
            BubbleAlign::Start => bubble,
            BubbleAlign::End => bubble.self_end().items_end(),
        }
    }
}

/// `BubbleGroup`: bubbles stacked 4 px apart.
pub fn bubble_group(bubbles: Vec<El>) -> El {
    col().min_w(0.0).gap(4.0).children(bubbles)
}

/// `BubbleReactions`: a small bordered pill (`👍 2`).
pub fn bubble_reactions(t: &Tokens, label: impl Into<String>) -> El {
    let c = &t.colors;
    let e = pad(row(), [3.0, 7.0, 3.0, 7.0])
        .gap(2.0)
        .items_center()
        .radius(PILL)
        .border(1.0, c.border)
        .fill(c.background)
        .child(text(label.into()).font(TEXT_XS).color(c.foreground));
    shadows(e, &t.shadows.elevation_sm)
}

#[cfg(test)]
#[path = "bubble_tests.rs"]
mod tests;
