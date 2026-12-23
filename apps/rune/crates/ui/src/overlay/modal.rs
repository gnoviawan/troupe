//! Troupe's own modal card (`NewGroupModal`, `NewProjectModal`, `NewWorktreeModal`): a `card`
//! panel 400 px wide at most, an 8 px radius and a hairline border, over a 60 % `overlay`
//! wash. The header row (`px-4 py-3`, `secondary/50`) holds the 14 px semibold title and a
//! 28 px ghost ✕; the body is `p-4`; the footer row repeats the header's fill with its buttons at the
//! end. This is not the shadcn `Dialog`, whose panel has no header or footer bands.

use rune::{El, col, row, text};
use theme::Tokens;

use super::{Close, OverlayMotion, animate, centred_layer, scrim_animated, window_height};
use crate::paint::{clipped, shadows};
use crate::type_::sans;

/// `Modal::new("new-group", "Create new group").child(body).footer(buttons).open(..)
/// .on_close(..).build(t, &mut layer)`. The card is keyed `{key}-dialog`.
pub struct Modal {
    key: String,
    title: String,
    body: Vec<El>,
    footer: Vec<El>,
    width: f32,
    open: bool,
    close: Option<Close>,
    max_h: Option<f32>,
}

impl Modal {
    pub fn new(key: impl Into<String>, title: impl Into<String>) -> Modal {
        Modal {
            key: key.into(),
            title: title.into(),
            body: Vec::new(),
            footer: Vec::new(),
            width: 400.0,
            open: false,
            close: None,
            max_h: None,
        }
    }
    pub fn child(mut self, e: El) -> Self {
        self.body.push(e);
        self
    }
    pub fn footer(mut self, e: El) -> Self {
        self.footer.push(e);
        self
    }
    /// The card's widest (`max-w-lg` is 512).
    pub fn width(mut self, w: f32) -> Self {
        self.width = w;
        self
    }
    /// A card taller than the window (`window_h`) scrolls in its layer instead of running off
    /// screen; one that fits stays centred. Unset, the overlay root's last laid-out height is
    /// used.
    pub fn max_height(mut self, window_h: f32) -> Self {
        self.max_h = Some(window_h);
        self
    }
    pub fn open(mut self, o: bool) -> Self {
        self.open = o;
        self
    }
    pub fn on_close<S: 'static>(mut self, f: impl Fn(&mut S) + Clone + 'static) -> Self {
        self.close = Some(Close::new(f));
        self
    }

    pub fn build(self, t: &Tokens, layer: &mut Vec<El>) {
        let (Some(close), true) = (self.close, self.open) else {
            return;
        };
        let c = &t.colors;
        // A 28 px ghost ✕: hover and pressed washes, focusable.
        let close_button = close.press(super::close_button(t, "Close", 28.0));
        let band = |key: &str| {
            row()
                .key(key.to_owned())
                .w_full()
                .px(16.0)
                .py(12.0)
                .items_center()
                .fill(c.secondary.alpha(0.5))
        };
        // 8 px of padding around the 28 px ✕ keeps the header band at its 44 px (`py-3` around
        // the 20 px title line).
        let header = band("header")
            .py(8.0)
            .pr(8.0)
            .justify_between()
            .border_sides([0.0, 0.0, 1.0, 0.0], c.border)
            .child(
                text(self.title.clone())
                    .key("title")
                    .font(sans(14.0, 600.0, 20.0))
                    .color(c.foreground)
                    .role("heading"),
            )
            .child(close_button);
        let card = col()
            .key(format!("{}-dialog", self.key))
            .role("dialog")
            .label(self.title)
            .w_full()
            .max_w(self.width)
            .fill(c.card)
            .border(1.0, c.border);
        let body = col().key("body").w_full().padding(16.0).gap(16.0).children(self.body);
        let mut content = col().child(header).child(body);
        if !self.footer.is_empty() {
            content = content.child(
                band("footer")
                    .justify_end()
                    .gap(8.0)
                    .border_sides([1.0, 0.0, 0.0, 0.0], c.border)
                    .children(self.footer),
            );
        }
        let card = clipped(card, 8.0, content);
        let card = close.surface(animate(shadows(card, &t.shadows.elevation_lg), OverlayMotion::Dialog, t));
        layer.push(scrim_animated(t, format!("{}-scrim", self.key), c.overlay.alpha(0.6)).backdrop_blur(4.0));
        layer.push(centred_layer(format!("{}-layer", self.key), card, self.max_h.or_else(window_height)));
    }
}
