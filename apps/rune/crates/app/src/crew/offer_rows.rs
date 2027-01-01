//! How something looks that a teammate suggested, a routine or a skill: a row of the card under their
//! answer, and one on Today. Once it is answered it says so in the same place and is as high as it
//! was, so nothing under it moves.

use rune::{El, col, row, text};
use ui::{Button, ButtonSize, ButtonVariant};

use super::talk::Look;

pub(super) struct Offered {
    pub key: String,
    /// What is suggested, or who suggests something.
    pub title: String,
    /// The lines under it. The last one says what became of it.
    pub said: Vec<String>,
    /// It waits for an answer.
    pub waits: bool,
    /// The height it had while it waited.
    pub height: f32,
    pub press: Option<El>,
}

impl Offered {
    fn words(&self, look: Look) -> El {
        let c = &look.t.colors;
        let title = text(self.title.clone())
            .font(look.body(400.0))
            .color(if self.waits { c.foreground } else { c.muted_foreground })
            .wrap_anywhere();
        let last = self.said.len().saturating_sub(1);
        let said = self.said.iter().enumerate().map(|(n, words)| {
            let line = text(words.clone()).font(look.small(400.0)).color(c.muted_foreground).wrap_anywhere();
            if n < last {
                return line.key(format!("about-{n}"));
            }
            let line = line.key("said");
            if self.waits { line } else { line.color(c.secondary_foreground).role("status") }
        });
        col().key("words").grow(1.0).min_w(0.0).gap(2.0).child(title).children(said.collect::<Vec<_>>())
    }
}

/// The card under an answer, with a row for each suggestion.
pub(super) fn card(look: Look, key: String, label: &str, rows: Vec<El>) -> El {
    let c = &look.t.colors;
    let lined = rows.into_iter().enumerate();
    let lined = lined.map(|(n, one)| if n == 0 { one } else { one.border_sides([1.0, 0.0, 0.0, 0.0], c.border) });
    let out = col().key(key).role("list").label(label.to_owned()).w_full().radius(10.0).fill(c.card).border(1.0, c.border);
    out.children(lined.collect::<Vec<_>>())
}

pub(super) fn in_card(look: Look, glyph: El, offered: Offered) -> El {
    let words = offered.words(look);
    row()
        .key(offered.key)
        .role("listitem")
        .w_full()
        .min_h(offered.height.max(if look.phone { 60.0 } else { 52.0 }))
        .px(12.0)
        .py(8.0)
        .gap(10.0)
        .items_center()
        .child(row().shrink_by(0.0).child(glyph))
        .child(words)
        .children(offered.press)
}

/// The look of a row of `today_offers`.
pub(super) fn on_today(look: Look, face: El, offered: Offered) -> El {
    let (c, phone) = (&look.t.colors, look.phone);
    let words = offered.words(look);
    // Once it is answered its words are longer and its button is small. Beside each other they
    // need no more height than while it waited.
    let stacked = phone && offered.waits;
    let out = if stacked { col().gap(12.0) } else { row().gap(12.0).items_center() };
    let out = if phone { out.px(12.0).py(12.0) } else { out.pl(12.0).pr(10.0).py(10.0) };
    let out = out
        .key(offered.key)
        .role("group")
        .label(offered.title)
        .w_full()
        .min_h(offered.height.max(52.0))
        .radius(10.0)
        .fill(c.card)
        .border(0.5, c.border);
    if stacked {
        let head = row().w_full().gap(12.0).items_start().child(face).child(words);
        out.child(head).children(offered.press.map(|press| row().w_full().child(press.grow(1.0))))
    } else {
        out.child(face).child(words).children(offered.press)
    }
}

/// The button of a row, to answer it while it waits and then to see what came of it. `about` is what
/// it is called.
pub(super) fn button(look: Look, waits: bool, about: &str, key: String) -> El {
    let (words, variant) = if waits { ("Check it", ButtonVariant::Secondary) } else { ("Open", ButtonVariant::Ghost) };
    let out = Button::new(words)
        .variant(variant)
        .size(if look.phone { ButtonSize::Touch } else { ButtonSize::Xs })
        .build(look.t)
        .label(format!("{words}: {about}"))
        .shrink_by(0.0)
        .key(key);
    // A finger on a desktop window needs the same room as on a phone.
    if look.phone || ui::pointer::coarse() { out.min_h(44.0) } else { out }
}
