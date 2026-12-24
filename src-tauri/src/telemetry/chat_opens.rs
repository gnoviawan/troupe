//! How long chats took to show, as one count a day for each client and range
//! of times.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::catalog::TelemetryEvent;
use super::client::ClientKind;
use super::daily::DailyTotals;
use super::Telemetry;

pub const FILE: &str = "chat_opens.json";
pub const MAX_CHAT_OPENS: usize = 50;

/// Where each bucket after the first one starts. 100 ms still feels instant
/// and 1 s breaks the flow. Most opens take 200 to 1000 ms, so the steps are
/// finer there. Counts are added up across versions, so a new edge needs new
/// property names and a new [`FILE`].
const EDGES_MS: [f64; 7] = [100.0, 200.0, 400.0, 700.0, 1_000.0, 2_000.0, 5_000.0];

/// The property of each bucket. A time equal to an edge is in the upper one.
pub const BUCKETS: [&str; EDGES_MS.len() + 1] = [
    "opens_0_100ms",
    "opens_100_200ms",
    "opens_200_400ms",
    "opens_400_700ms",
    "opens_700_1000ms",
    "opens_1000_2000ms",
    "opens_2000_5000ms",
    "opens_5000ms_up",
];

/// More than a person opens in a day. It keeps a client that reports in a loop
/// from outweighing every other install.
pub const MAX_PER_BUCKET: u32 = 1_000;

/// How long each chat a client opened took to show, several to a request.
#[derive(Debug, Clone, PartialEq, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChatsOpenedReport {
    pub client: ClientKind,
    pub latencies_ms: Vec<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatOpens {
    pub client: ClientKind,
    /// One count for each of [`BUCKETS`].
    pub opens: [u32; BUCKETS.len()],
}

impl ChatOpens {
    pub fn none(client: ClientKind) -> Self {
        Self {
            client,
            opens: [0; BUCKETS.len()],
        }
    }

    pub(super) fn add(&mut self, latency_ms: f64) {
        let bucket = EDGES_MS.iter().filter(|edge| latency_ms >= **edge).count();
        let count = &mut self.opens[bucket];
        *count = count.saturating_add(1).min(MAX_PER_BUCKET);
    }

    pub fn properties(&self) -> Map<String, Value> {
        let mut props = Map::new();
        props.insert("client".into(), self.client.as_str().into());
        for (bucket, count) in BUCKETS.iter().zip(self.opens) {
            props.insert((*bucket).into(), count.into());
        }
        props
    }
}

impl DailyTotals for ChatOpens {
    const FILE: &'static str = FILE;

    fn key(&self) -> String {
        self.client.as_str().into()
    }

    fn event(&self) -> TelemetryEvent {
        TelemetryEvent::ChatOpensDaily(*self)
    }
}

impl Telemetry {
    /// Counts the opens under the day the report arrived. Writes to disk.
    pub fn count_chat_opens(&self, report: &ChatsOpenedReport, now: DateTime<Utc>) {
        let counted = !report.latencies_ms.is_empty()
            && self.count_today(&self.chat_opens, now, |log, today| {
                let opens = log.row(today, ChatOpens::none(report.client));
                for &latency_ms in report.latencies_ms.iter().take(MAX_CHAT_OPENS) {
                    opens.add(latency_ms);
                }
            });
        if counted {
            self.chat_opens.save(&self.dir);
        }
    }
}
