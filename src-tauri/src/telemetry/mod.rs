pub mod agent_usage;
pub mod catalog;
pub mod chat_opens;
pub mod client;
pub mod crash;
pub mod daily;
pub mod debug_image;
pub mod exception;
pub mod heartbeat;
pub mod model_kind;
mod once;
pub mod policy;
pub mod program;
pub mod scrub;
pub mod sender;
pub mod spool;
pub mod state;

#[cfg(test)]
mod agent_usage_tests;
#[cfg(test)]
mod catalog_tests;
#[cfg(test)]
mod chat_opens_tests;
#[cfg(test)]
mod client_tests;
#[cfg(test)]
mod crash_tests;
#[cfg(test)]
mod debug_image_tests;
#[cfg(test)]
mod daily_tests;
#[cfg(test)]
mod delivery_tests;
#[cfg(test)]
mod exception_tests;
#[cfg(test)]
mod heartbeat_tests;
#[cfg(test)]
mod model_kind_tests;
#[cfg(test)]
mod policy_tests;
#[cfg(test)]
mod program_tests;
#[cfg(test)]
mod scrub_tests;
#[cfg(test)]
mod spool_tests;
#[cfg(test)]
mod state_tests;
#[cfg(test)]
pub(crate) mod tests;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tokio::sync::Notify;
use uuid::Uuid;

use agent_usage::{AgentUsage, FinishedTurn};
use catalog::{
    AcquisitionSource, AgentKind, DailyPing, EventSpec, Surface, TelemetryEvent, Tier, Version,
};
use chat_opens::ChatOpens;
use client::Occurrence;
use daily::Daily;
use heartbeat::{Tally, Tick};
use once::Once;
use policy::{DisabledBy, EnvSwitches};
use program::Program;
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
    /// `state.json` misses a change, because writing it failed.
    state_dirty: AtomicBool,
    heartbeat_forced: AtomicBool,
    agent_usage: Daily<AgentUsage>,
    chat_opens: Daily<ChatOpens>,
    daily_totals_forced: AtomicBool,
    wake: Notify,
    /// Wakes a send in progress when consent goes or the install ID is reset.
    withdrawn: Arc<Notify>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Flushed {
    Empty,
    Delivered,
    /// Not delivered. The batch waits in the spool, or in the queue.
    Kept,
}

#[derive(Default)]
struct Pending {
    queue: Vec<Queued>,
    limiter: Limiter,
    ping_queued_for: Option<i64>,
    once_queued: Vec<Once>,
    /// The [`Occurrence::id`] of every report taken in this run.
    occurrences: HashSet<Uuid>,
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
    /// The onboarding answer to "How did you hear about Troupe?". It is sent
    /// as `acquisition_answered`, once per host, if usage stats are allowed
    /// after this change. `state.json` keeps only that it was sent.
    #[serde(default)]
    pub heard_from: Option<AcquisitionSource>,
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
                || had_chats(state_dir, sessions_dir),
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
    record(TelemetryEvent::ChatStarted { agent });
    record(TelemetryEvent::FirstChat);
    count(Tick::ChatStarted(agent));
}

pub fn user_turn() {
    record(TelemetryEvent::ActiveDay);
    record(TelemetryEvent::FirstTurn);
}

/// Every turn passed to [`agent_turn`] in this test process. Agents run on
/// their own threads, so [`RECORDED`] cannot see them.
#[cfg(test)]
pub(crate) static FINISHED_TURNS: Mutex<Vec<FinishedTurn>> = Mutex::new(Vec::new());

/// Counts a turn that an agent finished. The caller is that agent's driver
/// thread, so the disk write happens on a blocking thread.
pub fn agent_turn(turn: FinishedTurn) {
    #[cfg(test)]
    FINISHED_TURNS.lock().push(turn.clone());
    let Some(telemetry) = installed() else {
        return;
    };
    if telemetry.count_agent_turn(turn, Utc::now()) {
        tokio::task::spawn_blocking(move || telemetry.agent_usage.save(&telemetry.dir));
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

fn uptime() -> Option<Duration> {
    PROCESS_START.get().map(Instant::elapsed)
}

pub fn app_ready() {
    let Some(startup) = uptime() else {
        return;
    };
    if APP_STARTED.swap(true, Ordering::Relaxed) {
        return;
    }
    let startup_ms = u32::try_from(startup.as_millis()).unwrap_or(u32::MAX);
    if let Some(telemetry) = installed() {
        telemetry.record_app_started(startup_ms);
    }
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

/// Whether a queued or spooled event may still leave after a consent change or
/// an install ID reset. The final `telemetry_opted_out` needs no consent; it
/// exists because a tier went off.
fn may_still_leave(
    spec: &EventSpec,
    distinct_id: &str,
    state: &TelemetryState,
    env: &EnvSwitches,
) -> bool {
    let current = spec.tier == Tier::Anonymous || distinct_id == state.install_id.to_wire();
    current
        && (spec.name == TelemetryEvent::TelemetryOptedOut.name()
            || policy::allowed(spec.tier, state, env))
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

/// Also looks at the older history: its import into `sessions_dir` may not have
/// run yet.
fn had_chats(state_dir: &Path, sessions_dir: &Path) -> bool {
    has_saved_chats(sessions_dir)
        || crate::web::desktop_mode::legacy_chat_history_dir(state_dir)
            .is_some_and(|dir| crate::acp::ChatHistoryStore::holds_chats(&dir))
}

/// Replaces `file` in `dir` in one step, so a crash leaves the old or the new
/// content.
fn write_owner_only(dir: &Path, file: &str, content: &impl Serialize) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!("{file}.tmp"));
    let text = serde_json::to_vec(content).map_err(std::io::Error::other)?;
    std::fs::write(&tmp, text)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
    }
    std::fs::rename(&tmp, dir.join(file))
}

fn process_var(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .filter(|value| !value.trim().is_empty())
}

impl Telemetry {
    pub fn open(
        dir: PathBuf,
        had_chats: impl FnOnce() -> bool,
        surface: Surface,
        config_off: bool,
    ) -> Self {
        let state::Loaded {
            mut state,
            writable,
        } = state::load_or_create(&dir);
        let milestones_begin = state.reached.is_none();
        if milestones_begin {
            state.reached = Some(Reached::at_first_open(had_chats()));
        }
        let grant_dated = state.date_errors_grant(Utc::now().timestamp_millis());
        let tally = heartbeat::load(&dir);
        let agent_usage = Daily::load(&dir);
        let chat_opens = Daily::load(&dir);
        let telemetry = Self {
            dir,
            surface,
            config_off,
            state: Mutex::new(state),
            env: Mutex::new(EnvSwitches::resolve(process_var, config_off)),
            pending: Mutex::new(Pending::default()),
            tally: Mutex::new(tally),
            tally_dirty: AtomicBool::new(false),
            state_dirty: AtomicBool::new(false),
            heartbeat_forced: AtomicBool::new(process_var(heartbeat::FORCE_ENV).is_some()),
            agent_usage,
            chat_opens,
            daily_totals_forced: AtomicBool::new(process_var(daily::FORCE_ENV).is_some()),
            wake: Notify::new(),
            withdrawn: Arc::default(),
        };
        if (milestones_begin || grant_dated) && writable {
            telemetry.save_state(&telemetry.state.lock());
        }
        telemetry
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

    /// The check right before a send. An event no catalog entry names stays.
    fn may_leave_now(&self, name: &str, distinct_id: &str) -> bool {
        catalog::CATALOG
            .iter()
            .find(|spec| spec.name == name)
            .is_some_and(|spec| {
                may_still_leave(spec, distinct_id, &self.state.lock(), &self.env.lock())
            })
    }

    /// Whether an event of this tier may leave now.
    pub fn allows(&self, tier: Tier) -> bool {
        policy::allowed(tier, &self.state.lock(), &self.env.lock())
    }

    /// Records an event about this process.
    pub fn record(&self, event: TelemetryEvent) -> bool {
        self.record_about(self.program(), event, None)
    }

    fn program(&self) -> Program {
        Program::current(self.surface)
    }

    fn record_app_started(&self, startup_ms: u32) -> bool {
        self.record(TelemetryEvent::AppStarted {
            startup_ms,
            error_reports: self.allows(Tier::Errors),
        })
    }

    fn record_about(
        &self,
        program: Program,
        event: TelemetryEvent,
        occurrence: Option<Occurrence>,
    ) -> bool {
        let now = Utc::now();
        let state = self.state.lock();
        if !policy::allowed(event.tier(), &state, &self.env.lock()) {
            return false;
        }
        let mut queued = Queued {
            program,
            ..Queued::new(event, state.install_id, now)
        };
        if let Some(occurrence) = occurrence {
            if !occurrence.may_be_sent(&state, now) {
                return false;
            }
            queued.uuid = occurrence.id;
            queued.timestamp = occurrence.at;
        }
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
        if occurrence.is_some_and(|occurrence| pending.occurrences.contains(&occurrence.id)) {
            return false;
        }
        if !pending.limiter.admit(spec, now.timestamp().max(0) as u64) || !sender::sampled(spec) {
            return false;
        }
        pending.once_queued.extend(once);
        pending
            .occurrences
            .extend(occurrence.map(|occurrence| occurrence.id));
        pending.queue.push(queued);
        // Not `>=`: a batch that could not leave waits in the queue, and every
        // event after it would send again at once.
        // An error does not wait: the client that reported it keeps no copy, and
        // the user may quit before the next batch. The limiter bounds how often.
        if pending.queue.len() == sender::BATCH_FLUSH_AT
            || spec.tier == Tier::Errors
            || once.is_some_and(Once::follows_a_user_action)
        {
            self.wake.notify_one();
        }
        true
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
        let before = state.clone();
        let mut next = state.clone();
        let now_ms = Utc::now().timestamp_millis();
        let stale_grant = next.apply(change, now_ms);
        let reset = change.reset_install_id == Some(true);
        if reset {
            next.reset_install_id();
            next.date_errors_grant(now_ms);
        }
        state::save(&self.dir, &next)?;
        self.state_dirty.store(false, Ordering::Relaxed);
        *state = next.clone();
        if reset {
            self.forget_old_install_id();
        }
        drop(state);
        let turned_off =
            |tier| policy::allowed(tier, &before, &env) && !policy::allowed(tier, &next, &env);
        let usage_off = turned_off(Tier::Usage);
        let errors_off = turned_off(Tier::Errors);
        if reset || usage_off || errors_off || turned_off(Tier::Anonymous) {
            self.withdrawn.notify_waiters();
        }
        tracing::info!(
            target: "telemetry",
            anonymous = next.anonymous,
            usage = ?next.usage,
            errors = ?next.errors,
            noticed = next.noticed_at_ms.is_some(),
            install_id_reset = reset,
            consent_count = next.consent_count,
            stale_grant_ignored = stale_grant,
            heard_from = change.heard_from.is_some(),
            "consent changed"
        );
        let mut pending = self.pending.lock();
        let mut dropped_ping = false;
        let mut dropped_once = Vec::new();
        pending.queue.retain(|queued| {
            let keep = may_still_leave(queued.event.spec(), &queued.distinct_id, &next, &env);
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
        if usage_off {
            pending.queue.push(Queued::new(
                TelemetryEvent::TelemetryOptedOut,
                next.install_id,
                Utc::now(),
            ));
            self.wake.notify_one();
        }
        drop(pending);
        if errors_off {
            crash::clear(&self.spool_dir());
        }
        if let Some(source) = change.heard_from {
            self.record(TelemetryEvent::AcquisitionAnswered(source));
        }
        self.prune_daily_totals(Utc::now());
        Ok(self.view())
    }

    /// Called with the state lock held, so [`Self::spool_unsent`] cannot write
    /// the old ID back after this.
    fn forget_old_install_id(&self) {
        let spool_dir = self.spool_dir();
        spool::retain(&spool_dir, |name, _| {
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
            self.prune_daily_totals(Utc::now());
            return;
        }
        let transport = match Transport::from_env() {
            Ok(transport) => transport.stopped_by(Arc::clone(&self.withdrawn)),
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
            self.queue_daily_totals(at);
            self.save_state_if_dirty();
            let now = tokio::time::Instant::now();
            let flushed = self.flush(&transport).await;
            self.save_tally();
            match flushed {
                Flushed::Kept => next_spool_try = now + backoff.next_delay(),
                flushed if flushed == Flushed::Delivered || now >= next_spool_try => {
                    let keep = |name: &str, id: &str| self.may_leave_now(name, id);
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
            let mut batch: Vec<Queued> = sender::take_batch(&mut self.pending.lock().queue);
            if batch.is_empty() {
                return flushed;
            }
            let mut withheld = Vec::new();
            let outcome = transport
                .post(|| {
                    let (leaving, stale): (Vec<Queued>, Vec<Queued>) =
                        std::mem::take(&mut batch).into_iter().partition(|queued| {
                            self.may_leave_now(queued.event.name(), &queued.distinct_id)
                        });
                    batch = leaving;
                    withheld.extend(stale);
                    (!batch.is_empty()).then(|| sender::batch_body(&batch))
                })
                .await;
            self.release(&withheld);
            match outcome {
                SendOutcome::Withheld => continue,
                SendOutcome::Delivered => {}
                SendOutcome::Drop(reason) => {
                    tracing::warn!(target: "telemetry", %reason, "batch rejected, dropped");
                }
                SendOutcome::Retry(reason) => {
                    if let Err(error) = self.spool_unsent(&batch) {
                        tracing::warn!(target: "telemetry", %reason, %error, "send failed and the spool is unwritable, batch kept in memory");
                        let mut pending = self.pending.lock();
                        batch.append(&mut pending.queue);
                        pending.queue = batch;
                    } else {
                        tracing::warn!(target: "telemetry", %reason, "send failed, batch spooled");
                        self.mark_sent(&batch);
                    }
                    return Flushed::Kept;
                }
            }
            self.mark_sent(&batch);
            flushed = Flushed::Delivered;
        }
    }

    /// Lets a milestone or ping that consent kept from leaving be queued again.
    fn release(&self, withheld: &[Queued]) {
        let state = self.state.lock();
        let mut pending = self.pending.lock();
        for queued in withheld {
            if !queued.is_current(state.install_id) {
                continue;
            }
            if matches!(queued.event, TelemetryEvent::DailyPing(_)) {
                pending.ping_queued_for = None;
            }
            let once = Once::of(queued);
            pending.once_queued.retain(|kept| Some(*kept) != once);
        }
    }

    /// Leaves out events that a consent change or a reset stopped while they
    /// were in flight.
    fn spool_unsent(&self, batch: &[Queued]) -> std::io::Result<()> {
        let state = self.state.lock();
        let env = *self.env.lock();
        let current: Vec<Queued> = batch
            .iter()
            .filter(|queued| {
                may_still_leave(queued.event.spec(), &queued.distinct_id, &state, &env)
            })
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
        if changed {
            self.tally_dirty.store(true, Ordering::Relaxed);
        }
        self.save_tally();
    }

    /// Writes nothing while a heartbeat waits in the queue: until it is
    /// delivered or spooled, `heartbeat.json` is the only lasting copy of its
    /// week.
    fn save_tally(&self) {
        let is_heartbeat = |queued: &Queued| matches!(queued.event, TelemetryEvent::Heartbeat(_));
        if self.pending.lock().queue.iter().any(is_heartbeat)
            || !self.tally_dirty.swap(false, Ordering::Relaxed)
        {
            return;
        }
        let tally = self.tally.lock().clone();
        if let Err(error) = heartbeat::save(&self.dir, &tally) {
            self.tally_dirty.store(true, Ordering::Relaxed);
            tracing::warn!(target: "telemetry", %error, "could not write heartbeat.json");
        }
    }

    /// The caller holds the state lock, so writes keep their order.
    fn save_state(&self, state: &TelemetryState) {
        let saved = state::save(&self.dir, state);
        self.state_dirty.store(saved.is_err(), Ordering::Relaxed);
        if let Err(error) = saved {
            tracing::warn!(target: "telemetry", %error, "could not write state.json");
        }
    }

    /// A restart with an old `state.json` would send its milestones again.
    fn save_state_if_dirty(&self) {
        if self.state_dirty.load(Ordering::Relaxed) {
            self.save_state(&self.state.lock());
        }
    }

    fn mark_sent(&self, batch: &[Queued]) {
        self.forget_sent_totals(batch, Utc::now());
        let ping_day = batch
            .iter()
            .filter(|queued| matches!(queued.event, TelemetryEvent::DailyPing(_)))
            .map(|queued| utc_day(queued.timestamp))
            .max();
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
        self.save_state(&state);
        drop(state);
        self.pending
            .lock()
            .once_queued
            .retain(|queued| !once.contains(queued));
    }
}
