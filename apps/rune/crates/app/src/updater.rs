//! The desktop updater in the app: the hooks `troupe-rune` sets (check, download, install), the
//! flow's steps on `State`, and the answers the desktop's worker posts back. The web client
//! sets no hooks, so it shows no Updates group (its server-channel row is separate).

use std::sync::OnceLock;

use model::updater::{self, Channel, Phase, Step};
use rune::Tx;
use serde_json::{Value, json};
use ui::overlay::ToastKind;

use crate::State;

/// What `troupe-rune` does for each step. `check` and `download` start work off the UI thread
/// and post the answer through `State::updater_report`.
#[derive(Clone, Copy)]
pub struct UpdaterHooks {
    /// This build's version, as the card shows it.
    pub version: fn() -> String,
    /// Reads the manifest at the URL and compares it with this build.
    pub check: fn(manifest: &'static str),
    /// Downloads, verifies and unpacks the version the last check found.
    pub download: fn(),
    /// Switches to the downloaded version: quits and starts it.
    pub install: fn(&mut State, &mut Tx),
    /// Drops a download from the channel the user just left, so it cannot be installed.
    pub abandon: fn(),
}

static HOOKS: OnceLock<UpdaterHooks> = OnceLock::new();

/// Sets the updater; call before the app runs.
pub fn set_updater(hooks: UpdaterHooks) {
    let _ = HOOKS.set(hooks);
}

/// The hooks, when this build updates itself.
pub fn hooks() -> Option<UpdaterHooks> {
    HOOKS.get().copied()
}

impl State {
    /// The stored channel (`rune.updateChannel`).
    pub fn update_channel(&self) -> Channel {
        Channel::from_setting(self.settings.get(updater::CHANNEL_KEY))
    }

    pub fn set_update_channel(&mut self, channel: Channel) {
        if !channel.selectable() || channel == self.update_channel() {
            return;
        }
        self.set_setting(updater::CHANNEL_KEY, json!(channel.value()));
        // A build found on the previous channel must not stay installable.
        if let Some(hooks) = hooks() {
            (hooks.abandon)();
        }
        self.updater.found = None;
        if !matches!(self.updater.phase, Phase::Idle) {
            self.updater.phase = Phase::Idle;
        }
        log::info!("[updater] channel changed to {}", channel.value());
        // Don't check stays a channel. Automatic checks off keeps the new channel for a manual check.
        if self.automatic_checks_on() {
            self.updater_check(false);
        }
    }

    /// The "Check for updates automatically" switch. A missing value is on, which is the default.
    /// The channel value `none` is a separate control and still skips every check.
    pub fn automatic_checks_on(&self) -> bool {
        self.settings.get("autoUpdateEnabled") != &Value::Bool(false)
    }

    /// Writes the switch. Turning it on checks now, the same as the classic app.
    pub fn set_automatic_checks(&mut self, on: bool) {
        if self.automatic_checks_on() == on {
            return;
        }
        log::info!(
            "[updater] automatic checks {}",
            if on { "on" } else { "off" }
        );
        self.set_setting("autoUpdateEnabled", json!(on));
        if on {
            self.updater_auto_check();
        }
    }

    /// A check the app starts on its own. The automatic-check switch skips it. Channel `none`
    /// still skips every check, including one the user starts. A press on Check for updates,
    /// and Help > Check for Updates, call [`Self::updater_check`].
    pub fn updater_auto_check(&mut self) {
        if !self.automatic_checks_on() {
            log::info!("[updater] automatic checks are off; skipped");
            return;
        }
        self.updater_check(false);
    }

    fn updater_busy(&self) -> bool {
        matches!(
            self.updater.phase,
            Phase::Checking | Phase::Downloading { .. }
        )
    }

    /// Check for updates (the card's button, Help > Check for Updates, the start). Off skips it.
    pub fn updater_check(&mut self, from_menu: bool) {
        let Some(manifest) = self.update_channel().manifest() else {
            log::info!("[updater] checks are off; skipped");
            if from_menu {
                self.toasts.push(
                    self.now,
                    ToastKind::Info,
                    "Update checks are off",
                    Some("Pick a release channel in Settings, About."),
                );
            }
            return;
        };
        let Some(hooks) = hooks() else {
            if from_menu {
                self.toast_later("Check for Updates");
            }
            return;
        };
        if self.updater_busy() || matches!(self.updater.phase, Phase::Ready { .. }) {
            return;
        }
        log::info!("[updater] check started");
        self.updater.phase = Phase::Checking;
        self.updater.from_menu = from_menu;
        (hooks.check)(manifest);
    }

    pub fn updater_download(&mut self) {
        let (Some(hooks), Phase::Available { version }) = (hooks(), &self.updater.phase) else {
            return;
        };
        self.updater.phase = Phase::Downloading {
            version: version.clone(),
            percent: 0,
        };
        (hooks.download)();
    }

    pub fn updater_install(&mut self, tx: &mut Tx) {
        if let (Some(hooks), Phase::Ready { .. }) = (hooks(), &self.updater.phase) {
            (hooks.install)(self, tx);
        }
    }

    /// Try again: the failed step again.
    pub fn updater_retry(&mut self, step: Step, tx: &mut Tx) {
        match step {
            Step::Check => {
                self.updater.phase = Phase::Idle;
                self.updater_check(false);
            }
            Step::Download | Step::Install => match self.updater.found.clone() {
                Some(version) if step == Step::Download => {
                    self.updater.phase = Phase::Available { version };
                    self.updater_download();
                }
                Some(version) => {
                    self.updater.phase = Phase::Ready { version };
                    self.updater_install(tx);
                }
                None => {
                    self.updater.phase = Phase::Idle;
                    self.updater_check(false);
                }
            },
        }
    }

    /// The worker's answer. A finished check stamps the time; Help > Check for Updates hears
    /// its answer in a toast, and a found update is always announced.
    pub fn updater_report(&mut self, phase: Phase) {
        let check_ended = matches!(self.updater.phase, Phase::Checking);
        if check_ended
            && matches!(
                phase,
                Phase::UpToDate
                    | Phase::Available { .. }
                    | Phase::Failed {
                        step: Step::Check,
                        ..
                    }
            )
        {
            self.updater.last_checked = Some(crate::ids::now_ms());
        }
        if let Phase::Available { version } | Phase::Ready { version } = &phase {
            self.updater.found = Some(version.clone());
        }
        if check_ended
            && (self.updater.from_menu || matches!(phase, Phase::Available { .. }))
            && let Some((title, detail)) = updater::menu_answer(&phase)
        {
            let kind = match phase {
                Phase::Failed { .. } => ToastKind::Error,
                _ => ToastKind::Info,
            };
            self.toasts.push(self.now, kind, title, Some(&detail));
        }
        if check_ended {
            self.updater.from_menu = false;
        }
        self.updater.phase = phase;
    }

    /// The download's progress; ignored once the download ended.
    pub fn updater_progress(&mut self, percent: u8) {
        if let Phase::Downloading { percent: p, .. } = &mut self.updater.phase {
            *p = percent;
        }
    }
}

#[cfg(test)]
#[path = "updater_tests.rs"]
mod tests;
