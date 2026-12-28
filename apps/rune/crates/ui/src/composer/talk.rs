//! The message box a person writes to teammates in: a card with the words over its buttons, on a
//! strip that always says who gets them. A teammate's chat draws it through [`super::view`], which
//! adds what only a chat has (`/`, waiting messages); a group and Today call
//! [`message_box`].

use rune::{col, row, text, El};
use theme::Tokens;

use super::view::{card_surface, rows, Rows};
use crate::type_::{TEXT_TOUCH, TEXT_XS};

/// The box's corner, on the card and on the strip under it.
pub const RADIUS: f32 = 20.0;

/// The line under the words.
pub struct Strip {
    pub key: String,
    /// The faces of who gets the message, 16 points each.
    pub faces: Vec<El>,
    pub words: String,
    /// It says what went wrong, in red.
    pub failed: bool,
}

/// What makes a chat's composer a teammate's message box.
pub struct Talk {
    /// Who is written to.
    pub name: String,
    pub strip: Strip,
}

pub struct MessageBox {
    /// Keys the box, and with `-card` its card.
    pub key: String,
    /// The field's own key: its focus shows on the card's edge.
    pub field_key: String,
    pub phone: bool,
    /// Nothing is written and the phone has no line to spare: the field sits between the buttons.
    pub one_row: bool,
    /// Somebody works on the last message.
    pub busy: bool,
    /// What goes along with the words, over them.
    pub files: Option<El>,
    /// A caption over the words ("History 2/6").
    pub above: Option<El>,
    pub field: El,
    /// The buttons at the left.
    pub start: Option<El>,
    /// Stop and Send, at the right.
    pub end: El,
    pub strip: Strip,
}

pub(super) fn strip(t: &Tokens, strip: Strip, phone: bool) -> El {
    let c = &t.colors;
    let faces =
        (!strip.faces.is_empty()).then(|| row().gap(2.0).items_center().children(strip.faces));
    row()
        .key(strip.key)
        .w_full()
        .min_h(36.0)
        .px(16.0)
        .py(6.0)
        .gap(6.0)
        .items_center()
        .children(faces)
        .child(
            text(strip.words)
                .role(if strip.failed { "alert" } else { "status" })
                .font(if phone { TEXT_TOUCH } else { TEXT_XS })
                .color(if strip.failed {
                    c.destructive
                } else {
                    c.muted_foreground
                })
                .wrap()
                .grow(1.0)
                .min_w(0.0),
        )
}

/// The card on its strip.
pub(super) fn tray(t: &Tokens, key: String, card: El, strip: El) -> El {
    let c = &t.colors;
    col()
        .key(key)
        .w_full()
        .radius(RADIUS)
        .border(0.5, c.border)
        .fill(c.muted)
        .child(card)
        .child(strip)
}

/// The whole box, as wide as the column it is put in.
pub fn message_box(t: &Tokens, parts: MessageBox) -> El {
    let phone = parts.phone;
    let card = rows(
        col().key(format!("{}-card", parts.key)).w_full(),
        Rows {
            key: &parts.key,
            phone,
            one_row: parts.one_row,
            pad: match (phone, parts.files.is_some()) {
                _ if parts.above.is_some() => [7.0, 16.0, 4.0, 16.0],
                (true, _) => [12.0, 16.0, 2.0, 16.0],
                (false, false) => [14.0, 16.0, 4.0, 16.0],
                (false, true) => [12.0, 16.0, 4.0, 16.0],
            },
            over: parts.files.into_iter().chain(parts.above).collect(),
            prompt: col().child(parts.field),
            start: parts.start,
            end: parts.end,
        },
    );
    let card = card_surface(t, parts.field_key, parts.busy, RADIUS, card);
    tray(t, parts.key, card, strip(t, parts.strip, phone))
}

#[cfg(test)]
#[path = "talk_tests.rs"]
mod tests;
