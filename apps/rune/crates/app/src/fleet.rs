//! The computers one window is connected to. `State` shows one computer at a
//! time. Every other computer the window has shown stays here, parked, as a
//! whole `State` with its links, projects, chats and terminals. Showing it again
//! is a swap, not a reload.

use model::log_ids::redact_session_id;
use model::remote_cache::LOCAL_HOST_ID;

use super::*;
use crate::settings_troupe_connect::TroupeConnectUi;
use crate::settings_troupe_connect_api::{ConnectControlAsk, ConnectControlReply};

/// Where this device keeps the background sync setting, and its two values.
const BACKGROUND_SYNC_KEY: &str = "troupe.rune.backgroundSync";
const FULL: &str = "full";
const LIGHT: &str = "light";

#[derive(Default)]
pub(crate) struct Fleet {
    /// Parked computers by host id. A whole `State` each, so the host-scoped
    /// fields outside `HostSession` (layout, settings, agents, MCP) stay with
    /// the computer they came from.
    pub(crate) parked: std::collections::BTreeMap<String, Box<State>>,
    /// The computers whose Projects section is folded, by host id.
    pub(crate) folded: std::collections::BTreeSet<String>,
    /// The offline computers whose section is open. An offline computer's
    /// section folds unless it is here.
    pub(crate) opened: std::collections::BTreeSet<String>,
    /// Light background sync: a computer connected in the background starts only
    /// its main link (projects, chats, statuses). Its terminal link starts when it is
    /// shown. Off (Full) by default.
    pub(crate) light_sync: bool,
    /// While Settings edits a computer it switched to: the computer shown before,
    /// shown again when Back or Escape closes Settings, and the one Settings switched to.
    pub(crate) settings_return: Option<(String, String)>,
    /// The computer shown before this one, or behind the Settings that opened this one. Cancel
    /// on an approval page goes back to it.
    pub(crate) shown_before: Option<String>,
    /// The saved chat the read-only dialog shows, copied when it opened, so the
    /// cache evicting it meanwhile does not take the dialog away.
    pub(crate) reading: Option<SavedChatRead>,
}

/// A saved chat open in the read-only dialog, and the computer it came from.
pub(crate) struct SavedChatRead {
    pub(crate) host_id: String,
    pub(crate) chat: model::remote_cache::OfflineCachedChat,
}

/// Whether a parked computer is out of reach, so the Projects list offers its
/// saved chats instead of its projects: its link gave up, or it is trying again
/// after Reconnect or retrying before its projects ever loaded. A first
/// connection, and a link that dropped by itself after loading, keep its rows.
pub(crate) fn parked_offline(parked: &State) -> bool {
    match parked.session.status {
        client::link::Status::Live => false,
        client::link::Status::Connecting => parked.host_switcher.offline_reconnecting,
        client::link::Status::Reconnecting { .. } => {
            !parked.session.projects.store.is_loaded || parked.host_switcher.offline_reconnecting
        }
        client::link::Status::Halted { .. } | client::link::Status::HostOffline | client::link::Status::Stopped => true,
    }
}

impl State {
    /// The shown computer's id in the Troupe Connect fleet, once the window knows it.
    pub(crate) fn shown_host_id(&self) -> Option<String> {
        let active = &self.host_switcher.active_host_id;
        self.session
            .remote_host
            .as_ref()
            .map(|h| h.id.clone())
            .or_else(|| (active != LOCAL_HOST_ID).then(|| active.clone()))
            .or_else(|| self.troupe_connect.model.host_status.as_ref().map(|h| h.host_id.clone()))
            .or_else(|| self.this_desktop_host_id())
    }

    /// The shown computer's name in the composer: the rail's for a saved computer, else the
    /// one its Remote access status gave.
    pub(crate) fn shown_computer_label(&self) -> String {
        // The web client opens another computer in place: `active_host_id` still names the last one.
        let id = match &self.session.remote_host {
            Some(host) if !self.host_switcher.is_local_supervised => &host.id,
            _ => &self.host_switcher.active_host_id,
        };
        match &self.troupe_connect.model.host_status {
            Some(status) if id == LOCAL_HOST_ID => status.display_name.clone(),
            _ => crate::rail_hosts_view::computer_label(self, id),
        }
    }

    /// Trades the fields that belong to the window rather than to a computer:
    /// the saved computers, the offline chat cache, the Troupe Connect account,
    /// device keys, the updater and the system's notification permission. One
    /// fresh copy travels with whichever `State` runs, so a parked computer
    /// never writes back a stale one, and a sign-in started on one computer
    /// finishes on whichever is shown.
    pub(crate) fn trade_window(&mut self, other: &mut State) {
        std::mem::swap(&mut self.remote_hosts, &mut other.remote_hosts);
        std::mem::swap(&mut self.offline_chats, &mut other.offline_chats);
        std::mem::swap(&mut self.troupe_connect, &mut other.troupe_connect);
        keep_host_connect(&mut self.troupe_connect, &mut other.troupe_connect);
        std::mem::swap(&mut self.device_security, &mut other.device_security);
        std::mem::swap(&mut self.updater, &mut other.updater);
        std::mem::swap(&mut self.whats_new, &mut other.whats_new);
        self.notify.trade_permission(&mut other.notify);
    }

    /// Drops the copies of the window's saved hosts and offline chat cache that
    /// `State::default` loaded from disk. A parked state is lent the window's
    /// own whenever it runs, so its copies are never read, and with many saved
    /// computers they would each hold the whole offline cache.
    #[cfg(not(target_arch = "wasm32"))]
    fn shed_window_copies(&mut self) {
        self.remote_hosts = Default::default();
        self.offline_chats = Default::default();
    }

    /// Shows `incoming` in this window and parks the computer shown until now
    /// under its host id. Native only: the web client still reloads the page to
    /// switch host.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn focus(&mut self, mut incoming: State) {
        self.trade_window(&mut incoming);
        incoming.fleet = std::mem::take(&mut self.fleet);
        incoming.share_look(self);
        let outgoing = std::mem::replace(self, incoming);
        // The account may have changed while this computer was parked. Its composer offers the
        // account's repositories of now, and drops a launch target the account no longer has.
        let connect = &mut self.troupe_connect;
        connect.model.merge_github_repos(connect.remote_connect_repos.clone(), &connect.local_host_repos);
        let model = &mut connect.model;
        model.composer_target_host_id.take_if(|id| !model.fleet_hosts.iter().any(|h| h.host_id == *id));
        model.composer_target_repo.take_if(|repo| !model.github_repos.iter().any(|r| r.full_name == repo.full_name));
        self.troupe_connect_sync_relay_auth();
        // So may the native "hide content" preference, which is kept once for the window.
        if !self.push.env.is_web {
            self.push_load_native_prefs();
        }
        let id = outgoing.host_switcher.active_host_id.clone();
        // A new link to the host already shown replaces it rather than parking a
        // second link to the same computer.
        if !id.is_empty() && id != self.host_switcher.active_host_id {
            let mut outgoing = outgoing;
            outgoing.shed_window_copies();
            self.fleet.shown_before = Some(id.clone());
            self.fleet.parked.insert(id, Box::new(outgoing));
        }
    }

    /// Shows the parked computer `host_id`, if there is one. One connected under Light
    /// sync starts its terminal link now.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn focus_parked(&mut self, host_id: &str) -> bool {
        let Some(parked) = self.fleet.parked.remove(host_id) else {
            return false;
        };
        self.focus(*parked);
        if self.session.terms.host.is_none() {
            self.connect_terminals();
        }
        true
    }

    /// Starts the terminal link of the computer shown, which has none.
    #[cfg(not(target_arch = "wasm32"))]
    fn connect_terminals(&mut self) {
        let host_id = self.host_switcher.active_host_id.clone();
        let (Some(wake), Some(mut config)) = (self.waker.clone(), self.config_for_host(&host_id)) else {
            log::warn!("[fleet] no terminal link for {host_id}: no waker or route");
            return;
        };
        // Its `/ws` link has started already: go where that link is, or wait until it is there.
        if !self.session.server.is_empty() {
            config.base_url = self.session.server.clone();
        }
        let awaits_route = self.session.status != client::link::Status::Live
            && self.session.host.as_ref().is_some_and(crate::Host::follows_route);
        log::info!("[fleet] connect terminals of {host_id}");
        self.session.terms.host = Some(crate::term_host::TermHost::connect(config, wake, awaits_route));
    }

    /// Reads the background sync setting this device saved. Desktop only, as the setting is.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn load_background_sync(&mut self) {
        self.fleet.light_sync = self.push.store.get_item(BACKGROUND_SYNC_KEY).as_deref() == Some(LIGHT);
    }

    /// Sets background sync to Light or Full and saves it on this device. Full starts
    /// the terminal links the parked computers connected under Light left out. Light
    /// leaves the links already open, so no open terminal is cut off; it applies to the
    /// computers connected from then on.
    pub(crate) fn set_background_sync(&mut self, light: bool) {
        if self.fleet.light_sync == light {
            return;
        }
        log::info!("[fleet] background sync {}", if light { "light" } else { "full" });
        self.fleet.light_sync = light;
        if let Err(err) = self.push.store.set_item(BACKGROUND_SYNC_KEY, if light { LIGHT } else { FULL }) {
            log::warn!("[fleet] could not save background sync: {err}");
        }
        #[cfg(not(target_arch = "wasm32"))]
        if !light {
            let ids: Vec<String> = self
                .fleet
                .parked
                .iter()
                .filter(|(_, p)| p.session.terms.host.is_none())
                .map(|(id, _)| id.clone())
                .collect();
            for id in ids {
                let Some(mut parked) = self.fleet.parked.remove(&id) else { continue };
                self.trade_window(&mut parked);
                parked.connect_terminals();
                self.trade_window(&mut parked);
                self.fleet.parked.insert(id, parked);
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn start_saved_hosts(&mut self, local_host_id: Option<String>) {
        self.troupe_connect.orig_local_host_id = local_host_id;
        self.load_background_sync();
        self.connect_saved_hosts();
    }

    /// Connects every saved computer that is not archived, shown or parked yet,
    /// parked, so its projects and chats load without it being shown.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn connect_saved_hosts(&mut self) {
        // A desktop's saved hosts can hold its own record, saved when it signed in
        // to itself. It is This computer, not a second one.
        let this = self.this_desktop_host_id();
        for host in self.remote_hosts.hosts().into_iter().filter(|host| !host.archived) {
            if Some(&host.id) == this.as_ref() {
                log::info!("[fleet] skipping this computer's saved remote entry at startup");
                continue;
            }
            self.connect_parked(&host.id);
        }
    }

    /// Opens links to `host_id` in a new parked state.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn connect_parked(&mut self, host_id: &str) {
        if host_id.is_empty()
            || host_id == self.host_switcher.active_host_id
            || self.fleet.parked.contains_key(host_id)
        {
            return;
        }
        let Some(wake) = self.waker.clone() else { return };
        let Some(config) = self.config_for_host(host_id) else { return };
        log::info!("[fleet] connect parked host {host_id}");
        let mut fresh = State::default();
        fresh.host_switcher.is_desktop = self.host_switcher.is_desktop;
        fresh.host_switcher.active_host_id = host_id.to_owned();
        fresh.host_switcher.is_local_supervised = host_id == LOCAL_HOST_ID
            && config.host_local.is_some();
        fresh.host_switcher.device_auth = config.device.clone();
        fresh.session.server = config.base_url.clone();
        fresh.session.device_id = config.device_id.clone();
        // The window's storage, and the native notification preference `push_start` reads
        // from it for the shown host.
        fresh.push.store = self.push.store.clone();
        fresh.share_look(self);
        fresh.push_load_native_prefs();
        // The window fields are lent while the links start: the route race reads the
        // saved hosts.
        self.trade_window(&mut fresh);
        crate::setup_host(&mut fresh, wake, config, Some(host_id), !self.fleet.light_sync);
        self.trade_window(&mut fresh);
        fresh.shed_window_copies();
        self.fleet.parked.insert(host_id.to_owned(), Box::new(fresh));
    }

    /// Whether `host_id` is a parked computer that is out of reach.
    pub(crate) fn computer_offline(&self, host_id: &str) -> bool {
        self.fleet.parked.get(host_id).is_some_and(|parked| parked_offline(parked))
    }

    /// Whether a computer's section in the Projects list is folded. An offline
    /// computer's folds until it is opened.
    pub(crate) fn computer_folded(&self, host_id: &str) -> bool {
        if self.computer_offline(host_id) {
            !self.fleet.opened.contains(host_id)
        } else {
            self.fleet.folded.contains(host_id)
        }
    }

    /// Folds or unfolds a computer's section in the Projects list.
    pub(crate) fn toggle_computer_fold(&mut self, host_id: &str) {
        let set = if self.computer_offline(host_id) { &mut self.fleet.opened } else { &mut self.fleet.folded };
        if !set.remove(host_id) {
            set.insert(host_id.to_owned());
        }
    }

    /// Opens the saved chat `chat_id` of the offline computer `host_id`, read only.
    pub(crate) fn read_saved_chat(&mut self, host_id: &str, chat_id: &str) {
        let Some(chat) = self.offline_chats.get_chat(host_id, chat_id) else {
            log::warn!("[fleet] saved chat {chat_id} of {host_id} is no longer cached", chat_id = redact_session_id(&chat_id));
            return;
        };
        log::info!("[fleet] read saved chat {chat_id} of {host_id}", chat_id = redact_session_id(&chat_id));
        self.offline_chats.touch(host_id, chat_id);
        crate::remote_hosts::touch_offline_chat(host_id, chat_id);
        self.fleet.reading = Some(SavedChatRead { host_id: host_id.to_owned(), chat });
        self.overlays.open(crate::saved_chat_view::KEY);
    }

    /// Closes the saved chat dialog.
    pub(crate) fn close_saved_chat(&mut self) {
        if let Some(read) = self.fleet.reading.take() {
            log::info!("[fleet] closed saved chat {} of {}", redact_session_id(&read.chat.chat_id), read.host_id);
        }
        self.overlays.close(crate::saved_chat_view::KEY);
    }

    /// Retries the link of the parked computer `host_id`. It reconnects as the
    /// shown computer would, with the window's saved hosts lent for the route race.
    /// With no route left to try, it says so and leaves Reconnect pressable.
    pub(crate) fn reconnect_parked(&mut self, host_id: &str) {
        if !self.fleet.parked.contains_key(host_id) {
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.config_for_host(host_id).is_none() {
            let label = crate::rail_hosts_view::computer_label(self, host_id);
            log::warn!("[fleet] no route to reconnect {host_id}");
            self.toasts.push(
                self.now,
                ui::overlay::ToastKind::Error,
                format!("Could not reconnect to {label}: none of its saved routes is current"),
                None,
            );
            return;
        }
        let Some(mut parked) = self.fleet.parked.remove(host_id) else { return };
        log::info!("[fleet] reconnect parked host {host_id}");
        self.trade_window(&mut parked);
        parked.reconnect_host(host_id);
        self.trade_window(&mut parked);
        self.fleet.parked.insert(host_id.to_owned(), parked);
    }

    /// Shows the computer `host_id` and opens `project_id` on it: a press on a
    /// parked computer's project in the Projects list.
    pub(crate) fn show_project_on(&mut self, host_id: &str, project_id: &str) {
        self.switch_host(host_id);
        if self.host_switcher.active_host_id == host_id {
            self.select_project(project_id);
        }
    }

    /// Edits the computer `host_id` in Settings. Settings covers the window, so the
    /// computer is shown behind it, with Settings open on the same page. Back or Escape
    /// shows again the computer that was shown before (`settings_back_to`).
    pub(crate) fn settings_edit_computer(&mut self, host_id: &str) {
        if host_id == self.host_switcher.active_host_id || !self.fleet.parked.contains_key(host_id) {
            return;
        }
        let open = self.overlays.is_open(crate::settings_view::APP);
        let page = self.settings_ui.page.filter(|_| open);
        let back = match self.fleet.settings_return.take().filter(|_| open) {
            Some((back, _)) => back,
            None => self.host_switcher.active_host_id.clone(),
        };
        log::info!("[fleet] settings edit {host_id}");
        if open {
            self.close_settings();
        }
        self.switch_host(host_id);
        if self.host_switcher.active_host_id != host_id {
            log::warn!("[fleet] settings could not show {host_id}");
            return;
        }
        self.open_settings_here(page);
        if back != host_id {
            self.fleet.settings_return = Some((back, host_id.to_owned()));
        }
    }

    /// The computer Back or Escape on Settings shows again: the one shown before Settings
    /// switched, unless something else has shown another computer since. Any other close,
    /// such as a launch from Settings onto the computer edited, stays on that computer.
    pub(crate) fn settings_back_to(&self) -> Option<String> {
        let (back, edited) = self.fleet.settings_return.as_ref()?;
        (self.host_switcher.active_host_id == *edited).then(|| back.clone())
    }

    /// Shows the computer `host_id` and opens its chat `chat_id`: a press on another
    /// computer's chat in the command palette.
    /// Preferences covers the whole window, so it closes on the computer left, where it
    /// would cover that computer's chats when shown again, and on the one shown.
    pub(crate) fn open_chat_on(&mut self, host_id: &str, chat_id: &str) {
        self.close_preferences();
        self.switch_host(host_id);
        if self.host_switcher.active_host_id == host_id {
            self.close_preferences();
            self.open_chat(chat_id);
        }
    }

    fn close_preferences(&mut self) {
        if self.overlays.is_open(crate::settings_view::APP) {
            self.close_settings();
        }
    }

    /// Shows the computer `host_id` on the next tick, in its own `State`, as its row in the
    /// Projects list does. Not at once: a Send that waited for a read asks for it too, and what
    /// resumed that Send still writes to the computer it leaves. False in a browser, which has one
    /// `State`, and for the computer shown now without a live link, which connects again in place.
    pub(crate) fn open_computer(&mut self, host_id: &str) -> bool {
        let Some(wake) = self.waker.clone() else { return false };
        let lost = host_id == self.host_switcher.active_host_id && self.session.status != client::link::Status::Live;
        if !self.host_switcher.is_desktop || lost {
            return false;
        }
        self.troupe_connect.show_next = Some(host_id.to_owned());
        wake();
        true
    }

    /// Shows the computer `open_computer` asked for, with Settings closed as in `open_chat_on`.
    /// One not connected yet connects. A link that gave up, or that started before the computer
    /// allowed this device, connects again.
    fn show_opened(&mut self, now: f64) -> bool {
        // The last saves are on their way over the shown computer's link, which a switch replaces.
        if matches!(self.quit, crate::quit::Quit::Leaving { .. }) {
            return false;
        }
        let Some(host_id) = self.troupe_connect.show_next.take() else { return false };
        let keys = &self.troupe_connect.remote_device_auth;
        let granted = keys.as_ref().is_some_and(|keys| keys.has_connect_grant(&host_id));
        let again = self.fleet.parked.get(&host_id).is_some_and(|parked| {
            parked_offline(parked) || (granted && parked.session.status != client::link::Status::Live)
        });
        #[cfg(not(target_arch = "wasm32"))]
        self.connect_parked(&host_id);
        let behind_settings = self.settings_back_to().filter(|id| *id != host_id);
        self.close_preferences();
        self.switch_host(&host_id);
        self.close_preferences();
        if behind_settings.is_some() {
            self.fleet.shown_before = behind_settings;
        }
        self.route = Route::Workspace;
        self.now = now;
        if again {
            // The answer to the last attempt, such as "not approved", is not this one's.
            self.device_trust.gate = Default::default();
            self.first_run_leave_token_gate();
            self.reconnect_host(&host_id);
            // The first sign-in there is not a computer that was lost: no offline page.
            self.host_switcher.offline_reconnecting &= !granted;
        }
        // This poll drained the link of the computer left, not of the one shown now.
        if let Some(wake) = &self.waker {
            wake();
        }
        true
    }

    /// Leaves the shown computer after Cancel on its approval page: for the computer whose Send
    /// asked for it, which gets the prompt back, else for the one shown before it, else for this
    /// computer. A browser stays.
    pub(crate) fn leave_unapproved(&mut self) {
        let here = self.host_switcher.active_host_id.clone();
        if !self.host_switcher.is_desktop || here == model::remote_cache::LOCAL_HOST_ID {
            return;
        }
        if self.troupe_connect.show_next.as_ref() == Some(&here) {
            self.troupe_connect.show_next = None;
        }
        let sent = self.troupe_connect.cross_host_intent.as_ref().filter(|intent| intent.target_host_id == here);
        let is_sent = sent.is_some();
        let from = sent.and_then(|intent| intent.source.as_ref()).map(|source| source.computer.clone());
        let from = from.or_else(|| self.fleet.shown_before.clone());
        let from = from.filter(|id| self.fleet.parked.contains_key(id));
        self.switch_host(from.as_deref().unwrap_or(model::remote_cache::LOCAL_HOST_ID));
        // Cancel on the computer shown now must not come back to the one just cancelled.
        self.fleet.shown_before = None;
        if is_sent {
            self.troupe_connect_abort_switch("its approval was cancelled");
        }
    }

    /// Disconnects and forgets a parked computer. A Send that still waits there goes back to the
    /// composer it left.
    pub(crate) fn drop_parked(&mut self, host_id: &str) {
        if let Some(mut dropped) = self.fleet.parked.remove(host_id) {
            log::info!("[fleet] dropped parked host {host_id}");
            if let Some((_, intent)) = dropped.troupe_connect_take_intent_launch() {
                self.troupe_connect_return_send(&intent);
            }
        }
        self.fleet.opened.remove(host_id);
        if self.fleet.reading.as_ref().is_some_and(|read| read.host_id == host_id) {
            self.close_saved_chat();
        }
    }

    /// Shows the computer asked for since the last tick, then keeps every parked
    /// computer's links drained and reconnecting. Returns whether any of them
    /// changed and when one next needs a frame.
    pub(crate) fn tick_parked(&mut self, now: f64) -> (bool, Option<f64>) {
        let opened = self.show_opened(now);
        if self.fleet.parked.is_empty() {
            return (opened, None);
        }
        let mut changed = opened | self.drop_parked_self();
        let mut parked = std::mem::take(&mut self.fleet.parked);
        let mut next: Option<f64> = None;
        for state in parked.values_mut() {
            self.trade_window(state);
            state.troupe_connect_sync_relay_auth();
            let (moved, due) = state.background_tick(now);
            self.trade_window(state);
            changed |= moved;
            next = match (next, due) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            };
        }
        self.fleet.parked = parked;
        (changed, next)
    }

    /// Drops a parked copy of this desktop computer. Its own saved record can be
    /// connected at startup, before the local host has said which id is its own.
    fn drop_parked_self(&mut self) -> bool {
        let Some(id) = self.this_desktop_host_id() else { return false };
        if id == self.host_switcher.active_host_id || !self.fleet.parked.contains_key(&id) {
            return false;
        }
        log::info!("[fleet] {id} is this computer");
        self.drop_parked(&id);
        true
    }

    /// Handles a Connect reply on the computer it is for. The Connect inbox travels with the
    /// window, so a repository token that a parked computer's launch asked for arrives here.
    pub(crate) fn route_connect_reply(&mut self, (ask, result): ConnectControlReply) {
        let asker = match &ask {
            ConnectControlAsk::MintRepoToken { prep } => {
                let waits = |s: &State| s.troupe_connect.pending_repo_prep.as_ref().is_some_and(|p| p.id == *prep);
                self.fleet.parked.iter().find(|(_, parked)| waits(parked)).map(|(id, _)| id.clone())
            }
            _ => None,
        };
        let Some((id, mut parked)) = asker.and_then(|id| self.fleet.parked.remove_entry(&id)) else {
            self.troupe_connect_control_replied(ask, result);
            return;
        };
        self.trade_window(&mut parked);
        // The reply before this one can be a new sign-in.
        parked.troupe_connect_sync_relay_auth();
        parked.troupe_connect_control_replied(ask, result);
        self.trade_window(&mut parked);
        self.fleet.parked.insert(id, parked);
    }

    /// The part of `poll` a computer that is not shown still needs: its links,
    /// their reconnects and the timers that retry or expire host calls.
    pub(crate) fn background_tick(&mut self, now: f64) -> (bool, Option<f64>) {
        self.now = now;
        let mut changed = self.pump(now);
        // The turn ends this pump deferred, as `poll`'s `chat_tick` runs them.
        changed |= self.flush_chat();
        changed |= self.pump_terminals(now);
        let (connection, next_connection) = self.connection_tick();
        let (retried, next_retry) = self.fire_retries(now);
        let (waited, next_wait) = self.fire_readvertise_waits(now);
        let (gave_up, next_arm) = self.expire_pending_arms(now);
        let (lifecycle, next_lifecycle) = self.lifecycle_tick(now);
        changed |= connection | retried | waited | gave_up | lifecycle;
        let next_prefs = self.sidebar_prefs_tick(now);
        let next_prefs_save = self.prefs_save_tick(now);
        let next = [next_connection, next_retry, next_wait, next_arm, next_lifecycle, next_prefs, next_prefs_save]
            .into_iter()
            .flatten()
            .reduce(f64::min);
        (changed, next)
    }
}

/// Swaps back the parts of `troupe_connect` that describe one computer rather
/// than the account, after `trade_window` swapped the whole value: its Remote
/// access status and link, its repositories, the forms that link it, and its
/// remote-writes setting with the reads in flight, the launch target its composer
/// picked, and the bookkeeping of a repository launch it runs. A parked computer's
/// reply to its own `/connect/status` then lands on its own status, and its launch
/// waits with it.
/// A cross-computer launch intent is not here: it goes to the computer it names,
/// so it follows the window.
fn keep_host_connect(a: &mut TroupeConnectUi, b: &mut TroupeConnectUi) {
    std::mem::swap(&mut a.model.host_status, &mut b.model.host_status);
    std::mem::swap(&mut a.model.github_repos, &mut b.model.github_repos);
    std::mem::swap(&mut a.model.composer_target_host_id, &mut b.model.composer_target_host_id);
    std::mem::swap(&mut a.model.composer_target_repo, &mut b.model.composer_target_repo);
    std::mem::swap(&mut a.model.linking_host, &mut b.model.linking_host);
    std::mem::swap(&mut a.local_host_repos, &mut b.local_host_repos);
    std::mem::swap(&mut a.workspace_edit, &mut b.workspace_edit);
    std::mem::swap(&mut a.name_edit, &mut b.name_edit);
    std::mem::swap(&mut a.token_edit, &mut b.token_edit);
    std::mem::swap(&mut a.notice_host_writes, &mut b.notice_host_writes);
    std::mem::swap(&mut a.full_control_saving, &mut b.full_control_saving);
    std::mem::swap(&mut a.full_control_error, &mut b.full_control_error);
    std::mem::swap(&mut a.host_writes_reads, &mut b.host_writes_reads);
    std::mem::swap(&mut a.stale_host_writes_reads, &mut b.stale_host_writes_reads);
    std::mem::swap(&mut a.pending_repo_prep, &mut b.pending_repo_prep);
    std::mem::swap(&mut a.waiting_workspace_launch, &mut b.waiting_workspace_launch);
    std::mem::swap(&mut a.launch_source_project_id, &mut b.launch_source_project_id);
    std::mem::swap(&mut a.intent_launch, &mut b.intent_launch);
    std::mem::swap(&mut a.intent_launch_repo_pending, &mut b.intent_launch_repo_pending);
    std::mem::swap(&mut a.recovery_toasts, &mut b.recovery_toasts);
}
