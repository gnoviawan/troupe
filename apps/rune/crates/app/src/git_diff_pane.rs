//! The states and the layout track of `GitDiffPane` (`components/git/GitDiffPane.tsx`): the
//! "Inline | Split" segmented control in the header, the empty "No diff available" card and
//! the "Couldn't load this diff." failure card with its Retry.

use rune::{El, col, icon, row, text};
use rune_kit::diff::DiffMode;
use theme::Tokens;
use ui::base::panel_styles::Segmented;
use ui::git::glyph;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;

/// `VIEW_MODES`: the segment labels, in order.
const MODES: [&str; 2] = ["Inline", "Split"];

/// The default detail under "No diff available" (`GitDiffPane`'s empty state).
pub(crate) const EMPTY_DETAIL: &str = "This file may be ignored by Git, unchanged relative to the selected base, or unavailable for diff preview.";

/// `DiffModeTrack`: Inline | Split. Segment `i` is keyed `"diff-mode-{id}/{i}"`; a press lays
/// every open diff out that way and saves it for this device.
pub(crate) fn mode_track(s: &State, t: &Tokens, id: &str) -> El {
    let active = usize::from(s.session.git.diff_mode.mode == DiffMode::Split);
    Segmented::new("Diff view mode", &MODES, active).build(t, &format!("diff-mode-{id}"), false, |s: &mut State, i: usize| {
        s.set_diff_mode(if i == 1 { DiffMode::Split } else { DiffMode::Unified });
    })
}

/// The 40 px round icon over a title and an optional detail, centered in the pane.
fn card(t: &Tokens, glyph_name: &str, title: &str, detail: Option<&str>) -> El {
    let c = &t.colors;
    let mut body = col()
        .grow(1.0)
        .w_full()
        .center()
        .padding(32.0)
        .child(
            row()
                .size(40.0, 40.0)
                .mb(12.0)
                .radius(20.0)
                .center()
                .fill(c.secondary)
                .child(icon(glyph(glyph_name), 18.0).color(c.muted_foreground.alpha(0.6))),
        )
        .child(text(title.to_owned()).font(sans(14.0, 500.0, 20.0)).color(c.foreground).mb(4.0));
    if let Some(detail) = detail {
        body = body.child(text(detail.to_owned()).font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground).wrap().max_w(260.0).align(rune::Align::Center));
    }
    body
}

/// The empty diff: `emptyNotice?.title ?? 'No diff available'` over its detail.
pub(crate) fn empty(t: &Tokens, title: &str, detail: Option<&str>) -> El {
    card(t, "FileText", title, detail)
}

/// A failed load: "Couldn't load this diff.", the host's reason and a Retry.
pub(crate) fn failure(t: &Tokens, retry_key: String, detail: &str, on_retry: impl Fn(&mut State) + 'static) -> El {
    let c = &t.colors;
    let retry = Button::new("Retry").variant(ButtonVariant::Secondary).size(ButtonSize::Sm).build(t).key(retry_key).on_press(on_retry);
    card(t, "AlertTriangle", "Couldn't load this diff.", None)
        .child(text(detail.to_owned()).font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground).wrap().max_w(320.0).mb(12.0).align(rune::Align::Center))
        .child(retry)
}
