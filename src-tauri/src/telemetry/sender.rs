use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use tokio::sync::Notify;
use uuid::Uuid;

use super::catalog::{EventSpec, TelemetryEvent, Tier};
use super::program::Program;
use super::state::InstallId;

pub const DEFAULT_ENDPOINT: &str = "https://t.usetroupe.dev/batch";
pub const ENDPOINT_ENV: &str = "TROUPE_TELEMETRY_ENDPOINT";
pub const SEND_TIMEOUT: Duration = Duration::from_secs(10);
pub const BATCH_INTERVAL: Duration = Duration::from_secs(60);
pub const BATCH_FLUSH_AT: usize = 20;
pub const BATCH_MAX: usize = 50;
/// Under the ingest Worker's 256 KB body cap, with room for the envelope.
pub const BATCH_MAX_BYTES: usize = 192 * 1024;
pub const PER_NAME_PER_MINUTE: u32 = 30;
pub const PER_NAME_PER_RUN: u32 = 1_000;

#[derive(Debug, Clone, PartialEq)]
pub struct Queued {
    pub uuid: Uuid,
    pub timestamp: DateTime<Utc>,
    pub distinct_id: String,
    pub event: TelemetryEvent,
    pub program: Program,
}

impl Queued {
    pub fn new(event: TelemetryEvent, install_id: InstallId, now: DateTime<Utc>) -> Self {
        let distinct_id = match event.tier() {
            Tier::Anonymous | Tier::Website => Uuid::new_v4().to_string(),
            Tier::Usage | Tier::Errors => install_id.to_wire(),
        };
        Self {
            uuid: Uuid::new_v4(),
            timestamp: now,
            distinct_id,
            event,
            program: Program::default(),
        }
    }

    /// False for an event recorded under an install ID that was reset since.
    /// The ping carries no install ID, so a reset never makes it stale.
    pub fn is_current(&self, install_id: InstallId) -> bool {
        matches!(self.event.tier(), Tier::Anonymous | Tier::Website)
            || self.distinct_id == install_id.to_wire()
    }

    pub fn to_wire(&self) -> Value {
        let mut properties = self.event.properties();
        self.program.add_to(&mut properties, self.event.spec());
        json!({
            "event": self.event.name(),
            "uuid": self.uuid.to_string(),
            "distinct_id": self.distinct_id,
            "timestamp": self.timestamp.to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            "properties": properties,
        })
    }
}

/// Takes the next batch off the front of `queue`: at most [`BATCH_MAX`]
/// events and [`BATCH_MAX_BYTES`], but always at least one event.
pub fn take_batch(queue: &mut Vec<Queued>) -> Vec<Queued> {
    let mut bytes = 0;
    let mut take = 0;
    for queued in queue.iter().take(BATCH_MAX) {
        let size = serde_json::to_vec(&queued.to_wire()).map_or(0, |wire| wire.len() + 1);
        if take > 0 && bytes + size > BATCH_MAX_BYTES {
            break;
        }
        bytes += size;
        take += 1;
    }
    queue.drain(..take).collect()
}

pub fn batch_body(events: &[Queued]) -> Vec<u8> {
    let batch: Vec<Value> = events.iter().map(Queued::to_wire).collect();
    serde_json::to_vec(&json!({ "batch": batch })).unwrap_or_default()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendOutcome {
    Delivered,
    Retry(String),
    Drop(String),
    /// Consent left nothing to send.
    Withheld,
}

pub fn classify_status(status: u16) -> SendOutcome {
    match status {
        200..=299 => SendOutcome::Delivered,
        500..=599 => SendOutcome::Retry(format!("HTTP {status}")),
        _ => SendOutcome::Drop(format!("HTTP {status}")),
    }
}

pub struct Transport {
    client: reqwest::Client,
    endpoint: String,
    withdrawn: Arc<Notify>,
}

impl Transport {
    /// Fails rather than fall back to a client without [`SEND_TIMEOUT`].
    pub fn new(endpoint: impl Into<String>) -> reqwest::Result<Self> {
        let client = reqwest::Client::builder()
            .user_agent("Troupe-Telemetry")
            .timeout(SEND_TIMEOUT)
            .build()?;
        Ok(Self {
            client,
            endpoint: endpoint.into(),
            withdrawn: Arc::default(),
        })
    }

    /// `withdrawn` wakes a [`Self::post`] whose consent may be gone.
    pub fn stopped_by(mut self, withdrawn: Arc<Notify>) -> Self {
        self.withdrawn = withdrawn;
        self
    }

    pub fn from_env() -> reqwest::Result<Self> {
        let endpoint = std::env::var(ENDPOINT_ENV)
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| DEFAULT_ENDPOINT.to_string());
        Self::new(endpoint)
    }

    /// `body` holds what may leave under the consent in force now, `None` for
    /// nothing. It is asked right before the request, and again when consent
    /// is withdrawn before the reply: connecting can take seconds, and a
    /// request that is not on the wire by then must not go. Events keep their
    /// uuid, so asking the ingest twice does not count them twice.
    pub async fn post(&self, mut body: impl FnMut() -> Option<Vec<u8>>) -> SendOutcome {
        loop {
            // Created before `body` runs, so no withdrawal falls in between.
            let withdrawn = self.withdrawn.notified();
            let Some(body) = body() else {
                return SendOutcome::Withheld;
            };
            tokio::select! {
                biased;
                () = withdrawn => {}
                outcome = self.send(&body) => return outcome,
            }
        }
    }

    async fn send(&self, body: &[u8]) -> SendOutcome {
        let result = self
            .client
            .post(&self.endpoint)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(body.to_vec())
            .send()
            .await;
        let outcome = match result {
            Ok(response) => classify_status(response.status().as_u16()),
            Err(error) if error.is_timeout() => {
                SendOutcome::Retry(format!("timed out after {}s", SEND_TIMEOUT.as_secs()))
            }
            Err(error) => SendOutcome::Retry(format!("request failed: {error}")),
        };
        if outcome == SendOutcome::Delivered {
            tracing::debug!(
                target: "telemetry",
                payload = %String::from_utf8_lossy(body),
                "sent"
            );
        }
        outcome
    }
}

#[derive(Debug, Default)]
pub struct Limiter {
    per_name: HashMap<&'static str, Admitted>,
}

#[derive(Debug, Default)]
struct Admitted {
    minute: u64,
    in_minute: u32,
    in_run: u32,
}

impl Limiter {
    /// Counts each name on its own, so an event that is sent often cannot use
    /// up the room of error reports.
    pub fn admit(&mut self, spec: &EventSpec, now_secs: u64) -> bool {
        if spec.milestone {
            return true;
        }
        let minute = now_secs / 60;
        let admitted = self.per_name.entry(spec.name).or_default();
        if admitted.minute != minute {
            admitted.minute = minute;
            admitted.in_minute = 0;
        }
        if admitted.in_minute >= PER_NAME_PER_MINUTE || admitted.in_run >= PER_NAME_PER_RUN {
            return false;
        }
        admitted.in_minute += 1;
        admitted.in_run += 1;
        true
    }
}

pub fn sampled(spec: &EventSpec) -> bool {
    if spec.milestone || spec.sample_rate >= 1.0 {
        return true;
    }
    let roll = (Uuid::new_v4().as_u128() >> 64) as f64 / u64::MAX as f64;
    roll < spec.sample_rate
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Backoff {
    delay: Duration,
}

impl Default for Backoff {
    fn default() -> Self {
        Self {
            delay: BATCH_INTERVAL,
        }
    }
}

impl Backoff {
    pub const MAX: Duration = Duration::from_secs(3600);

    pub fn next_delay(&mut self) -> Duration {
        let delay = self.delay;
        self.delay = (self.delay * 2).min(Self::MAX);
        delay
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}
