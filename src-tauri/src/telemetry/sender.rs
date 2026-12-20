//! The wire: PostHog `/batch` bodies posted to our ingest Worker, plus the
//! rate controls applied before an event is queued.

use std::collections::HashMap;
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use uuid::Uuid;

use super::catalog::{EventSpec, TelemetryEvent, Tier};
use super::state::InstallId;

pub const DEFAULT_ENDPOINT: &str = "https://t.usetroupe.dev/batch";
pub const ENDPOINT_ENV: &str = "TROUPE_TELEMETRY_ENDPOINT";
pub const SEND_TIMEOUT: Duration = Duration::from_secs(10);
pub const BATCH_INTERVAL: Duration = Duration::from_secs(60);
/// A queue this long flushes before the interval ends.
pub const BATCH_FLUSH_AT: usize = 20;
/// The ingest refuses larger batches.
pub const BATCH_MAX: usize = 50;
pub const PER_NAME_PER_MINUTE: u32 = 30;
pub const PER_RUN: u32 = 1_000;

/// One event waiting to be sent, with its stable `uuid`.
#[derive(Debug, Clone, PartialEq)]
pub struct Queued {
    pub uuid: Uuid,
    pub timestamp: DateTime<Utc>,
    pub distinct_id: String,
    pub event: TelemetryEvent,
}

impl Queued {
    /// Anonymous events get a fresh random `distinct_id` per send, so pings
    /// cannot be joined to each other or to the install id.
    pub fn new(event: TelemetryEvent, install_id: InstallId, now: DateTime<Utc>) -> Self {
        let distinct_id = match event.tier() {
            Tier::Anonymous => Uuid::new_v4().to_string(),
            Tier::Usage | Tier::Errors => install_id.to_wire(),
        };
        Self {
            uuid: Uuid::new_v4(),
            timestamp: now,
            distinct_id,
            event,
        }
    }

    fn to_wire(&self) -> Value {
        json!({
            "event": self.event.name(),
            "uuid": self.uuid.to_string(),
            "distinct_id": self.distinct_id,
            "timestamp": self.timestamp.to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            "properties": self.event.properties(),
        })
    }
}

pub fn batch_body(events: &[Queued]) -> Vec<u8> {
    let batch: Vec<Value> = events.iter().map(Queued::to_wire).collect();
    serde_json::to_vec(&json!({ "batch": batch })).unwrap_or_default()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendOutcome {
    Delivered,
    /// Keep the batch and try again later.
    Retry(String),
    /// The ingest refused the batch; resending cannot help.
    Drop(String),
}

/// 2xx delivers; 408, 429 and 5xx retry; any other status drops.
pub fn classify_status(status: u16) -> SendOutcome {
    match status {
        200..=299 => SendOutcome::Delivered,
        408 | 429 | 500..=599 => SendOutcome::Retry(format!("HTTP {status}")),
        _ => SendOutcome::Drop(format!("HTTP {status}")),
    }
}

pub struct Transport {
    client: reqwest::Client,
    endpoint: String,
}

impl Transport {
    pub fn new(endpoint: impl Into<String>) -> Self {
        let client = reqwest::Client::builder()
            .user_agent("Troupe-Telemetry")
            .timeout(SEND_TIMEOUT)
            .build()
            .unwrap_or_default();
        Self {
            client,
            endpoint: endpoint.into(),
        }
    }

    /// `TROUPE_TELEMETRY_ENDPOINT`, else the production Worker.
    pub fn from_env() -> Self {
        let endpoint = std::env::var(ENDPOINT_ENV)
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| DEFAULT_ENDPOINT.to_string());
        Self::new(endpoint)
    }

    pub async fn post(&self, body: &[u8]) -> SendOutcome {
        let result = self
            .client
            .post(&self.endpoint)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(body.to_vec())
            .send()
            .await;
        let outcome = match result {
            Ok(response) => classify_status(response.status().as_u16()),
            Err(error) if error.is_timeout() => SendOutcome::Retry(format!(
                "timed out after {}s",
                SEND_TIMEOUT.as_secs()
            )),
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

/// Burst caps: per event name per minute, and per process run. Milestones
/// bypass both.
#[derive(Debug, Default)]
pub struct Limiter {
    per_name: HashMap<&'static str, (u64, u32)>,
    total: u32,
}

impl Limiter {
    pub fn admit(&mut self, spec: &EventSpec, now_secs: u64) -> bool {
        if spec.milestone {
            return true;
        }
        if self.total >= PER_RUN {
            return false;
        }
        let minute = now_secs / 60;
        let slot = self.per_name.entry(spec.name).or_insert((minute, 0));
        if slot.0 != minute {
            *slot = (minute, 0);
        }
        if slot.1 >= PER_NAME_PER_MINUTE {
            return false;
        }
        slot.1 += 1;
        self.total += 1;
        true
    }
}

/// Keep an event with probability `rate`. Milestones are never sampled.
pub fn sampled(spec: &EventSpec) -> bool {
    if spec.milestone || spec.sample_rate >= 1.0 {
        return true;
    }
    let roll = (Uuid::new_v4().as_u128() >> 64) as f64 / u64::MAX as f64;
    roll < spec.sample_rate
}

/// Spool retry delay: doubles from the batch interval up to an hour.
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

    /// The delay before the next attempt; each call doubles the next one.
    pub fn next_delay(&mut self) -> Duration {
        let delay = self.delay;
        self.delay = (self.delay * 2).min(Self::MAX);
        delay
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}
