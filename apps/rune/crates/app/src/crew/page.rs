//! What a page of the Crew workspace gives the shell: its top bar and what goes under it, and for
//! a page with a second column that column's bar too. Only the shell puts them together
//! ([`Page::desktop`]), so the room for the window's own buttons is made here for every page.

use rune::{El, col, el, row};
use theme::Tokens;
use ui::shell::TOP_ROW;

use crate::State;

pub struct Page {
    key: &'static str,
    bar: Option<El>,
    body: Vec<El>,
    side: Option<Side>,
    banner: Banner,
}

/// How a page says that the crew is paused or read-only.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Banner {
    Card,
    Strip,
    /// On a desktop window the page draws it itself.
    Own,
}

impl Banner {
    fn build(self, s: &State, t: &'static Tokens, phone: bool) -> El {
        match self {
            Banner::Strip => super::paused_strip::view(s, t, phone),
            Banner::Card | Banner::Own => super::member_view::banner(s, t, phone),
        }
    }
}

struct Side {
    column: El,
    bar: El,
    body: El,
}

impl Page {
    /// A page keyed `key`. A page without a bar of its own (the Settings pages) has an empty one
    /// on a desktop window, which moves the window.
    pub(super) fn new(key: &'static str) -> Self {
        Self {
            key,
            bar: None,
            body: Vec::new(),
            side: None,
            banner: Banner::Card,
        }
    }

    /// The page's top bar, a row [`TOP_ROW`] tall on a desktop window.
    pub(super) fn bar(mut self, bar: El) -> Self {
        self.bar = Some(bar);
        self
    }

    pub(super) fn child(mut self, body: El) -> Self {
        self.body.push(body);
        self
    }

    pub(super) fn children(mut self, body: impl IntoIterator<Item = El>) -> Self {
        self.body.extend(body);
        self
    }

    /// A conversation: while the crew is paused, one line under the bar says so and not the card.
    pub(super) fn strip(mut self) -> Self {
        self.banner = Banner::Strip;
        self
    }

    /// The page draws the banner among its own rows on a desktop window (`member_view::banner_card`).
    pub(super) fn own_banner(mut self) -> Self {
        self.banner = Banner::Own;
        self
    }

    /// A second column at the window's right edge: `column` with its width and border, then its
    /// own bar and body. A phone has one column.
    pub(super) fn side(mut self, column: El, bar: El, body: El) -> Self {
        self.side = Some(Side { column, bar, body });
        self
    }

    /// The page beside the rail. The window's own buttons cover `caption` points of its top right
    /// corner (0 without them): the bar that reaches that corner ends before them.
    pub(super) fn desktop(self, s: &State, t: &'static Tokens, caption: f32) -> El {
        let bar = self.bar.unwrap_or_else(|| {
            row()
                .w_full()
                .h(TOP_ROW)
                .child(el().grow(1.0).h_full().window_drag())
        });
        let (bar, side) = match self.side {
            Some(side) => (
                bar,
                Some(
                    side.column
                        .child(clear_of(side.bar, caption))
                        .child(side.body),
                ),
            ),
            None => (clear_of(bar, caption), None),
        };
        let banner = (self.banner != Banner::Own).then(|| self.banner.build(s, t, false));
        let main = col()
            .key("main")
            .grow(1.0)
            .h_full()
            .min_w(0.0)
            .child(bar)
            .children(banner)
            .children(self.body);
        row()
            .key(self.key)
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(main)
            .children(side)
    }

    /// The page on a phone. One with a header of its own has the banner under it; the shell draws
    /// both over the others.
    pub(super) fn phone(self, s: &State, t: &'static Tokens) -> El {
        let banner = self
            .bar
            .is_some()
            .then(|| self.banner.build(s, t, true));
        col()
            .key(self.key)
            .grow(1.0)
            .w_full()
            .min_h(0.0)
            .children(self.bar)
            .children(banner)
            .children(self.body)
    }
}

/// `bar` ending `caption` points from its right edge, in room that moves the window.
fn clear_of(bar: El, caption: f32) -> El {
    if caption <= 0.0 {
        return bar;
    }
    bar.pr(0.0).child(
        el().key("window-buttons")
            .ml(4.0)
            .w(caption)
            .min_w(caption)
            .h(TOP_ROW)
            .window_drag(),
    )
}

/// The room a chat's bar keeps for its face, its name and "Simple | Detailed".
const BAR: f32 = 440.0;

/// Whether a chat's bar has room for `about` in words. With less, the button is an icon and the
/// name keeps the room.
pub(super) fn about_in_words(s: &State, about: &str) -> bool {
    s.crew_ui.bar_width.get() >= BAR + 7.0 * about.chars().count() as f32
}
