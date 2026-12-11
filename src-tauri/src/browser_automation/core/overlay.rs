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
//! A switch that races the opposite decision is checked again once it
//! lands, so a late "on" can never outlive an "off".

use std::collections::{HashMap, HashSet};

use serde_json::Value;

use super::events::label_prefix;
use super::{spawn, DesktopBrowserHost};
use crate::browser_automation::budgets;
use crate::browser_automation::budgets::Deadline;
use crate::browser_automation::engine::assets;

/// How many times one sync decides again after its "on" raced a release or
/// a setting change. Past the last, the tab is left off.
const OVERLAY_SYNC_ATTEMPTS: usize = 3;

/// Per-host overlay bookkeeping.
#[derive(Default)]
pub(super) struct OverlayState {
    /// Sessions whose agent is working in the browser right now.
    live: HashSet<String>,
    /// Browser calls in flight, per session: an idle release waits for 0.
    busy: HashMap<String, u32>,
    /// Bumped on every browser call of the session, for the idle release.
    activity: HashMap<String, u64>,
    /// Tabs whose overlay was switched on and confirmed, at the document
    /// epoch it was confirmed for.
    shown: HashMap<String, u64>,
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
    /// follows. The switches are decoration: they never hold the call's
    /// reply past its deadline (a tab they did not reach is switched at the
    /// next call or page load).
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
        let budget = deadline.clamp(budgets::OVERLAY_TOGGLE);
        if tokio::time::timeout(budget, self.sync_session(session_id, false))
            .await
            .is_err()
        {
            log::info!(
                "[browser-agent] overlay sync cut short by the call deadline session={}",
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

    /// A tab closed: forget what was shown on it.
    pub(super) fn overlay_tab_closed(&self, label: &str) {
        self.overlay.lock().shown.remove(label);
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
            state.shown.clear();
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
        // Every "on" is checked once it lands: if this session was released
        // or the setting changed meanwhile, it is undone and the decision is
        // taken again. Bounded: past the last attempt the tab is left off.
        for attempt in 0..OVERLAY_SYNC_ATTEMPTS {
            let (generation, released) = {
                let state = self.overlay.lock();
                (
                    state.generation,
                    state.releases.get(session_id).copied().unwrap_or_default(),
                )
            };
            let want = self.overlay_wanted(session_id).await;
            if attempt == 0 && !force {
                let state = self.overlay.lock();
                let shown = state.shown.get(label);
                // Already on for this document, or already off: nothing to send.
                if (want && shown == Some(&epoch)) || (!want && shown.is_none()) {
                    return;
                }
            }
            let found = self.switch(label, want).await;
            {
                let mut state = self.overlay.lock();
                let raced = want
                    && (state.generation != generation
                        || state.releases.get(session_id).copied().unwrap_or_default() != released
                        || !state.live.contains(session_id));
                if !raced {
                    if want && found > 0 {
                        state.shown.insert(label.to_string(), epoch);
                    } else {
                        state.shown.remove(label);
                    }
                    return;
                }
                state.shown.remove(label);
            }
            // A release of this session or a setting change landed while
            // this "on" was in flight: undo it, then decide again.
            self.switch(label, false).await;
            // A newer "on" may have recorded the tab meanwhile; this "off"
            // undid it, so the next sync must send it again.
            self.overlay.lock().shown.remove(label);
        }
    }

    fn live_epoch(&self, label: &str) -> Option<u64> {
        let registry = self.registry.lock();
        let record = registry.get(label)?;
        record.is_live().then_some(record.epoch)
    }

    /// Send one switch; returns how many overlays hang off the page after
    /// it (0 on failure). Best effort: a failed or slow switch is logged.
    async fn switch(&self, label: &str, on: bool) -> u64 {
        let action = if on { "on" } else { "off" };
        let sent = tokio::time::timeout(
            budgets::OVERLAY_TOGGLE,
            self.engine.evaluate(label, assets::overlay_active(on)),
        )
        .await;
        match sent {
            Ok(Ok(out)) => out.get("found").and_then(Value::as_u64).unwrap_or(0),
            Ok(Err(e)) => {
                log::warn!(
                    "[browser-agent] overlay {action} failed on tab {} ({:?})",
                    label_prefix(label),
                    e.kind
                );
                0
            }
            Err(_) => {
                log::warn!(
                    "[browser-agent] overlay {action} timed out on tab {}",
                    label_prefix(label)
                );
                0
            }
        }
    }
}

#[cfg(test)]
#[path = "overlay_tests.rs"]
mod tests;
