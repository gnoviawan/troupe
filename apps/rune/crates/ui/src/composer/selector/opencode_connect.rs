//! "Connect a provider" under OpenCode's model list. It stays in sight however long the list is.

use rune::{El, Tx, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use super::rows::{ROW_PX, Scale};
use super::{SelectorAct, SelectorHooks, SelectorSpec};
use crate::base::button::GHOST_PRESS;

/// The method id of the `SignInMethod` press.
pub const METHOD: &str = "troupe-opencode-connect";
pub const LABEL: &str = "Connect a provider";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Connect {
    pub config_id: String,
    /// The sign-in terminal is open.
    pub running: bool,
}

pub(super) fn row_of<S: 'static>(t: &Tokens, spec: &SelectorSpec<'_>, hooks: &SelectorHooks<S>) -> Option<El> {
    let connect = spec.connect.as_ref()?;
    let c = &t.colors;
    let scale = Scale::of(spec);
    let off = spec.disabled || connect.running;
    let label = if connect.running { "Finish in the terminal" } else { LABEL };
    let mut button = row()
        .key(format!("{}-connect-provider", spec.key))
        .role("button")
        .label(label)
        .w_full()
        .min_h(scale.row())
        .px(ROW_PX)
        .gap(8.0)
        .items_center()
        .radius(6.0)
        .focusable(!off)
        .disabled(off)
        .child(icon(&i::PLUS, 14.0).color(c.muted_foreground).a11y_hidden())
        .child(text(label).font(scale.words()).color(if off { c.muted_foreground } else { c.foreground }).single_line().truncate().min_w(0.0));
    if !off {
        let (on, config_id) = (hooks.act.clone(), connect.config_id.clone());
        button = button
            .hover(c.foreground.alpha(0.06))
            .press(c.foreground.alpha(GHOST_PRESS))
            .press_on_return()
            .on_press(move |s: &mut S, tx: &mut Tx| {
                on(s, SelectorAct::SignInMethod { config_id: config_id.clone(), method_id: METHOD.to_owned() }, tx)
            });
    }
    Some(col().w_full().child(el().w_full().h(0.5).fill(c.border)).child(col().w_full().padding(4.0).child(button)))
}
