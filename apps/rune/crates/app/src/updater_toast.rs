//! The update toasts (React `UpdateAvailableToast.tsx`): "Update available" with Download and
//! Remind me tomorrow, the download's progress, and "Update ready to install" with Install and
//! restart. The desktop app only: the web client is updated with its server and sets no hooks.
//!
//! One poll step ([`State::updater_toast_sync`]) compares the updater's phase with what is on
//! screen, as React's effects do: a toast shows once per version, is replaced or taken down when
//! its state is gone, and the progress toast updates in place. "Remind me tomorrow" persists
//! through the desktop hook, so a restart keeps it. Logs name the step only.

use model::updater::{Phase, Step};
use model::updater_toast::{self as copy, LINGER, ToastTrack};
use ui::overlay::ToastKind;

use crate::State;
use crate::updater::hooks;

/// The install confirm's key (`confirmInstallAndRestart`'s native dialog).
pub const INSTALL_CONFIRM: &str = "updater-install-confirm";

impl State {
    /// Each poll: raise, update and take down the update toasts to match the updater's phase.
    /// True when a toast changed.
    pub(crate) fn updater_toast_sync(&mut self) -> bool {
        let Some(hooks) = hooks() else { return false };
        if !self.updater.toasts.reminder_loaded {
            self.updater.toasts.reminder_loaded = true;
            self.updater.toasts.reminded_at = (hooks.reminder)();
        }
        self.updater_toast_step(crate::ids::now_ms())
    }

    /// [`Self::updater_toast_sync`] at `now_ms`, with the reminder already read.
    pub(crate) fn updater_toast_step(&mut self, now_ms: f64) -> bool {
        let phase = self.updater.phase.clone();
        let managed = self.updates_managed();
        let channel = self.update_channel();
        let mut changed = false;

        // The available toast: once per version, unless a reminder holds it back. A found
        // update the user asked for in Help > Check for Updates is answered either way.
        if let Phase::Available { version } | Phase::Manual { version, .. } = &phase {
            let page = if let Phase::Manual { page, .. } = &phase { Some(page.clone()) } else { None };
            let manual = page.is_some();
            let track = &self.updater.toasts;
            let shown = track.shown_available_for.as_deref() == Some(version.as_str());
            let on_screen = track.available.as_ref().is_some_and(|(v, id)| v == version && self.toasts.contains(*id));
            let due = copy::reminder_due(track.reminded_at, now_ms);
            // A check the user asked for in the menu is answered even when this version's toast
            // came and went, or a reminder holds it back.
            if (!shown && due) || (track.asked && !on_screen) {
                let id = self.toasts.push(self.now, ToastKind::Success, copy::available_title(channel), Some(&copy::available_description(version, managed, manual)));
                self.toasts.lasts(id, LINGER, self.now);
                self.toasts.action(id, copy::available_action(managed, manual));
                self.toasts.cancel(id, copy::REMIND_LABEL);
                let track = &mut self.updater.toasts;
                track.available = Some((version.clone(), id));
                track.shown_available_for = Some(version.clone());
                track.page = page;
                log::info!("[updater] update toast shown");
                changed = true;
            } else if on_screen
                && self.updater.toasts.page != page
                && let Some((_, id)) = self.updater.toasts.available
            {
                // The same version, but a new check found another way to install it.
                self.toasts.update(id, copy::available_title(channel), Some(&copy::available_description(version, managed, manual)));
                self.toasts.action(id, copy::available_action(managed, manual));
                self.updater.toasts.page = page;
                changed = true;
            }
            self.updater.toasts.asked = false;
        }
        // Down once it no longer matches: a channel switch cleared the update, a re-check
        // replaced it, or the download took over. A check in flight keeps it.
        if let Some((version, id)) = self.updater.toasts.available.clone() {
            let keep = matches!(&phase, Phase::Available { version: v } | Phase::Manual { version: v, .. } if *v == version) || matches!(phase, Phase::Checking);
            if !keep {
                self.toasts.dismiss(id);
                self.updater.toasts.available = None;
                changed = true;
            }
        }
        // The state is gone (a channel switch, an up-to-date answer): the next update shows again.
        if matches!(phase, Phase::Idle | Phase::UpToDate) {
            self.updater.toasts.shown_available_for = None;
        }

        // The ready toast.
        if let Phase::Ready { version } = &phase
            && self.updater.toasts.shown_ready_for.as_deref() != Some(version.as_str())
        {
            let id = self.toasts.push(self.now, ToastKind::Success, "Update ready to install", Some(&copy::ready_description(version)));
            self.toasts.lasts(id, LINGER, self.now);
            self.toasts.action(id, copy::INSTALL_LABEL);
            let track = &mut self.updater.toasts;
            track.ready = Some((version.clone(), id));
            track.shown_ready_for = Some(version.clone());
            log::info!("[updater] ready toast shown");
            changed = true;
        }
        if let Some((version, id)) = self.updater.toasts.ready.clone()
            && !matches!(&phase, Phase::Ready { version: v } if *v == version)
        {
            self.toasts.dismiss(id);
            self.updater.toasts.ready = None;
            self.updater.toasts.shown_ready_for = None;
            changed = true;
        }

        changed | self.updater_progress_toast(&phase)
    }

    /// The progress toast: raised when the download starts, updated in place, gone when it ends.
    fn updater_progress_toast(&mut self, phase: &Phase) -> bool {
        match phase {
            Phase::Downloading { version, percent } => {
                let title = copy::progress_title(version);
                let words = copy::progress_description(*percent);
                match self.updater.toasts.progress.clone() {
                    Some((shown, id)) if shown == *version && self.toasts.contains(id) => {
                        self.toasts.update(id, title, Some(&words));
                    }
                    _ => {
                        let id = self.toasts.push(self.now, ToastKind::Loading, title, Some(&words));
                        self.toasts.stick(id);
                        self.updater.toasts.progress = Some((version.clone(), id));
                    }
                }
                true
            }
            _ => match self.updater.toasts.progress.take() {
                Some((_, id)) => {
                    self.toasts.dismiss(id);
                    true
                }
                None => false,
            },
        }
    }

    /// An update toast's action button: Download (or Use yay), or Install and restart.
    pub(crate) fn updater_toast_action(&mut self, id: u64) {
        let ToastTrack { available, ready, .. } = &self.updater.toasts;
        let (is_available, is_ready) = (available.as_ref().is_some_and(|(_, i)| *i == id), ready.as_ref().is_some_and(|(_, i)| *i == id));
        if is_available {
            self.toasts.dismiss(id);
            self.updater.toasts.available = None;
            if self.updates_managed() {
                self.toasts.push(self.now, ToastKind::Info, copy::YAY_TITLE, Some(copy::YAY_COMMAND));
                return;
            }
            // The toast's own page: a new check can be running.
            if let Some(page) = self.updater.toasts.page.take() {
                self.updater.open_page = Some(page);
                return;
            }
            log::info!("[updater] Download pressed on the update toast");
            self.updater.toasts.download_from_toast = true;
            self.updater_download();
        } else if is_ready {
            self.toasts.dismiss(id);
            self.updater.toasts.ready = None;
            self.updater_install_ask();
        }
    }

    /// The available toast's Remind me tomorrow: hold it back for a day and remember that.
    pub(crate) fn updater_toast_cancel(&mut self, id: u64) {
        if !self.updater.toasts.available.as_ref().is_some_and(|(_, i)| *i == id) {
            return;
        }
        self.toasts.dismiss(id);
        self.updater.toasts.available = None;
        let now_ms = crate::ids::now_ms();
        self.updater.toasts.reminded_at = Some(now_ms);
        if let Some(hooks) = hooks() {
            (hooks.set_reminder)(now_ms);
        }
        log::info!("[updater] reminder set for tomorrow");
    }

    /// Install and restart, after the confirm (`confirmInstallAndRestart`): terminals that run
    /// are named in it.
    pub(crate) fn updater_install_ask(&mut self) {
        let Phase::Ready { .. } = self.updater.phase else { return };
        self.updater.toasts.install_asking = true;
        self.overlays.open(INSTALL_CONFIRM);
    }

    /// The confirm's Install and restart: the next poll installs (it needs the window).
    pub(crate) fn updater_install_confirmed(&mut self) {
        self.updater.toasts.install_asking = false;
        self.updater.toasts.install_confirmed = true;
        self.close(INSTALL_CONFIRM);
    }

    /// The confirm's Not now.
    pub(crate) fn updater_install_declined(&mut self) {
        self.updater.toasts.install_asking = false;
        self.close(INSTALL_CONFIRM);
    }

    /// The confirmed install runs. `installAndRestart` returns without an error when the
    /// package is gone, and React says the update is no longer ready.
    pub(crate) fn updater_install_tick(&mut self, tx: &mut rune::Tx) {
        if let Some(page) = self.updater.open_page.take()
            && let Err(e) = tx.open_url(&page)
        {
            log::warn!("[updater] the release page did not open: {e}");
            self.toast_error("Could not open the download page", &e.to_string());
        }
        if !std::mem::take(&mut self.updater.toasts.install_confirmed) {
            return;
        }
        if matches!(self.updater.phase, Phase::Ready { .. }) {
            log::info!("[updater] install confirmed");
            self.updater_install(tx);
        } else {
            log::warn!("[updater] install confirmed but the update is no longer ready");
            self.toast_error(copy::INSTALL_FAILED, "The update is no longer ready to install.");
        }
    }

    /// A step failed: a download the toast started, or any install, says so in a toast too.
    pub(crate) fn updater_failed_toast(&mut self, step: Step, message: &str) {
        match step {
            Step::Download if std::mem::take(&mut self.updater.toasts.download_from_toast) => self.toast_error(copy::DOWNLOAD_FAILED, message),
            Step::Install => self.toast_error(copy::INSTALL_FAILED, message),
            _ => {}
        }
    }
}

/// The install confirm dialog: Install and restart, or Not now.
pub(crate) fn confirm(s: &State, t: &'static theme::Tokens, layer: &mut Vec<rune::El>) {
    if !s.updater.toasts.install_asking || !s.overlays.is_open(INSTALL_CONFIRM) {
        return;
    }
    let version = match &s.updater.phase {
        Phase::Ready { version } => version.clone(),
        _ => String::new(),
    };
    // `hasActiveTerminalSessions`: a terminal this client runs closes with the restart.
    let terminals = !s.session.terms.sessions.sessions.is_empty();
    ui::overlay::ConfirmDialog::new(INSTALL_CONFIRM, "Install the update?", copy::install_confirm(&version, terminals).trim_end_matches(" Continue?"))
        .confirm_label(copy::INSTALL_LABEL)
        .cancel_label("Not now")
        .open(true)
        .on_cancel(|s: &mut State| s.updater_install_declined())
        .on_confirm(|s: &mut State| s.updater_install_confirmed())
        .build(t, layer);
}

#[cfg(test)]
#[path = "updater_toast_tests.rs"]
mod tests;
