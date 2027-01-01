//! The message box a person writes to teammates in: a card with the words over its buttons, on a
//! strip that always says who gets them. A teammate's chat draws it through [`super::view`], which
//! adds what only a chat has (`/`, waiting messages); a group and Today call
//! [`message_box`]. A group in Code has the box of Code's own chats ([`page_box`]).

use rune::{col, row, text, El};
use theme::Tokens;

pub use super::actions::plus;
use super::foot::LABEL;
use super::view::{self, card_surface, foot_side, rows, Rows, FOOT, OVER_FOOT};
use crate::type_::{TEXT_TOUCH, TEXT_XS};

/// The box's corner, on the card and on the strip under it.
pub const RADIUS: f32 = 20.0;

/// The line under the words.
#[derive(Default)]
pub struct Strip {
    pub key: String,
    /// The faces of who gets the message, 16 points each.
    pub faces: Vec<El>,
    pub words: String,
    /// It says what went wrong, in red.
    pub failed: bool,
    /// It never takes a second line, see [`Strip::on_phone`].
    pub one_line: bool,
}

/// The sides of the line and what is between a face and the words.
const SIDE: f32 = 16.0;
const GAP: f32 = 6.0;
const FACE: f32 = 16.0;
const FACE_GAP: f32 = 2.0;

impl Strip {
    /// A phone's line about who gets the words and what they wait for. It changes when a turn begins
    /// and ends, and the talk over the box would move with a second line. So it says `short` where
    /// its words don't fit in a box `width` wide.
    #[must_use]
    pub fn on_phone(mut self, short: String, width: Option<f32>) -> Self {
        let faces = self.faces.len() as f32;
        let beside = if self.faces.is_empty() { 0.0 } else { faces * (FACE + FACE_GAP) - FACE_GAP + GAP };
        // The box has an edge of half a pixel at each side.
        let room = width.map(|width| width - 1.0 - 2.0 * SIDE - beside);
        if room.is_some_and(|room| rune::text::advance(&self.words, TEXT_TOUCH).ceil() > room) {
            self.words = short;
        }
        self.one_line = true;
        self
    }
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
    /// Nothing is written, so the field sits between the buttons: on a phone, and in Code.
    pub one_row: bool,
    /// Somebody works on the last message.
    pub busy: bool,
    /// What goes along with the words, over them.
    pub files: Option<El>,
    /// What stands close over the words, also on one row: which earlier message shows ("History 2/6"),
    /// or what the message answers.
    pub above: Option<El>,
    pub field: El,
    /// The buttons at the left.
    pub start: Option<El>,
    /// Stop and Send, at the right.
    pub end: El,
    pub strip: Strip,
}

pub(super) fn strip(t: &Tokens, strip: Strip, phone: bool) -> El {
    let line = row().w_full().min_h(36.0).px(SIDE).py(6.0).gap(GAP);
    says(t, line, strip, phone)
}

/// `line` with who gets the message.
fn says(t: &Tokens, line: El, strip: Strip, phone: bool) -> El {
    let c = &t.colors;
    let faces =
        (!strip.faces.is_empty()).then(|| row().gap(FACE_GAP).items_center().children(strip.faces));
    let words = text(strip.words)
        .role(if strip.failed { "alert" } else { "status" })
        .font(if phone { TEXT_TOUCH } else { TEXT_XS })
        .color(if strip.failed {
            c.destructive
        } else {
            c.muted_foreground
        });
    let words = if strip.one_line {
        words.single_line().truncate()
    } else {
        words.wrap()
    };
    line.key(strip.key)
        .items_center()
        .children(faces)
        .child(words.grow(1.0).min_w(0.0))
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
pub fn message_box(t: &Tokens, mut parts: MessageBox) -> El {
    let (key, phone) = (parts.key.clone(), parts.phone);
    let line = strip(t, std::mem::take(&mut parts.strip), phone);
    tray(t, key, words(t, parts, RADIUS), line)
}

/// The box on a desktop in Code, which has the shape of the composer there: the card alone, and
/// under it on the page the line, where a chat says its folder. `narrow` is the pane.
pub fn page_box(t: &Tokens, mut parts: MessageBox, narrow: bool) -> El {
    let line = row().w_full().min_h(FOOT).px(foot_side(narrow) + LABEL).gap(LABEL);
    let line = says(t, line, std::mem::take(&mut parts.strip), false);
    let out = col().key(parts.key.clone()).w_full().gap(OVER_FOOT);
    out.child(words(t, parts, view::RADIUS)).child(line)
}

/// The card with the words and the buttons.
fn words(t: &Tokens, parts: MessageBox, corner: f32) -> El {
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
    card_surface(t, parts.field_key, parts.busy, corner, card)
}

#[cfg(test)]
#[path = "talk_tests.rs"]
mod tests;
