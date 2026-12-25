//! Changing screens is instant, as in a native app.
//!
//! Rune fades whatever mounts or leaves without an `El::transition` of its own (0.3 s in,
//! 0.24 s out), so a full-window swap drew two screens through each other. The commit that
//! changes what the window shows lands whole instead. Every later commit keeps its motion, so
//! menus, switches and the other small parts still move.
//!
//! What only the host changes (a gate, a chat that loaded) needs no entry here: Rune already
//! lands a commit that no input caused.

use rune::El;

use crate::settings_view::Window;
use crate::{Route, State};

/// The screen the window shows and the full-window surfaces over it, as one comparable value.
fn shown(s: &State) -> String {
    let onboarding = s.onboarding_shown().then_some(s.first_run.step);
    let ssh = s.ssh.model.workspace_open.then_some(&s.ssh.model.active_tab);
    let quick = s.new_chat.quick.as_ref().map(|_| s.quick_chat_tab().map(|tab| tab.id().to_owned()));
    let settings = s.settings_window().map(|w| (w == Window::Project, s.window_page(w).id, &s.mcp_ui.detail));
    let palette = s.overlays.is_open(crate::palette::KEY);
    let themes = s.overlays.is_open(crate::theme_picker::KEY);
    format!(
        "{:?}",
        (&s.route, onboarding, s.opening_host(), s.is_offline_host_screen(), ssh, quick, settings, palette, themes)
    )
}

/// `root` landing this commit at once when the window's screen changed since the last build.
pub(crate) fn land(s: &State, root: El) -> El {
    // A chat's own window never changes screens, and the slot belongs to the main window.
    if matches!(s.route, Route::ThreadWindow(_)) {
        return root;
    }
    if ui::workspace::swapped("screen", shown(s)) { root.instant_changes() } else { root }
}

/// The phone's `main` landing this commit at once when its project or its tab changed. The desktop
/// shell and workspace do this for their own parts, and a phone draws neither. It covers the body
/// alone, so the drawer the pick came from still slides shut.
pub(crate) fn land_phone(s: &State, main: El) -> El {
    let project = s.active_project().map(|p| &p.id);
    let tab = crate::view::active_phone_tab(s).map(|tab| tab.id());
    let launcher = s.session.workspace.launcher_pane();
    if ui::workspace::swapped("phone-main", format!("{:?}", (project, tab, launcher))) { main.instant_changes() } else { main }
}

#[cfg(test)]
#[path = "screen_swap_tests.rs"]
mod tests;
