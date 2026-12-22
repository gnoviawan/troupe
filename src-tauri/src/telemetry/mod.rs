pub mod catalog;
pub mod crash;
pub mod exception;
pub mod policy;
pub mod scrub;
pub mod sender;
pub mod spool;
pub mod state;

#[cfg(test)]
mod catalog_tests;
#[cfg(test)]
mod crash_tests;
#[cfg(test)]
mod exception_tests;
#[cfg(test)]
mod policy_tests;
#[cfg(test)]
mod scrub_tests;
#[cfg(test)]
mod spool_tests;
#[cfg(test)]
mod state_tests;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use chrono::{DateTime, Utc};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tokio::sync::Notify;

use catalog::{DailyPing, EventSpec, Surface, TelemetryEvent, Tier};
use policy::{DisabledBy, EnvSwitches};
use sender::{Backoff, Limiter, Queued, SendOutcome, Transport};
use state::{Choice, InstallId, TelemetryState};

static INSTALLED: OnceLock<Arc<Telemetry>> = OnceLock::new();

pub struct Telemetry {
    dir: PathBuf,
    surface: Surface,
    config_off: bool,
    state: Mutex<TelemetryState>,
    env: Mutex<EnvSwitches>,
    pending: Mutex<Pending>,
    wake: Notify,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Flushed {
    Empty,
    Delivered,
    Spooled,
}

#[derive(Default)]
struct Pending {
    queue: Vec<Queued>,
    limiter: Limiter,
    ping_queued_for: Option<i64>,
    /// The UTC day this process last saw and when its ping may be queued.
    ping_due: Option<(i64, DateTime<Utc>)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct TelemetryView {
    pub anonymous: bool,
    pub usage: Choice,
    pub errors: Choice,
    pub noticed_at_ms: Option<i64>,
    /// Set when an off switch overrides every choice.
    pub disabled_by: Option<DisabledBy>,
    /// The variable that switched telemetry off, such as `DO_NOT_TRACK`,
    /// `TROUPE_TELEMETRY` or `GITHUB_ACTIONS`. Absent for the config file.
    pub disabled_by_var: Option<String>,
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

pub fn start(state_dir: &Path, surface: Surface, config_off: bool) -> Arc<Telemetry> {
    INSTALLED
        .get_or_init(|| {
            Arc::new(Telemetry::open(
                state_dir.join("telemetry"),
                surface,
                config_off,
            ))
        })
        .clone()
}

pub fn installed() -> Option<Arc<Telemetry>> {
    INSTALLED.get().cloned()
}

#[cfg(test)]
thread_local! {
    /// Every event this test thread passed to [`record`]. Tests cannot install
    /// their own global, so they read call sites' reports from here.
    pub(crate) static RECORDED: std::cell::RefCell<Vec<TelemetryEvent>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// `true` when the event was queued to send.
pub fn record(event: TelemetryEvent) -> bool {
    #[cfg(test)]
    RECORDED.with_borrow_mut(|events| events.push(event.clone()));
    installed().is_some_and(|telemetry| telemetry.record(event))
}

pub fn record_agent_failure(
    agent: catalog::AgentKind,
    class: catalog::AgentFailureClass,
    stage: catalog::AgentStage,
) {
    record(TelemetryEvent::AgentFailed(catalog::AgentFailure {
        agent,
        class,
        stage,
    }));
}

fn utc_day(now: DateTime<Utc>) -> i64 {
    now.timestamp().div_euclid(86_400)
}

/// Long-running hosts would all ping in the first minute after 00:00 UTC;
/// a random delay spreads them over this window.
const DAY_BOUNDARY_SPREAD_MS: u64 = 60 * 60 * 1000;

fn day_boundary_delay() -> chrono::Duration {
    let roll = (uuid::Uuid::new_v4().as_u128() >> 64) as u64;
    chrono::Duration::milliseconds((roll % (DAY_BOUNDARY_SPREAD_MS + 1)) as i64)
}

/// Whether a queued or spooled event may still leave after a consent change.
/// The final `telemetry_opted_out` always may; it exists because a tier went off.
fn may_still_leave(spec: &EventSpec, state: &TelemetryState, env: &EnvSwitches) -> bool {
    spec.name == TelemetryEvent::TelemetryOptedOut.name() || policy::allowed(spec.tier, state, env)
}

fn process_var(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .filter(|value| !value.trim().is_empty())
}

impl Telemetry {
    pub fn open(dir: PathBuf, surface: Surface, config_off: bool) -> Self {
        let state = state::load_or_create(&dir);
        Self {
            dir,
            surface,
            config_off,
            state: Mutex::new(state),
            env: Mutex::new(EnvSwitches::resolve(process_var, config_off)),
            pending: Mutex::new(Pending::default()),
            wake: Notify::new(),
        }
    }

    fn spool_dir(&self) -> PathBuf {
        self.dir.join("spool")
    }

    pub fn view(&self) -> TelemetryView {
        let state = self.state.lock();
        let off = self.env.lock().off;
        TelemetryView {
            anonymous: state.anonymous,
            usage: state.usage,
            errors: state.errors,
            noticed_at_ms: state.noticed_at_ms,
            disabled_by: off.map(policy::OffSwitch::disabled_by),
            disabled_by_var: off
                .and_then(policy::OffSwitch::variable)
                .map(str::to_string),
        }
    }

    /// `None` unless error reports are granted. `try_lock`: the panic may have
    /// struck while this thread held a lock; blocking in the hook would hang
    /// the process.
    fn crash_install_id(&self) -> Option<InstallId> {
        let state = self.state.try_lock()?;
        let env = self.env.try_lock()?;
        policy::allowed(Tier::Errors, &state, &env).then_some(state.install_id)
    }

    fn errors_allowed(&self) -> bool {
        policy::allowed(Tier::Errors, &self.state.lock(), &self.env.lock())
    }

    fn spooled_event_allowed(&self, name: &str) -> bool {
        catalog::CATALOG
            .iter()
            .find(|spec| spec.name == name)
            .is_some_and(|spec| may_still_leave(spec, &self.state.lock(), &self.env.lock()))
    }

    pub fn record(&self, event: TelemetryEvent) -> bool {
        let now = Utc::now();
        let state = self.state.lock();
        if !policy::allowed(event.tier(), &state, &self.env.lock()) {
            return false;
        }
        let install_id = state.install_id;
        drop(state);
        let spec = event.spec();
        let mut pending = self.pending.lock();
        if !pending.limiter.admit(spec, now.timestamp().max(0) as u64) || !sender::sampled(spec) {
            return false;
        }
        pending.queue.push(Queued::new(event, install_id, now));
        if pending.queue.len() >= sender::BATCH_FLUSH_AT {
            self.wake.notify_one();
        }
        true
    }

    /// Scrubbing is skipped while error reports are off.
    pub fn record_frontend(&self, error: &exception::FrontendError<'_>) -> bool {
        self.errors_allowed()
            && exception::ExceptionReport::frontend(error)
                .is_some_and(|report| self.record(TelemetryEvent::Exception(report)))
    }

    pub fn update(&self, change: &ConsentChange) -> std::io::Result<TelemetryView> {
        let env = *self.env.lock();
        let mut state = self.state.lock();
        let usage_before = policy::allowed(Tier::Usage, &state, &env);
        let errors_before = policy::allowed(Tier::Errors, &state, &env);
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
        let mut dropped_ping = false;
        pending.queue.retain(|queued| {
            let keep = may_still_leave(queued.event.spec(), &next, &env);
            dropped_ping |= !keep && matches!(queued.event, TelemetryEvent::DailyPing(_));
            keep
        });
        if dropped_ping {
            pending.ping_queued_for = None;
        }
        if usage_before && !policy::allowed(Tier::Usage, &next, &env) {
            pending.queue.push(Queued::new(
                TelemetryEvent::TelemetryOptedOut,
                next.install_id,
                Utc::now(),
            ));
            self.wake.notify_one();
        }
        drop(pending);
        if errors_before && !policy::allowed(Tier::Errors, &next, &env) {
            crash::clear(&self.spool_dir());
        }
        Ok(self.view())
    }

    pub async fn run(self: Arc<Self>) {
        let config_off = self.config_off;
        let env = tokio::task::spawn_blocking(move || {
            scrub::precompile_for_panic_hook();
            EnvSwitches::resolve(
                |name| process_var(name).or_else(|| crate::pty::env_refresh::login_shell_var(name)),
                config_off,
            )
        })
        .await
        .unwrap_or_else(|_| EnvSwitches::resolve(process_var, config_off));
        *self.env.lock() = env;
        if let Some(off) = env.off {
            tracing::info!(target: "telemetry", "disabled by {}", off.label());
            self.pending.lock().queue.clear();
            spool::clear(&self.spool_dir());
            return;
        }
        let transport = match Transport::from_env() {
            Ok(transport) => transport,
            Err(error) => {
                tracing::warn!(target: "telemetry", %error, "no HTTP client, nothing will be sent");
                return;
            }
        };
        let mut backoff = Backoff::default();
        let mut next_spool_try = tokio::time::Instant::now();
        loop {
            self.queue_daily_ping(Utc::now());
            let now = tokio::time::Instant::now();
            match self.flush(&transport).await {
                Flushed::Spooled => next_spool_try = now + backoff.next_delay(),
                flushed if flushed == Flushed::Delivered || now >= next_spool_try => {
                    let keep = |name: &str| self.spooled_event_allowed(name);
                    let crashes =
                        crash::drain(&self.spool_dir(), &transport, || self.errors_allowed()).await;
                    if crashes.stalled
                        || spool::drain(&self.spool_dir(), &transport, keep)
                            .await
                            .stalled
                    {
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

    /// The first check in a process queues at once; a later UTC day waits a
    /// random delay of up to an hour.
    fn queue_daily_ping(&self, now: DateTime<Utc>) {
        let today = utc_day(now);
        let state = self.state.lock();
        let wanted = state.last_ping_day != Some(today)
            && policy::allowed(Tier::Anonymous, &state, &self.env.lock());
        let install_id = state.install_id;
        drop(state);
        let mut pending = self.pending.lock();
        let due = match pending.ping_due {
            Some((day, due)) if day == today => due,
            Some(_) => now + day_boundary_delay(),
            None => now,
        };
        pending.ping_due = Some((today, due));
        if !wanted || now < due || pending.ping_queued_for == Some(today) {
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

    async fn flush(&self, transport: &Transport) -> Flushed {
        let mut flushed = Flushed::Empty;
        loop {
            let batch: Vec<Queued> = sender::take_batch(&mut self.pending.lock().queue);
            if batch.is_empty() {
                return flushed;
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
                return Flushed::Spooled;
            }
            flushed = Flushed::Delivered;
        }
    }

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
