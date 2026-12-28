//! How long chats took to show, as one count a day for each client, build and
//! range of times.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::catalog::TelemetryEvent;
use super::client::ClientKind;
use super::daily::{DailyTotals, DayLog};
use super::program::{ClientBuild, Program};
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

/// More than a person opens in a day. It limits how much one install can weigh:
/// a client that reports in a loop still counts like many installs.
pub const MAX_PER_BUCKET: u32 = 1_000;

/// How many builds of one client a day keeps apart, more than one install
/// updates to. A client names its own version, so without a limit it could
/// start any number of rows. The opens of a further build count without a
/// build.
pub const MAX_BUILDS: usize = 8;

/// How long each chat a client opened took to show, several to a request.
#[derive(Debug, Clone, PartialEq, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChatsOpenedReport {
    pub client: ClientKind,
    pub latencies_ms: Vec<f64>,
    /// The version of the app, from an app that is no page of this host.
    #[serde(default)]
    pub version: Option<String>,
    /// The operating system of the app, as Rust names it.
    #[serde(default)]
    pub os: Option<String>,
    /// How long ago this host served the page that reports.
    #[serde(default)]
    pub page_age_ms: Option<f64>,
}

impl ChatsOpenedReport {
    fn build(&self) -> ClientBuild<'_> {
        ClientBuild {
            version: self.version.as_deref(),
            os: self.os.as_deref(),
            page_age_ms: self.page_age_ms,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatOpens {
    pub client: ClientKind,
    /// Absent in a file from before builds were kept apart.
    #[serde(default)]
    pub program: Program,
    /// One count for each of [`BUCKETS`].
    pub opens: [u32; BUCKETS.len()],
}

impl ChatOpens {
    pub fn none(client: ClientKind, program: Program) -> Self {
        Self {
            client,
            program,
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
        format!("{}:{}", self.client.as_str(), self.program.key())
    }

    fn event(&self) -> TelemetryEvent {
        TelemetryEvent::ChatOpensDaily(self.clone())
    }
}

/// `program`, or no build when the day already has [`MAX_BUILDS`] others.
fn admitted(log: &DayLog<ChatOpens>, day: i64, client: ClientKind, program: Program) -> Program {
    let builds: Vec<&Program> = log
        .days
        .iter()
        .filter(|row| row.day == day && row.usage.client == client)
        .map(|row| &row.usage.program)
        .filter(|build| **build != Program::default())
        .collect();
    if builds.len() < MAX_BUILDS || builds.iter().any(|build| **build == program) {
        program
    } else {
        Program::default()
    }
}

impl Telemetry {
    /// Counts the opens under the day the report arrived. Writes to disk.
    pub fn count_chat_opens(&self, report: &ChatsOpenedReport, now: DateTime<Utc>) {
        let program = self.program_of(Some(report.client), &report.build());
        let counted = !report.latencies_ms.is_empty()
            && self.count_today(&self.chat_opens, now, |log, today| {
                let program = admitted(log, today, report.client, program);
                let opens = log.row(today, ChatOpens::none(report.client, program));
                for &latency_ms in report.latencies_ms.iter().take(MAX_CHAT_OPENS) {
                    opens.add(latency_ms);
                }
            });
        if counted {
            self.chat_opens.save(&self.dir);
        }
    }
}
