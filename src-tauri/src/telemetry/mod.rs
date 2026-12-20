//! Host telemetry: every byte Troupe sends about itself leaves through this
//! module, typed by [`catalog`] and allowed by [`policy::allowed`].
//!
//! [`start`] runs once per process (the Tauri app or `troupe-server`). It
//! loads `<state>/telemetry/state.json` and returns the handle whose
//! [`Telemetry::run`] the caller spawns. The sender never runs on the
//! startup path, and it waits for the login-shell environment before its
//! first send, so `DO_NOT_TRACK` set in a shell profile wins even when the
//! app starts from the Dock.

pub mod catalog;
pub mod policy;
pub mod scrub;
pub mod sender;
pub mod spool;
pub mod state;

#[cfg(test)]
mod catalog_tests;
#[cfg(test)]
mod policy_tests;
#[cfg(test)]
mod scrub_tests;
#[cfg(test)]
mod spool_tests;
#[cfg(test)]
mod state_tests;

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use chrono::{DateTime, Utc};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tokio::sync::Notify;

use catalog::{DailyPing, Surface, TelemetryEvent, Tier};
use policy::{DisabledBy, EnvSwitches};
use sender::{Backoff, Limiter, Queued, SendOutcome, Transport};
use state::{Choice, TelemetryState};

/// Variables also read from the login shell, for a desktop app started
/// outside a terminal.
const LOGIN_SHELL_VARS: &[&str] = &["DO_NOT_TRACK", "TROUPE_TELEMETRY"];

static INSTALLED: OnceLock<Arc<Telemetry>> = OnceLock::new();

pub struct Telemetry {
    dir: PathBuf,
    surface: Surface,
    config_enabled: Option<bool>,
    state: Mutex<TelemetryState>,
    env: Mutex<EnvSwitches>,
    pending: Mutex<Pending>,
    wake: Notify,
}

#[derive(Default)]
struct Pending {
    queue: Vec<Queued>,
    limiter: Limiter,
    ping_queued_for: Option<i64>,
}

/// What the consent API reports.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct TelemetryView {
    pub anonymous: bool,
    pub usage: Choice,
    pub errors: Choice,
    pub noticed_at_ms: Option<i64>,
    /// Set when an off switch overrides every choice.
    pub disabled_by: Option<DisabledBy>,
}

/// A consent change. Absent fields stay as they are.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ConsentChange {
    #[serde(default)]
    pub anonymous: Option<bool>,
    #[serde(default)]
    pub usage: Option<Choice>,
    #[serde(default)]
    pub errors: Option<Choice>,
    /// `true` records that the one-time notice was shown.
    #[serde(default)]
    pub noticed: Option<bool>,
}

/// Start telemetry for this process, once. `state_dir` is the host state
/// dir; `config_enabled` is `server-config.json`'s `telemetry.enabled`. A
/// second call returns the first handle.
pub fn start(state_dir: &Path, surface: Surface, config_enabled: Option<bool>) -> Arc<Telemetry> {
    INSTALLED
        .get_or_init(|| {
            Arc::new(Telemetry::open(
                state_dir.join("telemetry"),
                surface,
                config_enabled,
            ))
        })
        .clone()
}

pub fn installed() -> Option<Arc<Telemetry>> {
    INSTALLED.get().cloned()
}

/// Record an event through the installed handle, if any.
pub fn record(event: TelemetryEvent) {
    if let Some(telemetry) = installed() {
        telemetry.record(event);
    }
}

fn utc_day(now: DateTime<Utc>) -> i64 {
    now.timestamp().div_euclid(86_400)
}

fn process_var(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .filter(|value| !value.trim().is_empty())
}

impl Telemetry {
    pub fn open(dir: PathBuf, surface: Surface, config_enabled: Option<bool>) -> Self {
        let state = state::load_or_create(&dir);
        Self {
            dir,
            surface,
            config_enabled,
            state: Mutex::new(state),
            env: Mutex::new(EnvSwitches::resolve(process_var, config_enabled)),
            pending: Mutex::new(Pending::default()),
            wake: Notify::new(),
        }
    }

    fn spool_dir(&self) -> PathBuf {
        self.dir.join("spool")
    }

    pub fn view(&self) -> TelemetryView {
        let state = self.state.lock();
        TelemetryView {
            anonymous: state.anonymous,
            usage: state.usage,
            errors: state.errors,
            noticed_at_ms: state.noticed_at_ms,
            disabled_by: self.env.lock().off.map(policy::OffSwitch::disabled_by),
        }
    }

    /// Queue `event` if its tier is allowed and the rate controls admit it.
    pub fn record(&self, event: TelemetryEvent) {
        let now = Utc::now();
        let state = self.state.lock();
        if !policy::allowed(event.tier(), &state, &self.env.lock()) {
            return;
        }
        let install_id = state.install_id;
        drop(state);
        let spec = event.spec();
        let mut pending = self.pending.lock();
        if !pending.limiter.admit(spec, now.timestamp().max(0) as u64) || !sender::sampled(spec) {
            return;
        }
        pending.queue.push(Queued::new(event, install_id, now));
        if pending.queue.len() >= sender::BATCH_FLUSH_AT {
            self.wake.notify_one();
        }
    }

    /// Apply and persist a consent change. Turning usage off queues one final
    /// `telemetry_opted_out`, then drops every queued event the new choices
    /// no longer allow.
    pub fn update(&self, change: &ConsentChange) -> std::io::Result<TelemetryView> {
        let env = *self.env.lock();
        let mut state = self.state.lock();
        let usage_before = policy::allowed(Tier::Usage, &state, &env);
        let mut next = state.clone();
        if let Some(anonymous) = change.anonymous {
            next.anonymous = anonymous;
        }
        if let Some(usage) = change.usage {
            next.usage = usage;
        }
        if let Some(errors) = change.errors {
            next.errors = errors;
        }
        if change.noticed == Some(true) && next.noticed_at_ms.is_none() {
            next.noticed_at_ms = Some(Utc::now().timestamp_millis());
        }
        state::save(&self.dir, &next)?;
        *state = next.clone();
        drop(state);
        tracing::info!(
            target: "telemetry",
            anonymous = next.anonymous,
            usage = ?next.usage,
            errors = ?next.errors,
            noticed = next.noticed_at_ms.is_some(),
            "consent changed"
        );
        let mut pending = self.pending.lock();
        pending
            .queue
            .retain(|queued| policy::allowed(queued.event.tier(), &next, &env));
        if usage_before && !policy::allowed(Tier::Usage, &next, &env) {
            pending.queue.push(Queued::new(
                TelemetryEvent::TelemetryOptedOut,
                next.install_id,
                Utc::now(),
            ));
            self.wake.notify_one();
        }
        drop(pending);
        Ok(self.view())
    }

    /// The sender loop. Spawn it once, off the startup path.
    pub async fn run(self: Arc<Self>) {
        let config_enabled = self.config_enabled;
        let env = tokio::task::spawn_blocking(move || {
            EnvSwitches::resolve(
                |name| {
                    process_var(name).or_else(|| {
                        LOGIN_SHELL_VARS
                            .contains(&name)
                            .then(|| crate::pty::env_refresh::login_shell_var(name))
                            .flatten()
                    })
                },
                config_enabled,
            )
        })
        .await
        .unwrap_or_else(|_| EnvSwitches::resolve(process_var, config_enabled));
        *self.env.lock() = env;
        if let Some(off) = env.off {
            tracing::info!(target: "telemetry", "disabled by {}", off.label());
            self.pending.lock().queue.clear();
            spool::clear(&self.spool_dir());
            return;
        }
        let transport = Transport::from_env();
        let mut backoff = Backoff::default();
        let mut next_spool_try = tokio::time::Instant::now();
        loop {
            self.queue_daily_ping();
            let now = tokio::time::Instant::now();
            match self.flush(&transport).await {
                Some(false) => next_spool_try = now + backoff.next_delay(),
                flushed if flushed == Some(true) || now >= next_spool_try => {
                    if spool::drain(&self.spool_dir(), &transport).await.stalled {
                        next_spool_try = now + backoff.next_delay();
                    } else {
                        backoff.reset();
                    }
                }
                _ => {}
            }
            tokio::select! {
                _ = tokio::time::sleep(sender::BATCH_INTERVAL) => {}
                _ = self.wake.notified() => {}
            }
        }
    }

    /// Queue today's ping unless it was already delivered, spooled or queued.
    fn queue_daily_ping(&self) {
        let now = Utc::now();
        let today = utc_day(now);
        let state = self.state.lock();
        if state.last_ping_day == Some(today)
            || !policy::allowed(Tier::Anonymous, &state, &self.env.lock())
        {
            return;
        }
        let install_id = state.install_id;
        drop(state);
        let mut pending = self.pending.lock();
        if pending.ping_queued_for == Some(today) {
            return;
        }
        pending.ping_queued_for = Some(today);
        pending.queue.push(Queued::new(
            TelemetryEvent::DailyPing(DailyPing::current(self.surface)),
            install_id,
            now,
        ));
        tracing::info!(target: "telemetry", "daily_ping queued");
    }

    /// Send what is queued. `None` when the queue was empty, `Some(true)`
    /// when the ingest took it, `Some(false)` when it was spooled.
    async fn flush(&self, transport: &Transport) -> Option<bool> {
        let mut delivered = None;
        loop {
            let batch: Vec<Queued> = {
                let mut pending = self.pending.lock();
                let take = pending.queue.len().min(sender::BATCH_MAX);
                pending.queue.drain(..take).collect()
            };
            if batch.is_empty() {
                return delivered;
            }
            let body = sender::batch_body(&batch);
            let ok = match transport.post(&body).await {
                SendOutcome::Delivered => true,
                SendOutcome::Retry(reason) => {
                    match spool::write(&self.spool_dir(), &body) {
                        Ok(_) => {
                            tracing::warn!(target: "telemetry", %reason, "send failed, batch spooled")
                        }
                        Err(error) => {
                            tracing::warn!(target: "telemetry", %reason, %error, "send failed and the spool is unwritable, batch dropped")
                        }
                    }
                    false
                }
                SendOutcome::Drop(reason) => {
                    tracing::warn!(target: "telemetry", %reason, "batch rejected, dropped");
                    true
                }
            };
            self.mark_pinged(&batch);
            if !ok {
                return Some(false);
            }
            delivered = Some(true);
        }
    }

    /// Record the ping's day once its batch is delivered, spooled or refused,
    /// so a restart never sends a second ping the same day.
    fn mark_pinged(&self, batch: &[Queued]) {
        let Some(day) = batch
            .iter()
            .find(|queued| matches!(queued.event, TelemetryEvent::DailyPing(_)))
            .map(|queued| utc_day(queued.timestamp))
        else {
            return;
        };
        let mut state = self.state.lock();
        state.last_ping_day = Some(day);
        if let Err(error) = state::save(&self.dir, &state) {
            tracing::warn!(target: "telemetry", %error, "could not write state.json");
        }
    }
}
