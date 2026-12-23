//! What the app windows and browsers report to their host.

use chrono::{DateTime, Duration, Utc};
use uuid::Uuid;

use super::catalog::{wire_enum, TelemetryEvent, Tier};
use super::crash;
use super::exception::{self, ExceptionReport, FrontendError};
use super::program::{ClientBuild, Program};
use super::state::TelemetryState;
use super::Telemetry;

wire_enum!(
    #[derive(serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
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

impl Telemetry {
    /// The build that a client's report is about.
    pub(super) fn program_of(&self, client: Option<ClientKind>, build: &ClientBuild<'_>) -> Program {
        build.program(client, self.program(), super::uptime())
    }

    /// Scrubbing is skipped while error reports are off.
    pub fn record_frontend(
        &self,
        error: &FrontendError<'_>,
        occurrence: Option<Occurrence>,
    ) -> bool {
        let recorded = self.allows(Tier::Errors)
            && ExceptionReport::frontend(error, exception::source_maps_uploaded())
                .is_some_and(|report| {
                    // A stored crash without its age could be from any time.
                    (occurrence.is_some() || !report.is_panic())
                        && self.record_about(
                            self.program_of(error.client, &error.build),
                            TelemetryEvent::Exception(report),
                            occurrence,
                        )
                });
        // The client deletes its stored crash once the host has it, and the user
        // may quit before the next batch.
        if recorded && occurrence.is_some() {
            self.send_soon();
        }
        recorded
    }
}

pub fn record_frontend(error: &FrontendError<'_>, occurrence: Option<Occurrence>) {
    if let Some(telemetry) = super::installed() {
        telemetry.record_frontend(error, occurrence);
    }
}
