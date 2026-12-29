//! What the window's own controls take of the view: the caption buttons drawn over its top right
//! (Windows, and a Linux desktop that leaves the frame to the app) and the macOS traffic lights.

use rune::{Cx, El, icon, row};
use theme::Tokens;
use theme::icons as i;
use ui::shell::{self, TOP_ROW};

use crate::State;

/// What the window's own controls take of the view, from `Cx::chrome_insets`.
#[derive(Clone, Copy)]
pub(crate) struct Caption {
    /// The view is the window's titlebar (Windows): the shell's top row, or a drag band over a
    /// screen without one.
    pub(crate) titlebar: bool,
    /// The caption buttons' width from the window's right edge; 0 in full screen and where the
    /// native titlebar stays.
    pub(crate) width: f32,
    /// How far the window's controls reach from its left edge: the macOS traffic lights, or
    /// caption buttons mirrored to the left. 0 in full screen and while they are hidden. The
    /// expanded rail's header steps aside for them.
    pub(crate) lights: f32,
}

impl Caption {
    /// This frame's, noted for the kit's own right-edge panels (`ui::shell::sync_caption`).
    pub(crate) fn read(s: &State, cx: &Cx<State>) -> Self {
        let caption = if s.draws_caption {
            Self {
                titlebar: true,
                width: 3.0 * BUTTON,
                lights: 0.0,
            }
        } else {
            Self::on(cx.chrome_insets(), cfg!(target_os = "macos"))
        };
        shell::sync_caption(caption.width);
        caption
    }

    /// The insets on macOS (`mac`) or elsewhere. macOS has a Rune titlebar too (`main.rs`),
    /// only to place and hide the traffic lights: the shell's top row already sits under them,
    /// so no screen needs a band there.
    pub(crate) fn on(insets: rune::ChromeInsets, mac: bool) -> Self {
        let titlebar = insets.height > 0.0 && !mac;
        Self {
            titlebar,
            width: if titlebar { insets.trailing } else { 0.0 },
            lights: insets.leading,
        }
    }

    /// Whether the window's buttons at its left (a Linux desktop that mirrors them) need a row of
    /// their own over the frame: a rail `rail` wide, folded or narrow, has no room for its own
    /// controls beside them, and they would lie over the page as well. Never on macOS, which hides
    /// its lights while the rail is folded.
    pub(crate) fn above(self, rail: f32) -> bool {
        self.titlebar && self.lights > 0.0 && rail < self.lights + HEADER
    }
}

/// What the rail's header puts beside buttons at the window's left: the gap, the mark, the toggle
/// and the toggle's margin.
const HEADER: f32 = shell::TRAFFIC_LIGHT_GAP + 28.0 + 28.0 + 16.0;

/// A Windows caption button's width.
const BUTTON: f32 = rune::Titlebar::CAPTION_BUTTON_WIDTH;
/// The key of [`drawn`].
pub(crate) const DRAWN: &str = "scene-caption-buttons";

/// A stand-in for the buttons Windows draws, for a snapshot scene (`State::draws_caption`): a
/// headless Linux window has none.
pub(crate) fn drawn(t: &Tokens) -> El {
    row()
        .key(DRAWN)
        .pin(None, Some(0.0), Some(0.0), None)
        .h(TOP_ROW)
        .a11y_hidden()
        .children([&i::MINUS, &i::SQUARE, &i::X].map(|glyph| {
            row()
                .w(BUTTON)
                .h_full()
                .center()
                .child(icon(glyph, 14.0).color(t.colors.foreground).a11y_hidden())
        }))
}
