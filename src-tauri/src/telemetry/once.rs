use super::catalog::TelemetryEvent;
use super::sender::Queued;
use super::state::{Reached, TelemetryState};
use super::utc_day;

/// An event that leaves once per install, or once per day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Once {
    InstallFirstSeen,
    FirstChat,
    FirstTurn,
    ActiveDay(i64),
    AcquisitionAnswered,
}

impl Once {
    pub(super) fn of(queued: &Queued) -> Option<Self> {
        match queued.event {
            TelemetryEvent::InstallFirstSeen { .. } => Some(Self::InstallFirstSeen),
            TelemetryEvent::FirstChat => Some(Self::FirstChat),
            TelemetryEvent::FirstTurn => Some(Self::FirstTurn),
            TelemetryEvent::ActiveDay => Some(Self::ActiveDay(utc_day(queued.timestamp))),
            TelemetryEvent::AcquisitionAnswered(_) => Some(Self::AcquisitionAnswered),
            _ => None,
        }
    }

    /// These are sent at once: someone who tries Troupe and quits within a
    /// minute still counts.
    pub(super) fn follows_a_user_action(self) -> bool {
        !matches!(self, Self::InstallFirstSeen)
    }

    pub(super) fn sent(self, state: &TelemetryState) -> bool {
        let reached = state.reached.unwrap_or_default();
        match self {
            Self::InstallFirstSeen => reached.install_first_seen,
            Self::FirstChat => reached.first_chat,
            Self::FirstTurn => reached.first_turn,
            Self::ActiveDay(day) => state.last_active_day == Some(day),
            Self::AcquisitionAnswered => state.acquisition_answered,
        }
    }

    pub(super) fn mark_sent(self, state: &mut TelemetryState) {
        let reached = state.reached.get_or_insert_with(Reached::default);
        match self {
            Self::InstallFirstSeen => reached.install_first_seen = true,
            Self::FirstChat => reached.first_chat = true,
            Self::FirstTurn => reached.first_turn = true,
            Self::ActiveDay(day) => state.last_active_day = Some(day),
            Self::AcquisitionAnswered => state.acquisition_answered = true,
        }
    }
}
