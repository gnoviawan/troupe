pub mod catalog;
pub mod crash;
pub mod exception;
pub mod heartbeat;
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
mod heartbeat_tests;
#[cfg(test)]
mod policy_tests;
#[cfg(test)]
mod scrub_tests;
#[cfg(test)]
mod spool_tests;
#[cfg(test)]
mod state_tests;
#[cfg(test)]
pub(crate) mod tests;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use chrono::{DateTime, Utc};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tokio::sync::Notify;

use catalog::{AgentKind, DailyPing, EventSpec, Surface, TelemetryEvent, Tier, Version};
use heartbeat::{Tally, Tick};
use policy::{DisabledBy, EnvSwitches};
use sender::{Backoff, Limiter, Queued, SendOutcome, Transport};
use state::{Choice, InstallId, Reached, TelemetryState};

static INSTALLED: OnceLock<Arc<Telemetry>> = OnceLock::new();
static PROCESS_START: OnceLock<Instant> = OnceLock::new();
static APP_STARTED: AtomicBool = AtomicBool::new(false);

pub struct Telemetry {
    dir: PathBuf,
    surface: Surface,
    config_off: bool,
    state: Mutex<TelemetryState>,
    env: Mutex<EnvSwitches>,
    pending: Mutex<Pending>,
    tally: Mutex<Tally>,
    tally_dirty: AtomicBool,
    heartbeat_forced: AtomicBool,
    wake: Notify,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Once {
    InstallFirstSeen,
    FirstChat,
    FirstTurn,
    ActiveDay(i64),
}

impl Once {
    fn of(queued: &Queued) -> Option<Self> {
        match queued.event {
            TelemetryEvent::InstallFirstSeen { .. } => Some(Self::InstallFirstSeen),
            TelemetryEvent::FirstChat => Some(Self::FirstChat),
            TelemetryEvent::FirstTurn => Some(Self::FirstTurn),
            TelemetryEvent::ActiveDay => Some(Self::ActiveDay(utc_day(queued.timestamp))),
            _ => None,
        }
    }

    fn sent(self, state: &TelemetryState) -> bool {
        let reached = state.reached.unwrap_or_default();
        match self {
            Self::InstallFirstSeen => reached.install_first_seen,
            Self::FirstChat => reached.first_chat,
            Self::FirstTurn => reached.first_turn,
            Self::ActiveDay(day) => state.last_active_day == Some(day),
        }
    }

    fn mark_sent(self, state: &mut TelemetryState) {
        let reached = state.reached.get_or_insert_with(Reached::default);
        match self {
            Self::InstallFirstSeen => reached.install_first_seen = true,
            Self::FirstChat => reached.first_chat = true,
            Self::FirstTurn => reached.first_turn = true,
            Self::ActiveDay(day) => state.last_active_day = Some(day),
        }
    }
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
    once_queued: Vec<Once>,
    /// The UTC day this process last saw and when its ping may be queued.
    ping_due: Option<(i64, DateTime<Utc>)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct TelemetryView {
    /// The random id usage stats and error reports carry. Not the host id.
    pub install_id: String,
    pub anonymous: bool,
    pub usage: Choice,
    pub errors: Choice,
    pub noticed_at_ms: Option<i64>,
    /// Consent changes this host has taken. Send it back with a grant.
    pub consent_count: u64,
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
    /// `true` replaces the install id with a fresh random one and deletes
    /// whatever still carries the old one.
    #[serde(default)]
    pub reset_install_id: Option<bool>,
    /// The `consent_count` of the view this change acted on. A grant of a
    /// field refused after it is ignored. Absent: every answer applies.
    #[serde(default)]
    pub consent_count: Option<u64>,
}

/// A client reports that the user left an onboarding step forward.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OnboardingStepReport {
    pub step: catalog::OnboardingStep,
    pub outcome: catalog::StepOutcome,
}

impl OnboardingStepReport {
    pub fn event(self) -> TelemetryEvent {
        TelemetryEvent::OnboardingStep {
            step: self.step,
            outcome: self.outcome,
        }
    }
}

pub const SERVER_NOTICE: &str = "Troupe sends an anonymous daily ping. Usage stats \
(which features and agents are used, tied to a random install ID) start once a paired Troupe \
app has shown this notice. The anonymous ping and usage stats never contain your code, prompts, \
file paths or project names. Error reports are sent only if someone turns them on. Choose in \
Settings > Privacy, or set TROUPE_TELEMETRY=off to turn everything off. What is collected: \
https://usetroupe.dev/docs/telemetry";

pub fn start(
    state_dir: &Path,
    sessions_dir: &Path,
    surface: Surface,
    config_off: bool,
) -> Arc<Telemetry> {
    INSTALLED
        .get_or_init(|| {
            Arc::new(Telemetry::open(
                state::telemetry_dir(state_dir),
                sessions_dir,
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

pub fn chat_started(agent: AgentKind) {
    if let Some(telemetry) = installed() {
        telemetry.record(TelemetryEvent::ChatStarted { agent });
        telemetry.record(TelemetryEvent::FirstChat);
        telemetry.count(Tick::ChatStarted(agent));
    }
}

pub fn user_turn() {
    if let Some(telemetry) = installed() {
        telemetry.record(TelemetryEvent::ActiveDay);
        telemetry.record(TelemetryEvent::FirstTurn);
    }
}

pub fn count(tick: Tick) {
    if let Some(telemetry) = installed() {
        telemetry.count(tick);
    }
}

pub fn mark_process_start() {
    PROCESS_START.get_or_init(Instant::now);
}

pub fn app_ready() {
    let Some(start) = PROCESS_START.get() else {
        return;
    };
    if APP_STARTED.swap(true, Ordering::Relaxed) {
        return;
    }
    let startup_ms = u32::try_from(start.elapsed().as_millis()).unwrap_or(u32::MAX);
    record(TelemetryEvent::AppStarted { startup_ms });
}

fn utc_day(now: DateTime<Utc>) -> i64 {
    now.timestamp().div_euclid(86_400)
}

/// Long-running hosts would all ping in the first minute after 00:00 UTC;
/// a random delay spreads them over this window.
const DAY_BOUNDARY_SPREAD_MS: u64 = 60 * 60 * 1000;

fn day_boundary_delay() -> chrono::Duration {
    let roll = (uuid::Uuid::new_v4().as_u128() >> 64) as u64;
    chrono::Duration::milliseconds((roll % DAY_BOUNDARY_SPREAD_MS + 1) as i64)
}

fn start_of_utc_day(day: i64) -> DateTime<Utc> {
    DateTime::from_timestamp(day * 86_400, 0).unwrap_or_default()
}

fn remove_or_warn(path: &Path) {
    if let Err(error) = std::fs::remove_file(path) {
        tracing::warn!(target: "telemetry", path = %path.display(), %error, "could not delete a telemetry file");
    }
}

/// Whether a queued or spooled event may still leave after a consent change.
/// The final `telemetry_opted_out` always may; it exists because a tier went off.
fn may_still_leave(spec: &EventSpec, state: &TelemetryState, env: &EnvSwitches) -> bool {
    spec.name == TelemetryEvent::TelemetryOptedOut.name() || policy::allowed(spec.tier, state, env)
}

/// Chat history keeps one directory per chat, named by a UUID.
fn has_saved_chats(sessions_dir: &Path) -> bool {
    std::fs::read_dir(sessions_dir).is_ok_and(|entries| {
        entries.flatten().any(|entry| {
            entry.file_type().is_ok_and(|kind| kind.is_dir())
                && uuid::Uuid::parse_str(&entry.file_name().to_string_lossy()).is_ok()
        })
    })
}

fn process_var(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .filter(|value| !value.trim().is_empty())
}

impl Telemetry {
    pub fn open(dir: PathBuf, sessions_dir: &Path, surface: Surface, config_off: bool) -> Self {
        let state::Loaded {
            mut state,
            writable,
        } = state::load_or_create(&dir);
        if state.reached.is_none() {
            state.reached = Some(Reached::at_first_open(has_saved_chats(sessions_dir)));
            if writable {
                if let Err(error) = state::save(&dir, &state) {
                    tracing::warn!(target: "telemetry", %error, "could not write state.json");
                }
            }
        }
        let tally = heartbeat::load(&dir);
        Self {
            dir,
            surface,
            config_off,
            state: Mutex::new(state),
            env: Mutex::new(EnvSwitches::resolve(process_var, config_off)),
            pending: Mutex::new(Pending::default()),
            tally: Mutex::new(tally),
            tally_dirty: AtomicBool::new(false),
            heartbeat_forced: AtomicBool::new(process_var(heartbeat::FORCE_ENV).is_some()),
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
            install_id: state.install_id.to_wire(),
            anonymous: state.anonymous,
            usage: state.usage,
            errors: state.errors,
            noticed_at_ms: state.noticed_at_ms,
            consent_count: state.consent_count,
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

    /// The ID a crash report must carry to leave now. `None` while error
    /// reports are off.
    fn error_reports_id(&self) -> Option<InstallId> {
        let state = self.state.lock();
        policy::allowed(Tier::Errors, &state, &self.env.lock()).then_some(state.install_id)
    }

    fn spooled_event_allowed(&self, name: &str) -> bool {
        catalog::CATALOG
            .iter()
            .find(|spec| spec.name == name)
            .is_some_and(|spec| may_still_leave(spec, &self.state.lock(), &self.env.lock()))
    }

    /// Whether an event of this tier may leave now.
    pub fn allows(&self, tier: Tier) -> bool {
        policy::allowed(tier, &self.state.lock(), &self.env.lock())
    }

    pub fn record(&self, event: TelemetryEvent) -> bool {
        let now = Utc::now();
        let state = self.state.lock();
        if !policy::allowed(event.tier(), &state, &self.env.lock()) {
            return false;
        }
        let queued = Queued::new(event, state.install_id, now);
        let once = Once::of(&queued);
        if once.is_some_and(|once| once.sent(&state)) {
            return false;
        }
        // Taken before the state lock goes, so `mark_sent` cannot mark this
        // milestone sent and clear `once_queued` between the two checks.
        let mut pending = self.pending.lock();
        drop(state);
        let spec = queued.event.spec();
        if once.is_some_and(|once| pending.once_queued.contains(&once)) {
            return false;
        }
        if !pending.limiter.admit(spec, now.timestamp().max(0) as u64) || !sender::sampled(spec) {
            return false;
        }
        pending.once_queued.extend(once);
        pending.queue.push(queued);
        if pending.queue.len() >= sender::BATCH_FLUSH_AT {
            self.wake.notify_one();
        }
        true
    }

    /// Scrubbing is skipped while error reports are off.
    pub fn record_frontend(&self, error: &exception::FrontendError<'_>) -> bool {
        self.allows(Tier::Errors)
            && exception::ExceptionReport::frontend(error)
                .is_some_and(|report| self.record(TelemetryEvent::Exception(report)))
    }

    pub fn count(&self, tick: Tick) {
        if !policy::allowed(Tier::Usage, &self.state.lock(), &self.env.lock()) {
            return;
        }
        self.tally.lock().note(tick);
        self.tally_dirty.store(true, Ordering::Relaxed);
    }

    /// Sends what is queued now, so an event that is never recorded again is not
    /// lost when the app quits before the next batch.
    pub fn send_soon(&self) {
        self.wake.notify_one();
    }

    pub fn print_notice_if_unrecorded(&self) -> bool {
        let view = self.view();
        if view.noticed_at_ms.is_some() || view.disabled_by.is_some() {
            return false;
        }
        eprintln!("{SERVER_NOTICE}");
        true
    }

    pub fn update(&self, change: &ConsentChange) -> std::io::Result<TelemetryView> {
        let env = *self.env.lock();
        let mut state = self.state.lock();
        let usage_before = policy::allowed(Tier::Usage, &state, &env);
        let errors_before = policy::allowed(Tier::Errors, &state, &env);
        let mut next = state.clone();
        let stale_grant = next.apply(change, Utc::now().timestamp_millis());
        let reset = change.reset_install_id == Some(true);
        if reset {
            next.reset_install_id();
        }
        state::save(&self.dir, &next)?;
        *state = next.clone();
        if reset {
            self.forget_old_install_id();
        }
        drop(state);
        tracing::info!(
            target: "telemetry",
            anonymous = next.anonymous,
            usage = ?next.usage,
            errors = ?next.errors,
            noticed = next.noticed_at_ms.is_some(),
            install_id_reset = reset,
            consent_count = next.consent_count,
            stale_grant_ignored = stale_grant,
            "consent changed"
        );
        let mut pending = self.pending.lock();
        let mut dropped_ping = false;
        let mut dropped_once = Vec::new();
        pending.queue.retain(|queued| {
            let keep = queued.is_current(next.install_id)
                && may_still_leave(queued.event.spec(), &next, &env);
            dropped_ping |= !keep && matches!(queued.event, TelemetryEvent::DailyPing(_));
            if !keep {
                dropped_once.extend(Once::of(queued));
            }
            keep
        });
        pending
            .once_queued
            .retain(|once| !dropped_once.contains(once));
        if reset {
            pending.once_queued = pending.queue.iter().filter_map(Once::of).collect();
        }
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

    /// Called with the state lock held, so [`Self::spool_unsent`] cannot write
    /// the old ID back after this.
    fn forget_old_install_id(&self) {
        let spool_dir = self.spool_dir();
        spool::retain(&spool_dir, |name| {
            catalog::CATALOG
                .iter()
                .any(|spec| spec.name == name && spec.tier == Tier::Anonymous)
        });
        crash::clear(&spool_dir);
        state::remove_corrupt_copies(&self.dir);
        let mut tally = self.tally.lock();
        *tally = Tally::default();
        if let Err(error) = heartbeat::save(&self.dir, &tally) {
            tracing::warn!(target: "telemetry", %error, "could not write heartbeat.json");
        }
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
            let at = Utc::now();
            self.queue_daily_ping(at);
            self.record(TelemetryEvent::InstallFirstSeen {
                first_version: Version::current(),
            });
            self.tick_heartbeat(at);
            let now = tokio::time::Instant::now();
            match self.flush(&transport).await {
                Flushed::Spooled => next_spool_try = now + backoff.next_delay(),
                flushed if flushed == Flushed::Delivered || now >= next_spool_try => {
                    let keep = |name: &str| self.spooled_event_allowed(name);
                    let crashes =
                        crash::drain(&self.spool_dir(), &transport, || self.error_reports_id())
                            .await;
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
            Some(_) => start_of_utc_day(today) + day_boundary_delay(),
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
                    match self.spool_unsent(&batch) {
                        Ok(()) => {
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
            self.mark_sent(&batch);
            if !ok {
                return Flushed::Spooled;
            }
            flushed = Flushed::Delivered;
        }
    }

    /// Leaves out events whose install ID was reset while they were in flight.
    fn spool_unsent(&self, batch: &[Queued]) -> std::io::Result<()> {
        let state = self.state.lock();
        let current: Vec<Queued> = batch
            .iter()
            .filter(|queued| queued.is_current(state.install_id))
            .cloned()
            .collect();
        if current.is_empty() {
            return Ok(());
        }
        spool::write(&self.spool_dir(), &sender::batch_body(&current)).map(drop)
    }

    fn tick_heartbeat(&self, now: DateTime<Utc>) {
        let today = utc_day(now);
        let forced = self.heartbeat_forced.swap(false, Ordering::Relaxed);
        let mut tally = self.tally.lock();
        let mut changed = tally.start_week(today);
        let totals = tally
            .due(today, forced)
            .then(|| tally.close(today, heartbeat::idle_rss_mb()));
        drop(tally);
        if let Some(totals) = totals {
            changed = true;
            self.record(TelemetryEvent::Heartbeat(totals));
        }
        if !(self.tally_dirty.swap(false, Ordering::Relaxed) || changed) {
            return;
        }
        let tally = self.tally.lock().clone();
        if let Err(error) = heartbeat::save(&self.dir, &tally) {
            tracing::warn!(target: "telemetry", %error, "could not write heartbeat.json");
        }
    }

    fn mark_sent(&self, batch: &[Queued]) {
        let ping_day = batch
            .iter()
            .find(|queued| matches!(queued.event, TelemetryEvent::DailyPing(_)))
            .map(|queued| utc_day(queued.timestamp));
        let mut state = self.state.lock();
        let once: Vec<Once> = batch
            .iter()
            .filter(|queued| queued.is_current(state.install_id))
            .filter_map(Once::of)
            .collect();
        if ping_day.is_none() && once.is_empty() {
            return;
        }
        if ping_day.is_some() {
            state.last_ping_day = ping_day;
        }
        for sent in &once {
            sent.mark_sent(&mut state);
        }
        if let Err(error) = state::save(&self.dir, &state) {
            tracing::warn!(target: "telemetry", %error, "could not write state.json");
        }
        drop(state);
        self.pending
            .lock()
            .once_queued
            .retain(|queued| !once.contains(queued));
    }
}
