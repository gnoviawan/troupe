//! The updater's toasts (React `UpdateAvailableToast.tsx`): the words each one carries, when
//! "Remind me tomorrow" holds the available toast back, and what is on screen for which
//! version. The toasts themselves are raised by the app (`app/src/updater_toast.rs`); this holds
//! no I/O, so the web build shares it.

use crate::updater::{AUR_UPDATE_COMMAND, Channel};

/// How long the available and ready toasts stay (`duration: 30000`), seconds.
pub const LINGER: f64 = 30.0;
/// "Remind me tomorrow" holds the available toast back this long (`oneDayInMs`), ms.
pub const REMINDER_MS: f64 = 24.0 * 60.0 * 60.0 * 1000.0;
/// The available toast's cancel button.
pub const REMIND_LABEL: &str = "Remind me tomorrow";
/// The ready toast's action.
pub const INSTALL_LABEL: &str = "Install and restart";
/// What a managed (AUR) build's "Use yay" tells the user (`toast.info('Run in terminal')`).
pub const YAY_TITLE: &str = "Run in terminal";
pub const YAY_COMMAND: &str = AUR_UPDATE_COMMAND;
/// A download that failed after the toast's Download (`toast.error`).
pub const DOWNLOAD_FAILED: &str = "Update download failed";
/// An install that failed (`confirmInstallAndRestart`).
pub const INSTALL_FAILED: &str = "Update install failed";

/// The toasts on screen, by the version each is for, so one shows once per version and comes
/// down once its state is gone (`shownAvailableFor`, `shownReadyFor`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ToastTrack {
    /// The available toast's version and its toast id.
    pub available: Option<(String, u64)>,
    /// The page the available toast's action opens; none when it downloads.
    pub page: Option<String>,
    /// The ready toast's version and its toast id.
    pub ready: Option<(String, u64)>,
    /// The download progress toast's version and its toast id.
    pub progress: Option<(String, u64)>,
    /// The version the available toast was last shown for.
    pub shown_available_for: Option<String>,
    /// The version the ready toast was last shown for.
    pub shown_ready_for: Option<String>,
    /// When "Remind me tomorrow" was last pressed, epoch ms; read from the install on first use.
    pub reminded_at: Option<f64>,
    /// `reminded_at` was read from where it persists.
    pub reminder_loaded: bool,
    /// The check that found this version came from Help > Check for Updates: it is answered
    /// whatever the reminder says.
    pub asked: bool,
    /// The user pressed Download on the toast: a failed download is reported in a toast too.
    pub download_from_toast: bool,
    /// The user confirmed Install and restart; the next poll does it (it needs the window).
    pub install_confirmed: bool,
    /// An install the toast or the card asked for is waiting on its confirm.
    pub install_asking: bool,
}

/// `shouldShowReminder`: the available toast shows unless a reminder was set less than a day ago.
pub fn reminder_due(reminded_at: Option<f64>, now_ms: f64) -> bool {
    reminded_at.is_none_or(|at| now_ms - at >= REMINDER_MS)
}

/// The available toast's title; nightly is named (`channel === 'nightly'`).
pub fn available_title(channel: Channel) -> &'static str {
    if channel == Channel::Nightly { "Nightly update available" } else { "Update available" }
}

/// The available toast's line, by update mode (a package manager's build is told to use yay).
/// A `manual` update is installed from its release page.
pub fn available_description(version: &str, managed: bool, manual: bool) -> String {
    if managed {
        format!("Version {version} is available. Update with yay.")
    } else if manual {
        format!("Version {version}. Open the download page to install it manually.")
    } else {
        format!("Version {version} is ready to download.")
    }
}

/// The available toast's action.
pub fn available_action(managed: bool, manual: bool) -> &'static str {
    if managed {
        "Use yay"
    } else if manual {
        "Open download page"
    } else {
        "Download"
    }
}

pub fn ready_description(version: &str) -> String {
    format!("Version {version} is downloaded. Troupe restarts to install it, and running terminal sessions close.")
}

pub fn progress_title(version: &str) -> String {
    format!("Downloading update {version}...")
}

pub fn progress_description(percent: u8) -> String {
    format!("{percent}% complete")
}

/// The install confirm's text (`confirmInstallAndRestart`): terminals are named when any run.
pub fn install_confirm(version: &str, terminals: bool) -> String {
    let target = if version.is_empty() { "the new version".to_owned() } else { format!("version {version}") };
    if terminals {
        format!("Troupe will install {target} and restart. Your running terminal sessions will be closed. Continue?")
    } else {
        format!("Troupe will install {target} and restart now. Continue?")
    }
}

#[cfg(test)]
#[path = "updater_toast_tests.rs"]
mod tests;
