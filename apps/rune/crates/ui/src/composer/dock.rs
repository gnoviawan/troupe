//! The one layout of a notice docked at the top of the composer card (a stopped chat, a failed
//! turn, a usage limit): on a soft tint of its tone, an icon, the title and the text, then a row
//! of actions. Secondary actions start on the text's edge, the one primary sits at the right, and
//! Dismiss comes last.

use rune::{El, Icon, col, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use crate::type_::{TEXT_SM_MEDIUM, TEXT_TOUCH, TEXT_TOUCH_MEDIUM, TEXT_XS_RELAXED};
use crate::{Button, ButtonSize, ButtonVariant};

/// The notice's icon, and the text's distance from it.
pub(crate) const ICON: f32 = 15.0;
pub(crate) const ICON_GAP: f32 = 10.0;

/// What kind of notice it is: its icon's ink, and the ground a tenth of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tone {
    Warning,
    Destructive,
    Neutral,
}

impl Tone {
    pub(crate) fn ink(self, t: &Tokens) -> rune::Color {
        match self {
            Tone::Warning => t.colors.warning,
            Tone::Destructive => t.colors.destructive,
            Tone::Neutral => t.colors.muted_foreground,
        }
    }
}

pub(crate) struct Dock<'a> {
    pub key: String,
    pub role: &'static str,
    pub tone: Tone,
    pub icon: &'static Icon,
    pub title: &'a str,
    pub text: Option<&'a str>,
    pub phone: bool,
    /// The secondary actions, in order.
    pub secondary: Vec<El>,
    /// The first secondary action's own left padding, which hangs outside the text's edge.
    pub hang: f32,
    pub primary: Option<El>,
    pub dismiss: Option<El>,
    /// What an action opened, under the row.
    pub below: Option<El>,
}

impl Dock<'_> {
    pub(crate) fn build(self, t: &Tokens) -> El {
        let c = &t.colors;
        let (title, body) = fonts(self.phone);
        let words = col()
            .grow(1.0)
            .min_w(0.0)
            .gap(2.0)
            .child(text(self.title.to_owned()).font(title).color(c.foreground).wrap())
            .children(self.text.map(|words| text(words.to_owned()).font(body).color(c.foreground).wrap()));
        let head = row().w_full().gap(ICON_GAP).items_start().child(glyph(t, self.icon, self.tone, title.line_px())).child(words);
        let edge = if self.dismiss.is_some() { 8.0 } else { 16.0 };
        let has_actions = !self.secondary.is_empty() || self.primary.is_some();
        // Dismiss alone needs no row of its own.
        let (aside, dismiss) = if has_actions { (None, self.dismiss) } else { (self.dismiss, None) };
        let actions = row()
            .w_full()
            .pl(ICON + ICON_GAP - self.hang)
            .gap(8.0)
            .items_center()
            .flex_wrap()
            .children(self.secondary)
            .child(row().grow(1.0).gap(8.0).items_center().justify_end().children(self.primary).children(dismiss));
        col()
            .key(self.key)
            .role(self.role)
            .w_full()
            .gap(10.0)
            .py(12.0)
            .pl(16.0)
            .pr(edge)
            .fill(self.tone.ink(t).alpha(0.1))
            .child(head.children(aside))
            .children(has_actions.then_some(actions))
            .children(self.below)
    }
}

/// The title's and the text's fonts.
pub(crate) fn fonts(phone: bool) -> (rune::TextStyle, rune::TextStyle) {
    if phone { (TEXT_TOUCH_MEDIUM, TEXT_TOUCH) } else { (TEXT_SM_MEDIUM, TEXT_XS_RELAXED) }
}

/// The notice's icon, centred on a first line `line` points tall.
pub(crate) fn glyph(t: &Tokens, glyph: &'static Icon, tone: Tone, line: f32) -> El {
    row().h(line).items_center().a11y_hidden().child(icon(glyph, ICON).color(tone.ink(t)))
}

/// The size of a dock's buttons, and the padding of a ghost one.
pub(crate) fn size(phone: bool) -> (ButtonSize, f32) {
    if phone { (ButtonSize::Touch, 16.0) } else { (ButtonSize::Xs, 8.0) }
}

/// A secondary action.
pub(crate) fn ghost(phone: bool, label: impl Into<String>) -> Button {
    Button::new(label).variant(ButtonVariant::Ghost).size(size(phone).0)
}

/// The primary action.
pub(crate) fn primary(phone: bool, label: impl Into<String>) -> Button {
    Button::new(label).size(size(phone).0)
}

pub(crate) fn dismiss(t: &Tokens, label: &str, key: String) -> El {
    Button::icon_only(&i::X, label, ButtonSize::IconXs)
        .variant(ButtonVariant::Ghost)
        .glyph(14.0)
        .rest_ink(t.colors.muted_foreground)
        .build(t)
        .key(key)
        .help(label.to_owned())
}
