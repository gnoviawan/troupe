//! When an agent tab shows the "Iris" agent overlay (`agent_overlay.js`).
//!
//! The overlay script starts dormant on every document. The host switches
//! it on while the agent is working in the browser and off as soon as it
//! is not, so the effect never keeps running after the agent let go:
//!
//! - on: after every browser call of the session (which also covers a new
//!   document the call navigated to), and when an agent tab of a working
//!   session finishes loading a page the agent did not ask for;
//! - off: when the session's turn ends, when the user presses Stop, when
//!   the session has made no browser call for [`budgets::OVERLAY_IDLE`],
//!   and on every tab when the user turns the app's "Show the agent effect"
//!   setting off.
//!
//! Switches on one tab run one at a time. Each sync sends what is wanted
//! now and, once the switch lands, checks that nothing it decided on
//! changed meanwhile (the session's releases, the setting, whether the
//! session works); if something did, it decides again. So a late "on" never
//! outlives an "off", and a late "off" never hides a working session.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use tokio::sync::oneshot;

use serde_json::Value;

use super::events::label_prefix;
use super::{spawn, DesktopBrowserHost};
use crate::browser_automation::budgets;
use crate::browser_automation::budgets::Deadline;
use crate::browser_automation::engine::assets;

/// How many times one sync decides again after what it decided on changed
/// while its switch was in flight. Past the last, the tab is left off.
const OVERLAY_SYNC_ATTEMPTS: usize = 3;

/// What the host knows of a tab's overlay. A tab with no mark is known off
/// (every document starts dormant, and a confirmed "off" clears the mark).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TabMark {
    /// Switched on and confirmed for this document epoch.
    On(u64),
    /// A switch failed, timed out, or found no overlay listening yet: the
    /// next sync sends what is wanted whatever it is.
    Unknown,
}

/// What a sync decided on: if any of it changed while its switch was in
/// flight, the decision is taken again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DecisionKey {
    generation: u64,
    released: u64,
    live: bool,
}

/// Per-host overlay bookkeeping.
#[derive(Default)]
pub(super) struct OverlayState {
    /// Sessions whose agent is working in the browser right now.
    live: HashSet<String>,
    /// Browser calls in flight, per session: an idle release waits for 0.
    busy: HashMap<String, u32>,
    /// Bumped on every browser call of the session, for the idle release.
    activity: HashMap<String, u64>,
    /// What is known of each tab's overlay; no entry is known off.
    tabs: HashMap<String, TabMark>,
    /// One lock per tab: its switches run one at a time.
    locks: HashMap<String, Arc<tokio::sync::Mutex<()>>>,
    /// Bumped on every setting change: an "on" that saw a different value
    /// raced one and is checked again.
    generation: u64,
    /// Releases per session (turn end, Stop, idle): a call or an "on" that
    /// started before one of its own session's releases must not leave the
    /// overlay on. Another session's release does not count.
    releases: HashMap<String, u64>,
}

impl DesktopBrowserHost {
    /// A browser call of `session_id` starts. Returns the session's release
    /// count, which [`Self::overlay_call_finished`] takes back.
    pub(super) fn overlay_call_started(&self, session_id: &str) -> u64 {
        let mut state = self.overlay.lock();
        *state.busy.entry(session_id.to_string()).or_default() += 1;
        *state.activity.entry(session_id.to_string()).or_default() += 1;
        state.releases.get(session_id).copied().unwrap_or_default()
    }

    /// A browser call of `session_id` ended. Unless the user stopped the
    /// session, or its turn ended while the call ran (`released_at` is the
    /// release count the call started with), its tabs show the overlay, and
    /// an idle timer is armed that switches them off when no other call
    /// follows. The switches are decoration: the reply waits for them at most
    /// until the call's deadline, but they are never cut short, so a sync
    /// that has to undo a raced "on" always finishes.
    pub(super) async fn overlay_call_finished(
        &self,
        session_id: &str,
        released_at: u64,
        deadline: Deadline,
    ) {
        let seq = {
            let mut state = self.overlay.lock();
            if let Some(busy) = state.busy.get_mut(session_id) {
                *busy = busy.saturating_sub(1);
                if *busy == 0 {
                    state.busy.remove(session_id);
                }
            }
            let released = state.releases.get(session_id).copied().unwrap_or_default();
            if released != released_at
                || self.gate.is_stopped(session_id)
                || self.registry.lock().is_closing(session_id)
            {
                return;
            }
            state.live.insert(session_id.to_string());
            state.activity.get(session_id).copied().unwrap_or_default()
        };
        self.arm_idle_release(session_id, seq);
        let Some(me) = self.me.upgrade() else { return };
        let (done, synced) = oneshot::channel();
        let session = session_id.to_string();
        spawn(async move {
            me.sync_session(&session, false).await;
            let _ = done.send(());
        });
        let budget = deadline.clamp(budgets::OVERLAY_TOGGLE);
        if tokio::time::timeout(budget, synced).await.is_err() {
            log::info!(
                "[browser-agent] overlay sync outlived the call's reply session={}",
                crate::logging::redact_session_id(session_id)
            );
        }
    }

    /// The session's turn ended, the user stopped it, or it went idle: its
    /// tabs stop showing the overlay.
    pub(super) fn overlay_release(&self, session_id: &str, why: &'static str) {
        let was_live = {
            let mut state = self.overlay.lock();
            *state.releases.entry(session_id.to_string()).or_default() += 1;
            state.live.remove(session_id)
        };
        if was_live {
            log::info!(
                "[browser-agent] overlay off session={} reason={why}",
                crate::logging::redact_session_id(session_id)
            );
        }
        let Some(me) = self.me.upgrade() else { return };
        let session_id = session_id.to_string();
        spawn(async move { me.sync_session(&session_id, true).await });
    }

    /// The session is gone: forget it.
    pub(super) fn overlay_forget(&self, session_id: &str) {
        let mut state = self.overlay.lock();
        state.live.remove(session_id);
        state.busy.remove(session_id);
        // `activity` and `releases` stay: an idle timer or a call from before
        // the teardown must never match a reopened session with the same id.
        *state.releases.entry(session_id.to_string()).or_default() += 1;
    }

    /// A tab closed: forget what was known of it.
    pub(super) fn overlay_tab_closed(&self, label: &str) {
        let mut state = self.overlay.lock();
        state.tabs.remove(label);
        state.locks.remove(label);
    }

    /// An agent tab finished loading a page: a working session's overlay
    /// comes on there too, even for a page the agent did not ask for.
    pub(super) fn overlay_tab_loaded(&self, label: &str) {
        let session = {
            let registry = self.registry.lock();
            registry
                .get(label)
                .and_then(|r| r.session_id().map(str::to_string))
        };
        let Some(session) = session else { return };
        if !self.overlay.lock().live.contains(&session) {
            return;
        }
        let Some(me) = self.me.upgrade() else { return };
        let label = label.to_string();
        spawn(async move { me.sync_tab(&label, &session, true).await });
    }

    /// The app's browser settings changed: every agent tab follows the
    /// "Show the agent effect" switch now.
    pub(super) async fn overlay_policy_changed(&self) {
        let sessions: HashSet<String> = {
            let mut state = self.overlay.lock();
            state.generation += 1;
            state.live.clone()
        };
        let mut all = self.registry.lock().agent_sessions();
        all.extend(sessions);
        for session in all {
            self.sync_session(&session, true).await;
        }
    }

    fn arm_idle_release(&self, session_id: &str, seq: u64) {
        let Some(me) = self.me.upgrade() else { return };
        let session_id = session_id.to_string();
        spawn(async move {
            tokio::time::sleep(budgets::OVERLAY_IDLE).await;
            let idle = {
                let state = me.overlay.lock();
                state.live.contains(&session_id)
                    && !state.busy.contains_key(&session_id)
                    && state.activity.get(&session_id).copied().unwrap_or_default() == seq
            };
            if idle {
                me.overlay_release(&session_id, "idle");
            }
        });
    }

    /// Whether the session's tabs should show the overlay now.
    async fn overlay_wanted(&self, session_id: &str) -> bool {
        if !self.overlay.lock().live.contains(session_id) {
            return false;
        }
        self.overlay_enabled().await
    }

    /// The app's "Show the agent effect" switch. A policy that cannot be
    /// read shows it: it is how the user sees an agent is at work.
    async fn overlay_enabled(&self) -> bool {
        match self.policy.app().await {
            Ok(app) => app.show_agent_overlay,
            Err(error) => {
                log::warn!(
                    "[browser-agent] app policy read failed reason={}; showing the agent effect",
                    error.reason()
                );
                true
            }
        }
    }

    /// Bring every tab of the session in line. `force` re-sends a switch
    /// a tab already had for its current document.
    async fn sync_session(&self, session_id: &str, force: bool) {
        let tabs = self.registry.lock().owned(session_id);
        for label in tabs {
            self.sync_tab(&label, session_id, force).await;
        }
    }

    async fn sync_tab(&self, label: &str, session_id: &str, force: bool) {
        let Some(epoch) = self.live_epoch(label) else {
            return;
        };
        let lock = self
            .overlay
            .lock()
            .locks
            .entry(label.to_string())
            .or_default()
            .clone();
        let _one_at_a_time = lock.lock().await;
        for attempt in 0..OVERLAY_SYNC_ATTEMPTS {
            let key = self.decision_key(session_id);
            let want = self.overlay_wanted(session_id).await;
            if attempt == 0 && !force {
                let mark = self.overlay.lock().tabs.get(label).copied();
                // Known on for this document, or known off: nothing to send.
                if (want && mark == Some(TabMark::On(epoch))) || (!want && mark.is_none()) {
                    return;
                }
            }
            let found = self.switch(label, want).await;
            let mut state = self.overlay.lock();
            match (want, found) {
                (true, Some(n)) if n > 0 => {
                    state.tabs.insert(label.to_string(), TabMark::On(epoch));
                }
                (false, Some(_)) => {
                    state.tabs.remove(label);
                }
                _ => {
                    state.tabs.insert(label.to_string(), TabMark::Unknown);
                }
            }
            if Self::key_of(&state, session_id) == key {
                return;
            }
            // A release of this session, a setting change, or a call that
            // made the session work again landed while this switch was in
            // flight: decide again.
        }
        // Still changing after the last attempt: leave the tab off.
        let found = self.switch(label, false).await;
        let mut state = self.overlay.lock();
        if found.is_some() {
            state.tabs.remove(label);
        } else {
            state.tabs.insert(label.to_string(), TabMark::Unknown);
        }
    }

    fn decision_key(&self, session_id: &str) -> DecisionKey {
        Self::key_of(&self.overlay.lock(), session_id)
    }

    fn key_of(state: &OverlayState, session_id: &str) -> DecisionKey {
        DecisionKey {
            generation: state.generation,
            released: state.releases.get(session_id).copied().unwrap_or_default(),
            live: state.live.contains(session_id),
        }
    }

    fn live_epoch(&self, label: &str) -> Option<u64> {
        let registry = self.registry.lock();
        let record = registry.get(label)?;
        record.is_live().then_some(record.epoch)
    }

    /// Send one switch; returns how many overlays hang off the page after
    /// it, or `None` when it failed or timed out (logged).
    async fn switch(&self, label: &str, on: bool) -> Option<u64> {
        let action = if on { "on" } else { "off" };
        let sent = tokio::time::timeout(
            budgets::OVERLAY_TOGGLE,
            self.engine.evaluate(label, assets::overlay_active(on)),
        )
        .await;
        match sent {
            Ok(Ok(out)) => Some(out.get("found").and_then(Value::as_u64).unwrap_or(0)),
            Ok(Err(e)) => {
                log::warn!(
                    "[browser-agent] overlay {action} failed on tab {} ({:?})",
                    label_prefix(label),
                    e.kind
                );
                None
            }
            Err(_) => {
                log::warn!(
                    "[browser-agent] overlay {action} timed out on tab {}",
                    label_prefix(label)
                );
                None
            }
        }
    }
}

#[cfg(test)]
#[path = "overlay_tests.rs"]
mod tests;
