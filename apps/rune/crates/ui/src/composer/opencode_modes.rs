//! OpenCode's modes are its agents. The menu lists them in OpenCode's order, with no risk
//! groups: a custom agent named `auto` or `default` means nothing of the kind. Only the mode
//! Troupe adds ([`ASK_MODE`]) is sure to ask before it acts.

use model::acp::opencode::ASK_MODE;
use theme::icons as i;

use super::controls::{ControlAct, ModeRow, ModeView, OnControl};
use crate::overlay::{Menu, MenuItem};

pub const HEADING: &str = "OpenCode agents";
pub const CYCLE_HINT: &str = "Shift+Tab in the message field switches to the next agent.";
const ASK_NAME: &str = "Ask first";
const ASK_ABOUT: &str = "Asks for your approval before it acts.";

/// The glyph of an OpenCode agent.
#[must_use]
pub fn glyph(id: &str) -> &'static rune::Icon {
    match id {
        "build" => &i::WRENCH,
        "plan" => &i::LIST_CHECKS,
        ASK_MODE => &super::glyphs::SHIELD,
        _ => &i::BOT,
    }
}

/// The name an agent shows. OpenCode names a custom agent by its id.
#[must_use]
pub fn name(id: &str, name: &str) -> String {
    if id == ASK_MODE && (name.trim().is_empty() || name == id) {
        return ASK_NAME.to_owned();
    }
    if name.trim().is_empty() { id.to_owned() } else { name.to_owned() }
}

#[must_use]
pub fn description(id: &str, said: Option<&str>) -> Option<String> {
    let said = said.map(str::trim).filter(|d| !d.is_empty());
    said.or((id == ASK_MODE).then_some(ASK_ABOUT)).map(str::to_owned)
}

/// The agent after `current`, and the first after the last.
#[must_use]
pub fn next(view: &ModeView) -> Option<&ModeRow> {
    if view.modes.len() < 2 {
        return None;
    }
    let at = view.modes.iter().position(|m| m.id == view.current).map_or(0, |at| (at + 1) % view.modes.len());
    view.modes.get(at)
}

/// `menu` filled with the agents of `view`.
pub(super) fn fill<S: 'static>(menu: Menu, view: &ModeView, on: &OnControl<S>) -> Menu {
    let mut menu = menu.name(HEADING).label(HEADING);
    for mode in &view.modes {
        let (pick, id) = (on.clone(), mode.id.clone());
        let mut item = MenuItem::new(name(&mode.id, &mode.name))
            .icon(glyph(&mode.id))
            .picked(mode.id == view.current)
            .on_select(move |s: &mut S| pick(s, ControlAct::Mode(id.clone())));
        if let Some(about) = description(&mode.id, mode.description.as_deref()) {
            item = item.description(about);
        }
        menu = menu.item(item);
    }
    if view.modes.len() > 1 && !crate::pointer::coarse() {
        menu = menu.separator().note(CYCLE_HINT);
    }
    menu
}

#[cfg(test)]
#[path = "opencode_modes_tests.rs"]
mod tests;
