//! What the cards that wait on the user share: the panel, the action row with its three weights
//! of answer, the footer that carries it, and the box of facts a consent card shows.

use rune::{El, Icon, Shadow, col, icon, row, text};
use theme::Tokens;

use crate::paint::shadows;
use crate::type_::{MONO_TOUCH, MONO_XS, TEXT_TOUCH, TEXT_TOUCH_MEDIUM, TEXT_XS, TEXT_XS_MEDIUM};
use crate::{Button, ButtonSize, ButtonVariant};

/// The card's inset, left and right.
pub const INSET: f32 = 16.0;
const RADIUS: f32 = 16.0;

/// The panel round `card`: the popover ground, its hairline edge and the prompt panel's shadow.
pub fn panel(t: &Tokens, card: El) -> El {
    let mut list = vec![Shadow { spread: 0.5, color: t.colors.popover_edge, ..Shadow::default() }];
    list.extend(t.shadows.prompt_panel_shadow.iter().copied());
    shadows(card.w_full().radius(RADIUS).fill(t.colors.popover), &list)
}

/// A box inside a card: a command, the facts of a request.
pub fn inset(t: &Tokens, radius: f32) -> El {
    col().w_full().radius(radius).fill(t.colors.card).border(0.5, t.colors.border)
}

/// A short word about what it stands beside ("Recommended", "Computer Use", "secret"), on any
/// ground of a card, a picked row's too.
pub fn tag(t: &Tokens, glyph: Option<&'static Icon>, words: &str) -> El {
    let c = &t.colors;
    row()
        .min_h(20.0)
        .gap(4.0)
        .items_center()
        .px(if glyph.is_some() { 8.0 } else { 6.0 })
        .radius(4.0)
        .fill(c.muted)
        .children(glyph.map(|g| icon(g, 12.0).color(c.primary)))
        .child(text(words.to_owned()).font(TEXT_XS_MEDIUM).color(c.foreground).single_line())
}

/// How much an answer weighs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weight {
    /// The answer the card asks for; one per card.
    Primary,
    /// Another way to say yes.
    Secondary,
    /// No: destructive ink without a fill.
    Refuse,
    /// Neither yes nor no.
    Quiet,
}

/// A card's answer. One whose label is the agent's, or long, also takes [`Button::wrap`].
pub fn answer(t: &Tokens, label: impl Into<String>, weight: Weight, phone: bool) -> Button {
    let b = Button::new(label).size(if phone { ButtonSize::Touch } else { ButtonSize::Sm });
    match weight {
        Weight::Primary => b,
        Weight::Secondary => b.variant(ButtonVariant::Secondary),
        Weight::Refuse => b.variant(ButtonVariant::Ghost).ink(t.colors.destructive),
        Weight::Quiet => b.variant(ButtonVariant::Ghost).rest_ink(t.colors.muted_foreground),
    }
}

/// The answers of a card: `start` from the left, `end` at the right edge. What doesn't fit goes
/// on the next line, and `end` keeps its edge there.
pub fn actions(phone: bool, start: Vec<El>, end: Vec<El>) -> El {
    let gap = if phone { 12.0 } else { 8.0 };
    let line = || row().gap(gap).items_center().flex_wrap().max_w_full();
    let end = (!end.is_empty()).then(|| line().grow(1.0).justify_end().children(end));
    line().w_full().children(start).children(end)
}

/// [`actions`] under a hairline, at the foot of a card.
pub fn footer(t: &Tokens, phone: bool, start: Vec<El>, end: Vec<El>) -> El {
    col().w_full().px(INSET).py(12.0).border_sides([0.5, 0.0, 0.0, 0.0], t.colors.border).child(actions(phone, start, end))
}

/// A fact's value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ink {
    /// What the request is about.
    Strong,
    /// An address or an identifier.
    Code,
    Plain,
}

/// One line of [`facts`]. A long value wraps: the reader answers for all of it.
pub fn fact(t: &Tokens, label: &str, values: &[(String, Ink)], phone: bool) -> El {
    let c = &t.colors;
    let (small, strong, code) = if phone { (TEXT_TOUCH, TEXT_TOUCH_MEDIUM, MONO_TOUCH) } else { (TEXT_XS, TEXT_XS_MEDIUM, MONO_XS) };
    let value = |(words, ink): &(String, Ink)| {
        let (font, color) = match ink {
            Ink::Strong => (strong, c.foreground),
            Ink::Code => (code, c.muted_foreground),
            Ink::Plain => (small, c.muted_foreground),
        };
        text(words.clone()).font(font).color(color).wrap_anywhere()
    };
    row()
        .w_full()
        .gap(8.0)
        .items_start()
        .child(text(label.to_owned()).font(small).color(c.muted_foreground).w(if phone { 80.0 } else { 64.0 }))
        .child(col().grow(1.0).min_w(0.0).children(values.iter().map(value)))
}

/// The box of a consent card's facts.
pub fn facts(t: &Tokens, lines: Vec<El>) -> El {
    inset(t, 8.0).gap(4.0).px(12.0).py(8.0).children(lines)
}
