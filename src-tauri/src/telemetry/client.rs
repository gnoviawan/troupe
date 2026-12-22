//! What the app windows and browsers report to their host.

use chrono::{DateTime, Duration, Utc};
use serde::Deserialize;
use uuid::Uuid;

use super::catalog::{wire_enum, TelemetryEvent, Tier};
use super::crash;
use super::exception::{self, ExceptionReport, FrontendError};
use super::program::{ClientBuild, Program};
use super::state::TelemetryState;
use super::Telemetry;

wire_enum!(
    #[derive(serde::Deserialize, schemars::JsonSchema)]
    #[serde(rename_all = "kebab-case")]
    ClientKind {
        ReactWeb => "react-web",
        ReactDesktop => "react-desktop",
        RuneWeb => "rune-web",
        RuneDesktop => "rune-desktop",
    }
);

/// A report the client made earlier, such as a crash from before it closed.
/// The client sends an age because its clock can differ from the host's.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Occurrence {
    /// Chosen by the client, so a report that arrives twice is one event.
    pub id: Uuid,
    pub at: DateTime<Utc>,
}

/// The step back of a client's clock that still reads as "now".
const MAX_CLOCK_STEP_MS: f64 = 1_000.0;

impl Occurrence {
    /// A clearly negative age gives a time ahead of `now`, which
    /// [`Self::may_be_sent`] refuses: the client's clock was set back, so
    /// nobody knows whether the report is older than the user's choice.
    pub fn parse(id: Option<&str>, age_ms: Option<f64>, now: DateTime<Utc>) -> Option<Self> {
        let id = Uuid::parse_str(id?).ok()?;
        let age_ms = match age_ms? {
            step if (-MAX_CLOCK_STEP_MS..0.0).contains(&step) => 0.0,
            age => age,
        };
        let age = Duration::try_milliseconds(age_ms as i64)?;
        let at = now.checked_sub_signed(age)?;
        Some(Self { id, at })
    }

    /// A crash from before error reports were turned on was never covered by
    /// that choice.
    pub(super) fn may_be_sent(&self, state: &TelemetryState, now: DateTime<Utc>) -> bool {
        let fresh = (now - self.at)
            .to_std()
            .is_ok_and(|age| age <= crash::MAX_AGE);
        fresh
            && state
                .errors_granted_at_ms
                .is_some_and(|granted| self.at.timestamp_millis() >= granted)
    }
}

const LATENCY_STEP_MS: f64 = 50.0;
/// A slower open says that the computer slept or the host was away.
const MAX_LATENCY_MS: f64 = 60_000.0;
pub const MAX_CHAT_OPENS: usize = 50;

fn latency_step(latency_ms: f64) -> u32 {
    let steps = (latency_ms.clamp(0.0, MAX_LATENCY_MS) / LATENCY_STEP_MS).round();
    (steps * LATENCY_STEP_MS) as u32
}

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
    pub fn events(&self) -> impl Iterator<Item = TelemetryEvent> + '_ {
        self.latencies_ms
            .iter()
            .take(MAX_CHAT_OPENS)
            .map(|&latency| TelemetryEvent::ChatOpened {
                latency_ms: latency_step(latency),
                client: self.client,
            })
    }

    fn build(&self) -> ClientBuild<'_> {
        ClientBuild {
            version: self.version.as_deref(),
            os: self.os.as_deref(),
            page_age_ms: self.page_age_ms,
        }
    }
}

impl Telemetry {
    fn program_of(&self, client: Option<ClientKind>, build: &ClientBuild<'_>) -> Program {
        build.program(client, self.program(), super::uptime())
    }

    pub fn record_chats_opened(&self, report: &ChatsOpenedReport) {
        let program = self.program_of(Some(report.client), &report.build());
        for event in report.events() {
            self.record_about(program.clone(), event, None);
        }
    }

    /// Scrubbing is skipped while error reports are off.
    pub fn record_frontend(
        &self,
        error: &FrontendError<'_>,
        occurrence: Option<Occurrence>,
    ) -> bool {
        self.allows(Tier::Errors)
            && ExceptionReport::frontend(error, exception::source_maps_uploaded())
                .is_some_and(|report| {
                    // A stored crash without its age could be from any time.
                    (occurrence.is_some() || !report.is_panic())
                        && self.record_about(
                            self.program_of(error.client, &error.build),
                            TelemetryEvent::Exception(report),
                            occurrence,
                        )
                })
    }
}

pub fn record_frontend(error: &FrontendError<'_>, occurrence: Option<Occurrence>) {
    if let Some(telemetry) = super::installed() {
        telemetry.record_frontend(error, occurrence);
    }
}
