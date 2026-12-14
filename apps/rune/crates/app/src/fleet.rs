//! The computers one window is connected to. `State` shows one computer at a
//! time. Every other computer the window has shown stays here, parked, as a
//! whole `State` with its links, projects, chats and terminals. Showing it again
//! is a swap, not a reload.

use super::*;
use crate::settings_troupe_connect::TroupeConnectUi;

#[derive(Default)]
pub(crate) struct Fleet {
    /// Parked computers by host id. A whole `State` each, so the host-scoped
    /// fields outside `HostSession` (layout, settings, agents, MCP) stay with
    /// the computer they came from.
    pub(crate) parked: std::collections::BTreeMap<String, Box<State>>,
}

impl State {
    /// Trades the fields that belong to the window rather than to a computer:
    /// the saved computers, the offline chat cache, the Troupe Connect account,
    /// device keys and the updater. One fresh copy travels with whichever
    /// `State` runs, so a parked computer never writes back a stale one, and a
    /// sign-in started on one computer finishes on whichever is shown.
    pub(crate) fn trade_window(&mut self, other: &mut State) {
        std::mem::swap(&mut self.remote_hosts, &mut other.remote_hosts);
        std::mem::swap(&mut self.offline_chats, &mut other.offline_chats);
        std::mem::swap(&mut self.troupe_connect, &mut other.troupe_connect);
        keep_host_connect(&mut self.troupe_connect, &mut other.troupe_connect);
        std::mem::swap(&mut self.device_security, &mut other.device_security);
        std::mem::swap(&mut self.updater, &mut other.updater);
        std::mem::swap(&mut self.whats_new, &mut other.whats_new);
    }

    /// Shows `incoming` in this window and parks the computer shown until now
    /// under its host id. Native only: the web client still reloads the page to
    /// switch host.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn focus(&mut self, mut incoming: State) {
        self.trade_window(&mut incoming);
        incoming.fleet = std::mem::take(&mut self.fleet);
        let outgoing = std::mem::replace(self, incoming);
        // The account may have changed while this computer was parked.
        self.troupe_connect_sync_relay_auth();
        let id = outgoing.host_switcher.active_host_id.clone();
        // A new link to the host already shown replaces it rather than parking a
        // second link to the same computer.
        if !id.is_empty() && id != self.host_switcher.active_host_id {
            self.fleet.parked.insert(id, Box::new(outgoing));
        }
    }

    /// Shows the parked computer `host_id`, if there is one.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn focus_parked(&mut self, host_id: &str) -> bool {
        let Some(parked) = self.fleet.parked.remove(host_id) else {
            return false;
        };
        self.focus(*parked);
        true
    }

    /// Disconnects and forgets a parked computer.
    pub(crate) fn drop_parked(&mut self, host_id: &str) {
        if self.fleet.parked.remove(host_id).is_some() {
            log::info!("[fleet] dropped parked host {host_id}");
        }
    }

    /// Keeps every parked computer's links drained and reconnecting. Returns
    /// whether any of them changed and when one next needs a frame.
    pub(crate) fn tick_parked(&mut self, now: f64) -> (bool, Option<f64>) {
        if self.fleet.parked.is_empty() {
            return (false, None);
        }
        let mut parked = std::mem::take(&mut self.fleet.parked);
        let mut changed = false;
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

    /// The part of `poll` a computer that is not shown still needs: its links,
    /// their reconnects and the timers that retry or expire host calls.
    fn background_tick(&mut self, now: f64) -> (bool, Option<f64>) {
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
        let next = [next_connection, next_retry, next_wait, next_arm, next_lifecycle]
            .into_iter()
            .flatten()
            .reduce(f64::min);
        (changed, next)
    }
}

/// Swaps back the parts of `troupe_connect` that describe one computer rather
/// than the account, after `trade_window` swapped the whole value: its Remote
/// access status and link, its repositories, the forms that link it, and its
/// remote-writes setting with the reads in flight. A parked computer's reply to
/// its own `/connect/status` then lands on its own status.
fn keep_host_connect(a: &mut TroupeConnectUi, b: &mut TroupeConnectUi) {
    std::mem::swap(&mut a.model.host_status, &mut b.model.host_status);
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
}
