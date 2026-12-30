//! The macOS app menu: the View, Window and Help items Rune's standard menus (which bring Edit
//! and Minimize) lack, item for item as the Tauri app builds them (`build_app_menu` in
//! `src-tauri/src/lib.rs`, with its ids). Toggle DevTools has no Rune equivalent and is gone.
//! Linux and Windows have no app menu, as the Tauri app has none there.

use rune::Tx;
use troupe_app::State;

use crate::services;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Reload,
    ActualSize,
    ZoomIn,
    ZoomOut,
    ToggleFullScreen,
    Maximize,
    CloseTab,
    CheckForUpdates,
    RevealLogs,
    ExportLog,
    CopyLog,
    ExportLogDefault,
    LearnMore,
}

pub const LEARN_MORE_URL: &str = "https://github.com/gnoviawan/troupe";

/// The native items in the Tauri app's order: the menu, the Tauri menu id, the label, and what
/// it does.
pub const ITEMS: [(&str, &str, &str, Action); 13] = [
    ("View", "view-reload", "Reload", Action::Reload),
    ("View", "view-zoom-reset", "Actual Size", Action::ActualSize),
    ("View", "view-zoom-in", "Zoom In", Action::ZoomIn),
    ("View", "view-zoom-out", "Zoom Out", Action::ZoomOut),
    ("View", "view-toggle-fullscreen", "Toggle Full Screen", Action::ToggleFullScreen),
    ("Window", "maximize", "Maximize", Action::Maximize),
    ("Window", "window-close-tab", "Close Tab", Action::CloseTab),
    ("Help", "check-for-updates", "Check for Updates...", Action::CheckForUpdates),
    ("Help", "help-reveal-logs", "Reveal Log File", Action::RevealLogs),
    ("Help", "help-export-log-file", "Export Log File...", Action::ExportLog),
    ("Help", "help-copy-log-contents", "Copy Log Contents", Action::CopyLog),
    ("Help", "help-export-log-default", "Export Log to Default Directory", Action::ExportLogDefault),
    ("Help", "help-learn-more", "Learn More", Action::LearnMore),
];

/// Does what `action` names.
fn run(action: Action, s: &mut State, tx: &mut Tx) {
    log::info!("[menu] {action:?}");
    match action {
        Action::Reload => troupe_app::reload(s),
        Action::ActualSize => {
            s.fire("zoomReset", tx);
        }
        Action::ZoomIn => {
            s.fire("zoomIn", tx);
        }
        Action::ZoomOut => {
            s.fire("zoomOut", tx);
        }
        Action::ToggleFullScreen => tx.toggle_full_screen(),
        Action::Maximize => tx.toggle_maximized(),
        Action::CloseTab => {
            s.fire("closeTab", tx);
        }
        Action::CheckForUpdates => s.updater_check(true),
        Action::RevealLogs => services::reveal_logs(s),
        Action::ExportLog => services::export_log(tx),
        Action::CopyLog => services::copy_log(s, tx),
        Action::ExportLogDefault => services::export_log_default(s),
        Action::LearnMore => {
            if let Err(e) = tx.open_url(LEARN_MORE_URL) {
                s.toast_error("Could not open the link", &e.to_string());
            }
        }
    }
}

/// The native menu bar's items (macOS). Every item runs through `run`. Check for Updates shows
/// only where this build updates itself, so the entry never answers with a placeholder.
pub fn native_items() -> Vec<rune::MenuItem<State>> {
    items(troupe_app::updater_available())
        .map(|&(menu, id, label, action)| rune::MenuItem::new(label, native_action(action)).id(id).menu(menu))
        .collect()
}

/// [`ITEMS`], without Check for Updates when there is no updater.
fn items(updater: bool) -> impl Iterator<Item = &'static (&'static str, &'static str, &'static str, Action)> {
    ITEMS.iter().filter(move |item| updater || item.3 != Action::CheckForUpdates)
}

/// A plain `fn` for each action, as native items take.
fn native_action(action: Action) -> fn(&mut State, &mut Tx) {
    use Action as A;
    match action {
        A::Reload => |s, tx| run(A::Reload, s, tx),
        A::ActualSize => |s, tx| run(A::ActualSize, s, tx),
        A::ZoomIn => |s, tx| run(A::ZoomIn, s, tx),
        A::ZoomOut => |s, tx| run(A::ZoomOut, s, tx),
        A::ToggleFullScreen => |s, tx| run(A::ToggleFullScreen, s, tx),
        A::Maximize => |s, tx| run(A::Maximize, s, tx),
        A::CloseTab => |s, tx| run(A::CloseTab, s, tx),
        A::CheckForUpdates => |s, tx| run(A::CheckForUpdates, s, tx),
        A::RevealLogs => |s, tx| run(A::RevealLogs, s, tx),
        A::ExportLog => |s, tx| run(A::ExportLog, s, tx),
        A::CopyLog => |s, tx| run(A::CopyLog, s, tx),
        A::ExportLogDefault => |s, tx| run(A::ExportLogDefault, s, tx),
        A::LearnMore => |s, tx| run(A::LearnMore, s, tx),
    }
}

#[cfg(test)]
#[path = "menu_tests.rs"]
mod tests;
