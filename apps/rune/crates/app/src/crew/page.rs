//! What a page of the Crew workspace gives the shell: its top bar and what goes under it, and for
//! a page with a second column that column's bar too. Only the shell puts them together
//! ([`Page::desktop`]), so the room for the window's own buttons is made here for every page.

use model::crew::CrewPage;
use rune::{El, col, el, row};
use theme::Tokens;
use ui::shell::TOP_ROW;
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;

/// Under this a page has a phone's margins, however wide the window is.
const NARROW: f32 = 560.0;
/// The space at the sides of a page on a phone and in a narrow pane.
pub(super) const NARROW_SIDE: f32 = 16.0;

/// Whether a page in a pane `width` wide is a narrow one. Before the first layout it is not.
pub(super) fn is_narrow(width: f32) -> bool {
    width > 0.0 && width < NARROW
}

/// Whether the page on screen has as little room as on a phone, so what stands at the end of a line
/// there goes under it.
pub(super) fn is_tight(s: &State, phone: bool) -> bool {
    phone || is_narrow(s.crew_ui.pane_width.get())
}

/// Under this a phone has no room for a sentence beside a button.
const SMALL_PHONE: f32 = 360.0;

/// Whether a phone is one of the narrowest. Before the first layout it is not.
pub(super) fn is_small_phone() -> bool {
    window_width().is_some_and(|width| width < SMALL_PHONE)
}

/// How wide the window is, once a frame of it was laid out.
pub(super) fn window_width() -> Option<f32> {
    rune::memo::layout_size("overlay-root").map(|[width, _]| width)
}

/// The space at the sides of a page that has `wide` in a pane with room for it.
pub(super) fn side(s: &State, phone: bool, wide: f32) -> f32 {
    if is_tight(s, phone) { NARROW_SIDE } else { wide }
}

pub struct Page {
    key: &'static str,
    bar: Option<El>,
    body: Vec<El>,
    side: Option<Side>,
    banner: Banner,
}

/// How a page says that the crew is paused or read-only.
enum Banner {
    /// The first row of the page's own column.
    Card,
    Strip,
    /// On a desktop window the page draws it itself.
    Own,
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

    /// The paused or read-only banner under the bar.
    fn banner(&self, s: &State, t: &'static Tokens, phone: bool) -> Option<El> {
        match self.banner {
            Banner::Strip => Some(super::paused_strip::view(s, t, phone)),
            Banner::Card | Banner::Own if phone => Some(super::member_view::banner(s, t, true)),
            Banner::Own => None,
            Banner::Card => {
                let card = super::member_view::banner_card(s, t, false)?;
                let (pad, width) = column(self.key);
                let card = row().w_full().max_w(width + 2.0 * pad).px(pad).pt(16.0).child(card);
                let about = matches!(self.key, "crew-about-page" | "crew-group-about-page");
                Some(if about { super::about::in_place(s, card) } else { card })
            }
        }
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
        let banner = self.banner(s, t, false);
        let back = back_to_code(s, t);
        let mut bar = self.bar.unwrap_or_else(|| {
            row()
                .w_full()
                .h(TOP_ROW)
                .px(if back.is_some() { 16.0 } else { 0.0 })
                .items_center()
                .child(el().grow(1.0).h_full().window_drag())
        });
        if let Some(back) = back {
            bar.children.insert(0, back);
        }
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
        let banner = self.bar.is_some().then(|| self.banner(s, t, true)).flatten();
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

/// How far a page's column starts from the rail, and how wide it gets, on a desktop window. The
/// banner is in line with the page under it.
fn column(key: &str) -> (f32, f32) {
    match key {
        "crew-schedule" | "crew-activity" => (72.0, 860.0),
        "crew-approvals-page" | "crew-initiative-page" | "crew-projects-page" | "crew-your-phone-page" | "crew-about-page" | "crew-group-about-page" => (56.0, 900.0),
        "crew-apps-page" => (56.0, 960.0),
        "crew-hire-dialog" => (48.0, 600.0),
        _ => (72.0, 640.0),
    }
}

/// The way back to Code, first in the bar of a page of Crew that was opened there. The rail of
/// Settings has it.
fn back_to_code(s: &State, t: &'static Tokens) -> Option<El> {
    let shown = s.in_crew() && s.crew.crew_page != CrewPage::Settings && !super::shell::hiring(s) && s.page_from_code().is_some();
    shown.then(|| {
        Button::new("Back to Code")
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Xs)
            .icon(&theme::icons::ARROW_LEFT)
            .build(t)
            .shrink_by(0.0)
            .ml(-6.0)
            .mr(8.0)
            .key("crew-back-to-code")
            .on_press(|s: &mut State| s.leave_crew_page())
    })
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
