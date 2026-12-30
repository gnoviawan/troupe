//! The selector's panel: the search over everything, the providers beside one list, and the
//! model in use with its options under them. Every zone keeps its place and size whatever the
//! list shows; only a window too short for the panel makes it smaller, and then the rail and
//! the list scroll.

use rune::{El, Key, KeyEvent, Tx, col, el, row};
use theme::Tokens;

use super::chip::search_bar;
use super::flyout::flyout_focus_keys;
use super::list::column;
use super::rail::rail;
use super::strip::{Options, more_options, strip};
use super::{SelectorAct, SelectorHooks, SelectorSpec};

/// The panel inside its surface's one-point edge.
pub const PANEL_WIDTH: f32 = 340.0;
pub const PANEL_HEIGHT: f32 = 398.0;

pub fn selector_panel<S: 'static>(t: &'static Tokens, spec: &SelectorSpec<'_>, hooks: &SelectorHooks<S>, layer: &mut Vec<El>) -> El {
    zones(t, spec, PANEL_WIDTH, None, hooks, layer).h(PANEL_HEIGHT)
}

/// The panel's zones on a surface `width` wide. `foot` ends the options behind "More options".
pub(super) fn zones<S: 'static>(t: &'static Tokens, spec: &SelectorSpec<'_>, width: f32, foot: Option<El>, hooks: &SelectorHooks<S>, layer: &mut Vec<El>) -> El {
    let key = &spec.key;
    let has_foot = foot.is_some();
    let options = Options::of(spec, width, has_foot);
    let more = more_options(t, spec, &options, foot, hooks, layer);
    let body = row()
        .key(format!("{key}-selector-body"))
        .w_full()
        .grow(1.0)
        .shrink()
        .flex_basis(0.0)
        .min_h(0.0)
        .items_stretch()
        .child(rail(t, spec, hooks))
        .child(el().w(0.5).fill(t.colors.border))
        .child(column(t, spec, more, hooks));
    let line = || el().w_full().h(0.5).fill(t.colors.border);
    let mut panel = col()
        .key(format!("{key}-selector-panel"))
        .w_full()
        .min_h(0.0)
        .shrink()
        .child(search_bar(t, spec, hooks))
        .child(line())
        .child(body)
        .child(line())
        .child(strip(t, spec, &options, width, has_foot, hooks, layer));
    // Escape closes an open flyout first and leaves the panel open, wherever focus is in the
    // panel; focus goes to the flyout's button, as from inside it.
    if let Some(open) = spec.open_flyout.as_deref() {
        let close = hooks.act.clone();
        let (_, back_to) = flyout_focus_keys(key, open);
        panel = panel.on_key(move |s: &mut S, k: &KeyEvent, tx: &mut Tx| {
            if k.key != Key::Escape {
                return false;
            }
            close(s, SelectorAct::ToggleFlyout(None), tx);
            tx.focus(back_to.clone(), true);
            true
        });
    }
    panel
}
