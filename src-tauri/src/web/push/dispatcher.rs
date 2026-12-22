//! Host-side Web Push dispatcher: bounded queue, dedupe, permission coalescing,
//! per-device rate limiting, Retry-After / exponential retry, TTL enforcement,
//! and live registry / admin policy checks immediately before every send.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use parking_lot::Mutex;
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

use crate::web::auth::principal::{normalized_state_dir, RemoteAuth};
use crate::web::auth::registry::{Access, Approval, DeviceOrigin, DeviceRegistry};
use crate::web::host_policy::{self, RemotePolicy};

use super::events::{Event, Kind, Listener};
use super::payload;
use super::sender::{self, Outcome};
use super::subscriptions::{Stored, Subscription};
use super::vapid::VapidKey;
use super::Error;

pub const EVENT_TTL_MS: u64 = 5 * 60 * 1000;
pub const DEFAULT_MAX_QUEUE_LEN: usize = 256;
pub const DEFAULT_INITIAL_BACKOFF_MS: u64 = 1_000;
pub const DEFAULT_MAX_BACKOFF_MS: u64 = 60_000;
pub const DEFAULT_DEVICE_RATE_LIMIT: usize = 20;
pub const DEFAULT_DEVICE_RATE_WINDOW_MS: u64 = 60_000;
const MAX_SEEN_ENTRIES: usize = 4096;

/// Whether a push subscription's origin is one this host serves itself:
/// an advertised LAN, direct, or tunnel route, loopback on one of those
/// ports, or an operator allowlisted origin. The hosted relay app is not
/// one of these; answering from there is a later follow-up.
fn origin_served_by_host(dir: &Path, origin: &str) -> bool {
    let Ok(url) = url::Url::parse(origin) else {
        return false;
    };
    if !matches!(url.scheme(), "http" | "https") {
        return false;
    }
    let canon = url.origin().ascii_serialization();
    let routes = crate::web::auth::routes::current(dir);
    if routes.iter().any(|route| route.url.eq_ignore_ascii_case(&canon)) {
        return true;
    }
    let loopback = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "::1"));
    if loopback {
        let port = url.port_or_known_default();
        if routes.iter().any(|route| {
            url::Url::parse(&route.url)
                .ok()
                .and_then(|route| route.port_or_known_default())
                == port
        }) {
            return true;
        }
    }
    crate::web::origin::OriginPolicy::from_cli_or_env(None)
        .ok()
        .is_some_and(|policy| policy.contains(origin))
}

pub trait Clock: Send + Sync {
    fn now_ms(&self) -> u64;
}

pub struct SystemClock;

impl Clock for SystemClock {
    fn now_ms(&self) -> u64 {
        super::events::now()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct SendRequest {
    pub subscription_id: String,
    pub device_id: String,
    pub endpoint: String,
    pub p256dh: Vec<u8>,
    pub auth: Vec<u8>,
    pub payload: Vec<u8>,
    pub ttl_secs: u32,
}

impl std::fmt::Debug for SendRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SendRequest")
            .field("subscription_id", &self.subscription_id)
            .field("device_id", &self.device_id)
            .field("endpoint", &"[REDACTED]")
            .field("p256dh", &"[REDACTED]")
            .field("auth", &"[REDACTED]")
            .field("payload_len", &self.payload.len())
            .field("ttl_secs", &self.ttl_secs)
            .finish()
    }
}

#[async_trait::async_trait]
pub trait PushSender: Send + Sync {
    async fn send(&self, request: SendRequest) -> Result<Outcome, Error>;
}

pub struct HttpPushSender {
    storage_dir: PathBuf,
    subject: String,
    vapid: Mutex<Option<Arc<VapidKey>>>,
}

impl HttpPushSender {
    pub fn new(storage_dir: PathBuf) -> Self {
        let subject =
            std::env::var("TROUPE_VAPID_SUBJECT").unwrap_or_else(|_| "https://troupe.dev".into());
        Self {
            storage_dir,
            subject,
            vapid: Mutex::new(None),
        }
    }

    fn vapid_key(&self) -> Result<Arc<VapidKey>, Error> {
        let mut slot = self.vapid.lock();
        if let Some(key) = slot.as_ref() {
            return Ok(Arc::clone(key));
        }
        let loaded = Arc::new(VapidKey::load_or_create(&self.storage_dir, &self.subject)?);
        *slot = Some(Arc::clone(&loaded));
        Ok(loaded)
    }
}

#[async_trait::async_trait]
impl PushSender for HttpPushSender {
    async fn send(&self, request: SendRequest) -> Result<Outcome, Error> {
        let vapid = self.vapid_key()?;
        sender::send(
            &request.endpoint,
            &request.p256dh,
            &request.auth,
            &request.payload,
            &vapid,
            request.ttl_secs,
        )
        .await
    }
}

#[derive(Clone, Debug)]
pub struct DispatcherConfig {
    pub max_queue_len: usize,
    pub event_ttl_ms: u64,
    pub initial_backoff_ms: u64,
    pub max_backoff_ms: u64,
    pub device_rate_limit: usize,
    pub device_rate_window_ms: u64,
}

impl Default for DispatcherConfig {
    fn default() -> Self {
        Self {
            max_queue_len: DEFAULT_MAX_QUEUE_LEN,
            event_ttl_ms: EVENT_TTL_MS,
            initial_backoff_ms: DEFAULT_INITIAL_BACKOFF_MS,
            max_backoff_ms: DEFAULT_MAX_BACKOFF_MS,
            device_rate_limit: DEFAULT_DEVICE_RATE_LIMIT,
            device_rate_window_ms: DEFAULT_DEVICE_RATE_WINDOW_MS,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DispatcherStats {
    pub dropped_full: u64,
    pub dropped_expired: u64,
    pub dropped_revoked: u64,
    pub dropped_policy_off: u64,
    pub deduped: u64,
    pub collapsed: u64,
    pub rate_limited: u64,
    pub delivered: u64,
    pub gone_deleted: u64,
    pub retried: u64,
    pub failed: u64,
}

enum AuthSource {
    Direct(Arc<RemoteAuth>),
    LazyDir {
        dir: PathBuf,
        cached: Mutex<Option<Arc<RemoteAuth>>>,
    },
}

fn push_file_exists(dir: &Path) -> bool {
    std::fs::symlink_metadata(dir.join("remote").join("push.json")).is_ok()
}

impl AuthSource {
    fn resolve_if_subscriptions_exist(&self) -> Option<Arc<RemoteAuth>> {
        match self {
            Self::Direct(auth) => {
                if !push_file_exists(&auth.storage_dir) {
                    return None;
                }
                Some(Arc::clone(auth))
            }
            Self::LazyDir { dir, cached } => {
                if !push_file_exists(dir) {
                    return None;
                }
                let mut slot = cached.lock();
                if let Some(auth) = slot.as_ref() {
                    return Some(Arc::clone(auth));
                }
                let opened = RemoteAuth::shared(dir.clone()).ok()?;
                *slot = Some(Arc::clone(&opened));
                Some(opened)
            }
        }
    }

    fn resolve_open(&self) -> Option<Arc<RemoteAuth>> {
        match self {
            Self::Direct(auth) => Some(Arc::clone(auth)),
            Self::LazyDir { dir, cached } => {
                if let Some(auth) = cached.lock().as_ref() {
                    return Some(Arc::clone(auth));
                }
                RemoteAuth::shared_open(dir)
            }
        }
    }

    fn normalized_dir(&self) -> PathBuf {
        match self {
            Self::Direct(auth) => normalized_state_dir(&auth.storage_dir),
            Self::LazyDir { dir, .. } => normalized_state_dir(dir),
        }
    }
}

struct QueuedJob {
    enqueued_seq: u64,
    host_id: String,
    identity_generation: u64,
    subscription: Subscription,
    event: Event,
    expires_at: u64,
    next_attempt_at: u64,
    attempts: u32,
}

#[derive(Default)]
struct DispatcherState {
    next_seq: u64,
    queue: VecDeque<QueuedJob>,
    seen: HashMap<(String, String, String), u64>,
    device_sends: HashMap<String, VecDeque<u64>>,
    stats: DispatcherStats,
}

impl DispatcherState {
    fn insert_ordered(&mut self, job: QueuedJob, max_queue_len: usize) {
        if max_queue_len == 0 {
            self.stats.dropped_full += 1;
            return;
        }
        let pos = self
            .queue
            .iter()
            .position(|existing| existing.enqueued_seq > job.enqueued_seq)
            .unwrap_or(self.queue.len());
        self.queue.insert(pos, job);
        while self.queue.len() > max_queue_len {
            self.queue.pop_front();
            self.stats.dropped_full += 1;
            tracing::warn!(
                target: "termul::web::push",
                "push queue full; dropped oldest queued notification"
            );
        }
    }

    fn record_seen(&mut self, key: (String, String, String), expires_at: u64, now_ms: u64) {
        self.seen.retain(|_, exp| *exp > now_ms);
        if self.seen.len() >= MAX_SEEN_ENTRIES {
            if let Some(oldest_key) = self
                .seen
                .iter()
                .min_by_key(|(_, exp)| **exp)
                .map(|(k, _)| k.clone())
            {
                self.seen.remove(&oldest_key);
            }
        }
        self.seen.insert(key, expires_at);
    }

    fn prune_device_sends(&mut self, window_start: u64) {
        self.device_sends.retain(|_, sends| {
            while sends.front().is_some_and(|ts| *ts <= window_start) {
                sends.pop_front();
            }
            !sends.is_empty()
        });
    }
}

pub type PolicyFn = Arc<dyn Fn() -> RemotePolicy + Send + Sync>;

pub struct Dispatcher {
    auth: AuthSource,
    sender: Arc<dyn PushSender>,
    clock: Arc<dyn Clock>,
    policy: PolicyFn,
    config: DispatcherConfig,
    state: Mutex<DispatcherState>,
    notify: Notify,
}

fn device_is_eligible(
    registry: &DeviceRegistry,
    expected_host_id: &str,
    expected_generation: u64,
    device_id: &str,
    kind: Kind,
    excluded_device: Option<&str>,
) -> bool {
    if registry.host_id != expected_host_id || registry.identity_generation != expected_generation {
        return false;
    }
    if kind.is_device_notice() && excluded_device == Some(device_id) {
        return false;
    }
    registry.devices.iter().any(|device| {
        device.id == device_id
            && !device.revoked
            && device.approval == Approval::Approved
            && device.origin != DeviceOrigin::Compat
            && (!kind.is_device_notice() || device.access == Access::FullControl)
    })
}

impl Dispatcher {
    pub fn for_state_dir(dir: PathBuf) -> Arc<Self> {
        Arc::new(Self {
            sender: Arc::new(HttpPushSender::new(dir.clone())),
            auth: AuthSource::LazyDir {
                dir,
                cached: Mutex::new(None),
            },
            clock: Arc::new(SystemClock),
            policy: Arc::new(host_policy::current),
            config: DispatcherConfig::default(),
            state: Mutex::new(DispatcherState::default()),
            notify: Notify::new(),
        })
    }

    pub fn with_parts(
        auth: Arc<RemoteAuth>,
        sender: Arc<dyn PushSender>,
        clock: Arc<dyn Clock>,
        policy: PolicyFn,
        config: DispatcherConfig,
    ) -> Arc<Self> {
        Arc::new(Self {
            auth: AuthSource::Direct(auth),
            sender,
            clock,
            policy,
            config,
            state: Mutex::new(DispatcherState::default()),
            notify: Notify::new(),
        })
    }

    pub fn stats(&self) -> DispatcherStats {
        self.state.lock().stats
    }

    pub fn queue_len(&self) -> usize {
        self.state.lock().queue.len()
    }

    #[cfg(test)]
    pub(crate) fn device_sends_len(&self) -> usize {
        self.state.lock().device_sends.len()
    }

    #[cfg(test)]
    pub(crate) fn queued_chat_titles(&self) -> Vec<Option<String>> {
        self.state
            .lock()
            .queue
            .iter()
            .map(|job| job.event.chat_title.clone())
            .collect()
    }

    pub fn next_wakeup_ms(&self) -> Option<u64> {
        self.state
            .lock()
            .queue
            .iter()
            .map(|job| job.next_attempt_at)
            .min()
    }

    pub fn enqueue(&self, mut event: Event) {
        if let Some(dir) = event.state_dir.as_deref() {
            if normalized_state_dir(dir) != self.auth.normalized_dir() {
                return;
            }
        }
        if (self.policy)().is_off() {
            self.state.lock().stats.dropped_policy_off += 1;
            return;
        }
        let now_ms = self.clock.now_ms();
        let expires_at = event.created.saturating_add(self.config.event_ttl_ms);
        if now_ms >= expires_at {
            self.state.lock().stats.dropped_expired += 1;
            return;
        }
        let Some(auth) = self.auth.resolve_if_subscriptions_exist() else {
            return;
        };
        if event
            .host_id
            .as_deref()
            .is_some_and(|host_id| host_id != auth.host().id)
        {
            return;
        }

        let (host_id, generation, eligible) = {
            let registry = auth.registry.read();
            let host_id = auth.host().id.clone();
            let generation = auth.host().generation;
            if registry.identity_generation != generation || registry.host_id != host_id {
                return;
            }
            let stored = match Stored::load(&auth.storage_dir, generation) {
                Ok(stored) => stored,
                Err(_) => {
                    tracing::warn!(
                        target: "termul::web::push",
                        "push subscription storage unreadable; skipping event"
                    );
                    return;
                }
            };
            let eligible: Vec<Subscription> = stored
                .active_at(&registry, now_ms)
                .into_iter()
                .filter(|sub| {
                    device_is_eligible(
                        &registry,
                        &host_id,
                        generation,
                        &sub.device_id,
                        event.kind,
                        event.excluded_device.as_deref(),
                    )
                })
                .collect();
            (host_id, generation, eligible)
        };

        if eligible.is_empty() {
            return;
        }

        // Bound the title once before cloning into per-subscription jobs.
        event.chat_title = event
            .chat_title
            .as_deref()
            .and_then(payload::sanitize_title);

        let mut queued_any = false;
        {
            let mut state = self.state.lock();
            state.seen.retain(|_, exp| *exp > now_ms);
            state.prune_device_sends(now_ms.saturating_sub(self.config.device_rate_window_ms));
            let mut admitted_devices = HashSet::new();
            let mut skipped_devices = HashSet::new();

            for sub in eligible {
                if skipped_devices.contains(&sub.device_id) {
                    continue;
                }
                if !admitted_devices.contains(&sub.device_id) {
                    let key = (host_id.clone(), event.id.clone(), sub.device_id.clone());
                    if state.seen.contains_key(&key) {
                        state.stats.deduped += 1;
                        skipped_devices.insert(sub.device_id);
                        continue;
                    }
                    state.record_seen(key, expires_at, now_ms);
                    admitted_devices.insert(sub.device_id.clone());
                }

                if event.kind == Kind::PermissionNeeded && event.chat.is_some() {
                    if let Some(existing) = state.queue.iter_mut().find(|job| {
                        job.event.kind == Kind::PermissionNeeded
                            && job.subscription.id == sub.id
                            && job.event.chat == event.chat
                    }) {
                        existing.event = event.clone();
                        existing.subscription = sub;
                        existing.expires_at = expires_at;
                        state.stats.collapsed += 1;
                        queued_any = true;
                        continue;
                    }
                }

                state.next_seq = state.next_seq.saturating_add(1);
                let seq = state.next_seq;
                let job = QueuedJob {
                    enqueued_seq: seq,
                    host_id: host_id.clone(),
                    identity_generation: generation,
                    subscription: sub,
                    event: event.clone(),
                    expires_at,
                    next_attempt_at: now_ms,
                    attempts: 0,
                };
                state.insert_ordered(job, self.config.max_queue_len);
                queued_any = true;
            }
        }

        if queued_any {
            self.notify.notify_one();
        }
    }

    pub fn cancel_device(&self, host_id: &str, device_id: &str) {
        let mut state = self.state.lock();
        let before = state.queue.len();
        state
            .queue
            .retain(|job| !(job.host_id == host_id && job.subscription.device_id == device_id));
        let removed = before.saturating_sub(state.queue.len()) as u64;
        if removed > 0 {
            state.stats.dropped_revoked += removed;
            tracing::info!(
                target: "termul::web::push",
                removed,
                "cancelled queued push notifications for revoked device"
            );
        }
        state.device_sends.remove(device_id);
    }

    fn backoff_ms(&self, attempt: u32) -> u64 {
        let shift = attempt.min(16);
        self.config
            .initial_backoff_ms
            .saturating_mul(1u64 << shift)
            .min(self.config.max_backoff_ms)
            .max(1)
    }

    fn live_subscription(
        auth: &RemoteAuth,
        job: &QueuedJob,
        now_ms: u64,
    ) -> Option<Subscription> {
        let registry = auth.registry.read();
        if auth.host().id != job.host_id
            || auth.host().generation != job.identity_generation
            || !device_is_eligible(
                &registry,
                &job.host_id,
                job.identity_generation,
                &job.subscription.device_id,
                job.event.kind,
                job.event.excluded_device.as_deref(),
            )
        {
            return None;
        }
        Stored::load(&auth.storage_dir, job.identity_generation)
            .ok()
            .and_then(|stored| {
                stored
                    .active_at(&registry, now_ms)
                    .into_iter()
                    .find(|sub| {
                        sub.id == job.subscription.id && sub.device_id == job.subscription.device_id
                    })
            })
    }

    fn requeue_retry(
        &self,
        auth: &RemoteAuth,
        mut job: QueuedJob,
        next_attempt_at: u64,
        now_ms: u64,
    ) {
        if next_attempt_at >= job.expires_at {
            self.state.lock().stats.dropped_expired += 1;
            return;
        }
        if (self.policy)().is_off() {
            self.state.lock().stats.dropped_policy_off += 1;
            return;
        }
        let Some(live_sub) = Self::live_subscription(auth, &job, now_ms) else {
            self.state.lock().stats.dropped_revoked += 1;
            return;
        };
        job.subscription = live_sub;
        let mut state = self.state.lock();
        if job.event.kind == Kind::PermissionNeeded && job.event.chat.is_some() {
            let superseded = state.queue.iter().any(|existing| {
                existing.event.kind == Kind::PermissionNeeded
                    && existing.subscription.id == job.subscription.id
                    && existing.event.chat == job.event.chat
                    && existing.enqueued_seq > job.enqueued_seq
            });
            if superseded {
                state.stats.collapsed += 1;
                return;
            }
        }
        job.attempts = job.attempts.saturating_add(1);
        job.next_attempt_at = next_attempt_at;
        state.stats.retried += 1;
        state.insert_ordered(job, self.config.max_queue_len);
    }

    /// Process every queued notification whose scheduled attempt time is at or
    /// before the current clock. Returns the number of sender attempts made.
    pub async fn process_due(&self) -> usize {
        let mut attempts = 0usize;
        loop {
            let now_ms = self.clock.now_ms();
            let mut job = {
                let mut state = self.state.lock();
                state.prune_device_sends(now_ms.saturating_sub(self.config.device_rate_window_ms));
                let Some(idx) = state
                    .queue
                    .iter()
                    .position(|entry| entry.next_attempt_at <= now_ms)
                else {
                    break;
                };
                state.queue.remove(idx).expect("checked index")
            };

            if now_ms >= job.expires_at {
                self.state.lock().stats.dropped_expired += 1;
                continue;
            }
            let remote_policy = (self.policy)();
            if remote_policy.is_off() {
                self.state.lock().stats.dropped_policy_off += 1;
                continue;
            }

            let Some(auth) = self.auth.resolve_open() else {
                self.state.lock().stats.dropped_revoked += 1;
                continue;
            };
            let Some(live_sub) = Self::live_subscription(&auth, &job, now_ms) else {
                self.state.lock().stats.dropped_revoked += 1;
                continue;
            };
            job.subscription = live_sub;

            let rate_deferred_to = {
                let mut state = self.state.lock();
                if self.config.device_rate_limit > 0 {
                    let window_start = now_ms.saturating_sub(self.config.device_rate_window_ms);
                    state.prune_device_sends(window_start);
                    let limited_earliest = state
                        .device_sends
                        .get(&job.subscription.device_id)
                        .filter(|sends| sends.len() >= self.config.device_rate_limit)
                        .map(|sends| sends.front().copied().unwrap_or(now_ms));
                    if let Some(earliest) = limited_earliest {
                        let retry_at = earliest
                            .saturating_add(self.config.device_rate_window_ms)
                            .max(now_ms.saturating_add(1));
                        state.stats.rate_limited += 1;
                        Some(retry_at)
                    } else {
                        state
                            .device_sends
                            .entry(job.subscription.device_id.clone())
                            .or_default()
                            .push_back(now_ms);
                        None
                    }
                } else {
                    None
                }
            };
            if let Some(retry_at) = rate_deferred_to {
                let mut state = self.state.lock();
                if retry_at >= job.expires_at {
                    state.stats.dropped_expired += 1;
                } else {
                    job.next_attempt_at = retry_at;
                    state.insert_ordered(job, self.config.max_queue_len);
                }
                continue;
            }

            let answer_token = if job.event.kind == Kind::PermissionNeeded {
                job.event
                    .permission
                    .as_ref()
                    .and_then(|permission| {
                        let device = auth.device(&job.subscription.device_id)?;
                        if !device.may_approve() || remote_policy.forces_view_only() {
                            return None;
                        }
                        // Host tickets are not answered by this endpoint, and a
                        // service worker can only post the action to an origin
                        // this host serves. The hosted relay origin is a follow-up.
                        if crate::web::permissions::PermissionRendezvous::is_host_ticket(&job.event.id)
                            || !origin_served_by_host(auth.dir(), &job.subscription.origin)
                        {
                            return None;
                        }
                        match auth.push_answers.mint_at(
                            &job.host_id,
                            &job.event.id,
                            &job.subscription.device_id,
                            permission.allow_once.as_deref()?,
                            permission.reject_once.as_deref(),
                            now_ms,
                        ) {
                            Ok(token) => Some(token),
                            Err(_) => {
                                tracing::warn!(
                                    target: "termul::web::push",
                                    "push answer token unavailable; sending without actions"
                                );
                                None
                            }
                        }
                    })
            } else {
                None
            };
            let encoded = match payload::encode_with_answer(
                &job.host_id,
                &job.event,
                job.subscription.hide_content,
                answer_token,
            ) {
                Ok(bytes) => bytes,
                Err(code) => {
                    tracing::warn!(target: "termul::web::push", code, "failed to encode push payload");
                    self.state.lock().stats.failed += 1;
                    continue;
                }
            };
            let (Ok(p256dh), Ok(auth_secret)) = (
                B64.decode(&job.subscription.p256dh),
                B64.decode(&job.subscription.auth),
            ) else {
                tracing::warn!(target: "termul::web::push", "corrupt push subscription keys");
                self.state.lock().stats.failed += 1;
                continue;
            };
            let ttl_secs = ((job.expires_at.saturating_sub(now_ms)) / 1000).clamp(1, 300) as u32;
            let request = SendRequest {
                subscription_id: job.subscription.id.clone(),
                device_id: job.subscription.device_id.clone(),
                endpoint: job.subscription.endpoint.clone(),
                p256dh,
                auth: auth_secret,
                payload: encoded,
                ttl_secs,
            };

            let outcome = self.sender.send(request).await;
            attempts += 1;
            let after_ms = self.clock.now_ms();

            match outcome {
                Ok(Outcome::Delivered) => {
                    self.state.lock().stats.delivered += 1;
                }
                Ok(Outcome::Gone) => {
                    let removed = auth.push.lock().remove_gone(&auth, &job.subscription.id);
                    let mut state = self.state.lock();
                    match removed {
                        Ok(true) => state.stats.gone_deleted += 1,
                        Ok(false) => {}
                        Err(_) => {
                            tracing::warn!(
                                target: "termul::web::push",
                                "failed to remove 404/410 push subscription"
                            );
                            state.stats.failed += 1;
                        }
                    }
                    state
                        .queue
                        .retain(|pending| pending.subscription.id != job.subscription.id);
                }
                Ok(Outcome::RetryAfter(delay)) => {
                    let delay_ms = delay.as_millis().min(u64::MAX as u128) as u64;
                    let step_ms = if delay_ms == 0 {
                        self.backoff_ms(job.attempts)
                    } else {
                        delay_ms
                    };
                    let next_attempt_at = after_ms.saturating_add(step_ms);
                    self.requeue_retry(&auth, job, next_attempt_at, after_ms);
                }
                Ok(Outcome::Rejected(500..=599)) => {
                    let next_attempt_at = after_ms.saturating_add(self.backoff_ms(job.attempts));
                    self.requeue_retry(&auth, job, next_attempt_at, after_ms);
                }
                Ok(Outcome::Rejected(code)) => {
                    tracing::warn!(
                        target: "termul::web::push",
                        status = code,
                        "push service permanently rejected notification"
                    );
                    self.state.lock().stats.failed += 1;
                }
                Err(_) => {
                    tracing::warn!(
                        target: "termul::web::push",
                        "push transport error; scheduling retry"
                    );
                    let next_attempt_at = after_ms.saturating_add(self.backoff_ms(job.attempts));
                    self.requeue_retry(&auth, job, next_attempt_at, after_ms);
                }
            }
        }
        attempts
    }

    /// Background worker loop: sleeps with zero polling when idle and exits
    /// immediately when `cancel` fires.
    pub async fn run(self: Arc<Self>, cancel: CancellationToken) {
        loop {
            if cancel.is_cancelled() {
                break;
            }
            tokio::select! {
                () = cancel.cancelled() => break,
                _ = self.process_due() => {}
            }
            if cancel.is_cancelled() {
                break;
            }
            match self.next_wakeup_ms() {
                Some(target_ms) => {
                    let now_ms = self.clock.now_ms();
                    let wait = Duration::from_millis(target_ms.saturating_sub(now_ms));
                    tokio::select! {
                        () = cancel.cancelled() => break,
                        () = self.notify.notified() => {}
                        () = tokio::time::sleep(wait) => {}
                    }
                }
                None => {
                    tokio::select! {
                        () = cancel.cancelled() => break,
                        () = self.notify.notified() => {}
                    }
                }
            }
        }
        tracing::info!(target: "termul::web::push", "push dispatcher stopped");
    }
}

impl Listener for Dispatcher {
    fn event(&self, event: Event) {
        self.enqueue(event);
    }

    fn device_revoked(&self, host_id: &str, device_id: &str) {
        self.cancel_device(host_id, device_id);
    }
}
