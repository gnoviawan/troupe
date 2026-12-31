//! The Rune desktop updater's model: the release channels (`rune.updateChannel`), the manifest
//! each one reads, and what the version card shows in each phase, word for word as the classic
//! `VersionCard` and `UpdatesGroup` show it. The check, download and install run in the desktop
//! crate; this holds no I/O, so the web build shares it.
//!
//! Started by the classic app (Classic mode), Rune follows the shell: the channel is the
//! shell's `updater.updateChannel` in `updater-preferences.json`, and the check reads the
//! shell's own feed (`latest.json` on Stable, `nightly.json` on Nightly), so the version offered
//! is the one the shell installs. Rune's `rune.updateChannel` then only says whether checks are
//! off. Standalone, Rune reads its own manifests.

use serde_json::Value;

/// The app setting that holds the channel.
pub const CHANNEL_KEY: &str = "rune.updateChannel";
/// Rune's nightly manifest, beside the nightly release's Rune archives.
pub const NIGHTLY_MANIFEST: &str = "https://github.com/gnoviawan/troupe/releases/download/nightly/rune-nightly.json";
/// Rune's stable manifest, on the newest stable release.
pub const STABLE_MANIFEST: &str = "https://github.com/gnoviawan/troupe/releases/latest/download/rune-stable.json";
/// The shell's stable feed: the updater endpoint in `src-tauri/tauri.conf.json`.
pub const SHELL_STABLE_MANIFEST: &str = "https://github.com/gnoviawan/troupe/releases/latest/download/latest.json";
/// The shell's nightly feed: `UpdateChannel::Nightly.manifest_url()` in `src-tauri`, the
/// signed channel endpoint the classic updater checks on Nightly.
pub const SHELL_NIGHTLY_MANIFEST: &str = "https://github.com/gnoviawan/troupe/releases/download/nightly/nightly.json";
/// The newest stable release at GitHub, asked when a stable feed isn't published
/// (`UPSTREAM_LATEST_RELEASE_URL`).
pub const LATEST_RELEASE: &str = "https://api.github.com/repos/gnoviawan/troupe/releases/latest";
/// Where the releases are: no other page is ever opened for an update.
pub const RELEASES_PAGE: &str = "https://github.com/gnoviawan/troupe/releases/";
/// The shell's updater settings in the data dir, and its channel key.
pub const SHELL_PREFERENCES_FILE: &str = "updater-preferences.json";
pub const SHELL_CHANNEL_KEY: &str = "updater.updateChannel";
/// What the classic AUR build tells its users (`AUR_UPDATE_COMMAND`).
pub const AUR_UPDATE_HINT: &str = "Update through the AUR with:";
pub const AUR_UPDATE_COMMAND: &str = "yay -S termul-manager";
/// What Check for Updates says on the web: the server serves the client.
pub const WEB_UPDATES: &str = "Updates come with your Troupe server";

/// A release channel, or no checks at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Channel {
    Stable,
    Nightly,
    Off,
}

/// One channel's row in the table: its stored value, label, help and Rune manifest (none for
/// Off).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChannelRow {
    pub channel: Channel,
    pub value: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    pub manifest: Option<&'static str>,
}

/// The channels in the order the segmented control shows them.
pub const CHANNELS: [ChannelRow; 3] = [
    ChannelRow { channel: Channel::Stable, value: "stable", label: "Stable", description: "Production releases. Most reliable.", manifest: Some(STABLE_MANIFEST) },
    ChannelRow { channel: Channel::Nightly, value: "nightly", label: "Nightly", description: "Automated main-branch builds.", manifest: Some(NIGHTLY_MANIFEST) },
    ChannelRow { channel: Channel::Off, value: "none", label: "Don't check for updates", description: "Troupe does not check for a new version.", manifest: None },
];

/// The notice under the group on Nightly (the classic text, signed in-app variant).
pub const NIGHTLY_NOTICE: &str = "Nightly builds are automated from the latest commit and may be unstable. Updates are signed and install in the app.";

impl Channel {
    pub fn row(self) -> &'static ChannelRow {
        CHANNELS.iter().find(|r| r.channel == self).unwrap_or(&CHANNELS[1])
    }

    /// The Rune manifest a standalone check reads; `None` skips the check.
    pub fn manifest(self) -> Option<&'static str> {
        self.row().manifest
    }

    /// The shell's feed a Classic-mode check reads; `None` skips the check.
    pub fn shell_manifest(self) -> Option<&'static str> {
        match self {
            Channel::Stable => Some(SHELL_STABLE_MANIFEST),
            Channel::Nightly => Some(SHELL_NIGHTLY_MANIFEST),
            Channel::Off => None,
        }
    }

    /// The stored channel. Missing or unknown reads as Nightly, so a stale value never stops
    /// the checks silently.
    pub fn from_setting(value: &Value) -> Channel {
        CHANNELS
            .iter()
            .find(|r| Some(r.value) == value.as_str())
            .map_or(Channel::Nightly, |r| r.channel)
    }

    /// The shell's channel from its `updater.updateChannel`: `nightly` is Nightly, anything
    /// else (absent, `stable`, `insider`, unknown) is Stable, the classic updater's default.
    pub fn from_shell(value: Option<&str>) -> Channel {
        match value.map(|v| v.trim().to_ascii_lowercase()) {
            Some(v) if v == "nightly" => Channel::Nightly,
            _ => Channel::Stable,
        }
    }

    /// The channel the updater uses: Rune's own `own` standalone; in Classic mode the shell's
    /// channel, unless Rune's setting turned checks off.
    pub fn effective(own: Channel, shell: Option<Channel>) -> Channel {
        match shell {
            Some(_) if own == Channel::Off => Channel::Off,
            Some(shell) => shell,
            None => own,
        }
    }

    pub fn value(self) -> &'static str {
        self.row().value
    }
}

/// Which step failed, as the classic store names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Check,
    Download,
    Install,
}

/// Where the update flow is.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum Phase {
    /// Nothing checked since the app opened.
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available { version: String },
    /// A newer release without an update feed: the user installs it from its `page`.
    Manual { version: String, page: String },
    Downloading { version: String, percent: u8 },
    /// Downloaded, verified and unpacked; Install and restart switches to it.
    Ready { version: String },
    Failed { step: Step, message: String },
}

/// The updater's state in the app.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Updater {
    pub phase: Phase,
    /// When the last check finished, epoch ms.
    pub last_checked: Option<f64>,
    /// The check came from Help > Check for Updates, so its answer is a toast too.
    pub from_menu: bool,
    /// The version the last check found, for Try again after a failed download or install.
    pub found: Option<String>,
    /// The release page to open on the next poll, which has the window.
    pub open_page: Option<String>,
    /// What the update toasts show for which version (`updater_toast`).
    pub toasts: crate::updater_toast::ToastTrack,
}

/// The card's status dot (`StatusTone | 'primary'`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dot {
    Primary,
    Success,
    Danger,
}

/// What the card's one action does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Check,
    Download,
    /// Opens the release page of a version Troupe can't install itself.
    OpenPage,
    Install,
    /// Try again: the failed step again.
    Retry(Step),
    /// A disabled button with a spinner.
    Busy,
}

/// The card's button: its label, what it does, and whether it is the primary (filled) one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Button {
    pub label: &'static str,
    pub action: Action,
    pub primary: bool,
}

/// The version card in one phase: the dot and line under "Troupe vX", the button, and the
/// band of lines under the row (`danger` washes it red).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub dot: Option<Dot>,
    pub line: String,
    pub line_is_problem: bool,
    pub button: Option<Button>,
    pub band: Vec<String>,
    pub danger: bool,
    /// The download's percent, for the progress bar.
    pub progress: Option<u8>,
}

/// `ERROR_COPY`.
pub fn error_copy(step: Step) -> &'static str {
    match step {
        Step::Check => "Troupe could not check for updates. Check your connection, then try again.",
        Step::Download => "Troupe could not download the update. Check your connection, then try again.",
        Step::Install => "Troupe could not install the update. Try again, or download it from the release page.",
    }
}

/// `ERROR_STATUS`.
pub fn error_status(step: Step) -> &'static str {
    match step {
        Step::Check => "Could not check",
        Step::Download => "Download failed",
        Step::Install => "Install failed",
    }
}

const fn button(label: &'static str, action: Action, primary: bool) -> Option<Button> {
    Some(Button { label, action, primary })
}

/// The card for `updater` on `channel`; `checked` is the last check as the card words it
/// ("Dec 3, 10:42 PM"). `managed` is a classic app a package manager installed (the AUR): the
/// card names the new version and how to get it, and offers no download.
pub fn card(updater: &Updater, channel: Channel, checked: Option<&str>, managed: bool) -> Card {
    let rest = match checked {
        Some(at) => format!("Up to date · last checked {at}"),
        None => "Not checked yet".to_owned(),
    };
    let base = Card { dot: None, line: rest.clone(), line_is_problem: false, button: None, band: vec![], danger: false, progress: None };
    match &updater.phase {
        Phase::Failed { step, message } => Card {
            dot: Some(Dot::Danger),
            line: error_status(*step).to_owned(),
            line_is_problem: true,
            button: button("Try again", Action::Retry(*step), false),
            band: vec![error_copy(*step).to_owned(), message.clone()],
            danger: true,
            ..base
        },
        Phase::Checking => Card { button: button("Checking…", Action::Busy, false), ..base },
        Phase::Ready { version } => Card {
            dot: Some(Dot::Success),
            line: format!("Version {version} is downloaded."),
            button: button("Install and restart", Action::Install, true),
            band: vec!["Troupe restarts to install it, and running terminal sessions close.".to_owned()],
            ..base
        },
        Phase::Downloading { version, percent } => Card {
            line: format!("Version {version} · {percent}% complete"),
            button: button("Downloading…", Action::Busy, false),
            progress: Some(*percent),
            ..base
        },
        Phase::Available { version } | Phase::Manual { version, .. } if managed => Card {
            dot: Some(Dot::Primary),
            line: format!("Version {version} is available."),
            band: vec![AUR_UPDATE_HINT.to_owned(), AUR_UPDATE_COMMAND.to_owned()],
            ..base
        },
        Phase::Manual { version, .. } => Card {
            dot: Some(Dot::Primary),
            line: format!("Version {version} is available."),
            button: button("Open download page", Action::OpenPage, true),
            band: vec!["Automatic update is not available. Download and install it from the release page.".to_owned()],
            ..base
        },
        Phase::Available { version } => Card {
            dot: Some(Dot::Primary),
            line: format!("Version {version} is available."),
            button: button("Download", Action::Download, true),
            ..base
        },
        Phase::Idle | Phase::UpToDate if channel == Channel::Off => Card {
            line: "Update checks are off".to_owned(),
            band: vec!["Pick a release channel under Updates to check for a new version.".to_owned()],
            ..base
        },
        Phase::Idle | Phase::UpToDate => Card {
            dot: checked.map(|_| Dot::Success),
            button: button("Check for updates", Action::Check, false),
            ..base
        },
    }
}

/// The step's percent of `total` bytes, 0 to 100; 0 while the size is unknown.
pub fn percent(received: u64, total: u64) -> u8 {
    if total == 0 {
        return 0;
    }
    ((received.min(total) * 100) / total) as u8
}

/// What Help > Check for Updates says when its check ends on `channel`: the toast's title and
/// detail.
pub fn menu_answer(phase: &Phase, channel: Channel) -> Option<(&'static str, String)> {
    match phase {
        Phase::UpToDate => Some(("Troupe is up to date", format!("You have the newest {} build.", channel.row().label))),
        // A found update is answered by the update toast and its Download button
        // (`updater_toast`), not by a line that points to Settings.
        Phase::Available { .. } | Phase::Manual { .. } => None,
        Phase::Failed { step, .. } => Some((error_status(*step), error_copy(*step).to_owned())),
        _ => None,
    }
}

#[cfg(test)]
#[path = "updater_tests.rs"]
mod tests;
