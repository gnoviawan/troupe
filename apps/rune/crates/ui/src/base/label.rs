//! `Label` (`components/ui/label.tsx`): 14 px medium, one line tall. A label for a disabled
//! control draws at 70 % opacity. [`label_for`] is the `htmlFor` form: a press on it focuses
//! the control it names.

use rune::{El, Tx, TxHandler, text};
use theme::Tokens;

use crate::type_::sans;

pub fn label(t: &Tokens, s: impl Into<String>, disabled: bool) -> El {
    let e = text(s.into()).font(sans(14.0, 500.0, 14.0)).color(t.colors.foreground);
    if disabled { e.opacity(0.7) } else { e }
}

/// A [`label`] whose press focuses the element keyed `field_key` (`<label htmlFor>`), without
/// a ring, as a click on a web label does. A disabled label does nothing.
pub fn label_for(t: &Tokens, s: impl Into<String>, disabled: bool, field_key: impl Into<String>) -> El {
    let e = label(t, s, disabled);
    if disabled {
        return e;
    }
    let key: String = field_key.into();
    // Not a Tab stop and not a button: the control it names is the one that takes focus.
    e.on_press(TxHandler::any(move |tx: &mut Tx| tx.focus(key.clone(), false)))
        .role("label")
        .focusable(false)
}

#[cfg(test)]
#[path = "label_tests.rs"]
mod tests;
