//! This window's link health (`connection-status-store.ts`): the control (`/ws`) and terminal
//! (`/terminal/ws`) channels, whose worse one the Remote button and popover show
//! (`remote_access_popover::remote_link`). A reconnect waits one second before it replaces a
//! healthy link, as the React shown-channel store does. A host that closed with `Close(1001)`
//! stays offline until `GET /health` answers.

use client::http::HttpError;
use client::link::Status;
use serde_json::Value;

use crate::State;

/// How long a healthy lamp waits before it says Reconnecting (`RECONNECT_GRACE_MS`).
const GRACE_S: f64 = 1.0;
/// How often an offline host is asked `GET /health` (`HOST_OFFLINE_PROBE_INTERVAL_MS`).
const PROBE_S: f64 = 15.0;
/// How long a host is away before a page of Crew says so. A link that fails three times in a row
/// has tried for about as long.
const AWAY_S: f64 = 7.0;

/// One channel's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Channel {
    Connected,
    Connecting,
    Reconnecting,
    Disconnected,
    HostOffline,
}

impl Channel {
    fn rank(self) -> u8 {
        match self {
            Self::Connected => 0,
            Self::Connecting => 1,
            Self::Reconnecting => 2,
            Self::Disconnected => 3,
            Self::HostOffline => 4,
        }
    }

    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Connected => "connected",
            Self::Connecting => "connecting",
            Self::Reconnecting => "reconnecting",
            Self::Disconnected => "disconnected",
            Self::HostOffline => "host-offline",
        }
    }

    pub(crate) fn from_link(status: &Status) -> Self {
        match status {
            Status::Live => Self::Connected,
            Status::Connecting => Self::Connecting,
            Status::Reconnecting { .. } => Self::Reconnecting,
            Status::Halted { .. } => Self::Disconnected,
            Status::HostOffline => Self::HostOffline,
            // Not up yet. A stop rebuilds the app, so this is the boot state.
            Status::Stopped => Self::Connecting,
        }
    }
}

/// The worse channel. A higher rank wins when the two disagree.
pub(crate) fn worst(control: Channel, terminal: Channel) -> Channel {
    if control.rank() >= terminal.rank() {
        control
    } else {
        terminal
    }
}

/// The link in words, for the log: host offline is one phrase; anything else names each
/// channel that is not connected.
pub(crate) fn summary(control: Channel, terminal: Channel) -> String {
    if worst(control, terminal) == Channel::HostOffline {
        return "Host offline".to_owned();
    }
    let mut parts = Vec::new();
    if control != Channel::Connected {
        parts.push(format!("Control channel: {}", control.word()));
    }
    if terminal != Channel::Connected {
        parts.push(format!("Terminal channel: {}", terminal.word()));
    }
    if parts.is_empty() {
        "Connected".to_owned()
    } else {
        parts.join("; ")
    }
}

/// The link is not a place to send a request.
pub(crate) fn link_is_down(status: &Status) -> bool {
    matches!(
        status,
        Status::Reconnecting { .. } | Status::Halted { .. } | Status::Stopped | Status::HostOffline
    )
}

#[derive(Clone, Copy, Debug)]
struct Track {
    raw: Channel,
    /// The healthy lamp held while a reconnect is still inside the grace.
    hold: Option<(Channel, f64)>,
}

impl Track {
    fn shown(self, now: f64) -> Channel {
        if let Some((held, until)) = self.hold
            && self.raw == Channel::Reconnecting
            && now < until
        {
            return held;
        }
        self.raw
    }

    fn note(&mut self, next: Channel, now: f64) {
        if next == self.raw {
            return;
        }
        let prev = self.shown(now);
        self.raw = next;
        self.hold = (next == Channel::Reconnecting
            && matches!(prev, Channel::Connected | Channel::Connecting))
        .then_some((prev, now + GRACE_S));
    }
}

/// Both channels, plus the slow health probe while either is host-offline.
#[derive(Clone, Debug)]
pub(crate) struct Book {
    control: Track,
    terminal: Track,
    /// The terminal link has reported a status. Until then an idle client
    /// (no `/terminal/ws` yet) counts as connected, as React's store does.
    terminal_known: bool,
    probe_due: Option<f64>,
    probing: bool,
    /// Since when the host of the control link is offline.
    away_since: Option<f64>,
    /// For [`AWAY_S`] at least.
    away: bool,
    logged: String,
}

impl Default for Book {
    fn default() -> Self {
        Self {
            control: Track {
                raw: Channel::Connecting,
                hold: None,
            },
            terminal: Track {
                raw: Channel::Connected,
                hold: None,
            },
            terminal_known: false,
            probe_due: None,
            probing: false,
            away_since: None,
            away: false,
            logged: String::new(),
        }
    }
}

impl Book {
    pub(crate) fn note_control(&mut self, status: &Status, now: f64) {
        self.control.note(Channel::from_link(status), now);
        self.arm_probe(now);
        self.away_since = (self.control.raw == Channel::HostOffline).then(|| self.away_since.unwrap_or(now));
        self.away &= self.away_since.is_some();
    }

    pub(crate) fn note_terminal(&mut self, status: &Status, now: f64) {
        self.terminal_known = true;
        self.terminal.note(Channel::from_link(status), now);
        self.arm_probe(now);
    }

    fn arm_probe(&mut self, now: f64) {
        let offline = self.control.raw == Channel::HostOffline
            || (self.terminal_known && self.terminal.raw == Channel::HostOffline);
        if !offline {
            self.probe_due = None;
            return;
        }
        if self.probe_due.is_none() && !self.probing {
            self.probe_due = Some(now + PROBE_S);
        }
    }

    pub(crate) fn shown(&self, now: f64) -> (Channel, Channel) {
        (self.control.shown(now), self.terminal.shown(now))
    }

    /// `/health` was asked and hasn't answered.
    pub(crate) fn probing(&self) -> bool {
        self.probing
    }

    /// The host stopped on purpose and has been away for a while.
    pub(crate) fn away(&self) -> bool {
        self.away
    }

    /// Whether that came true since it was looked at last.
    fn note_away(&mut self, now: f64) -> bool {
        let away = self.away_since.is_some_and(|since| now - since >= AWAY_S);
        std::mem::replace(&mut self.away, away) != away
    }

    /// For a scene, whose host went away long ago.
    pub(crate) fn long_away(&mut self) {
        self.away_since = Some(f64::NEG_INFINITY);
        self.away = true;
    }

    pub(crate) fn next_wake(&self, now: f64) -> Option<f64> {
        let grace = [self.control.hold, self.terminal.hold]
            .into_iter()
            .flatten()
            .map(|(_, until)| until)
            .filter(|until| *until > now)
            .reduce(f64::min);
        let away = self.away_since.map(|since| since + AWAY_S);
        [grace, self.probe_due, away].into_iter().flatten().filter(|due| *due > now).reduce(f64::min)
    }
}

impl State {
    /// Each poll: log a lamp change, and ask `/health` when a probe is due.
    pub(crate) fn connection_tick(&mut self) -> (bool, Option<f64>) {
        let now = self.now;
        let (control, terminal) = self.session.connection.shown(now);
        let words = summary(control, terminal);
        let changed = words != self.session.connection.logged;
        if changed {
            let level_error = worst(control, terminal) == Channel::Disconnected;
            if level_error {
                log::error!("[connection] lamp: {words}");
            } else if !self.session.connection.logged.is_empty() {
                log::warn!("[connection] lamp: {} → {words}", self.session.connection.logged);
            } else {
                log::info!("[connection] lamp: {words}");
            }
            self.session.connection.logged = words;
        }
        if self.session.connection.probe_due.is_some_and(|due| now >= due) && !self.session.connection.probing {
            self.probe_host();
        }
        let away = self.session.connection.note_away(now);
        (changed || away, self.session.connection.next_wake(now))
    }

    /// A replaced link drops the previous probe. The new link arms its own.
    pub(crate) fn reset_host_probe(&mut self) {
        self.session.connection.probing = false;
        self.session.connection.probe_due = None;
    }

    /// Asks a computer that is off whether it is back. The link starts again when it answers.
    pub(crate) fn probe_host(&mut self) {
        if self.session.connection.probing {
            return;
        }
        let Some(host) = &mut self.session.host else {
            log::warn!("[connection] no server link to probe");
            return;
        };
        self.session.connection.probing = true;
        self.session.connection.probe_due = None;
        host.fetch("/health".into(), crate::host::Fetch::HostHealth);
    }

    pub(crate) fn host_health(&mut self, result: Result<Value, HttpError>) {
        self.session.connection.probing = false;
        if result.is_ok() {
            log::info!("[connection] the host answered /health; reconnecting");
            self.session.connection.probe_due = None;
            self.retry_offline_channels();
            return;
        }
        log::warn!("[connection] the host is still offline");
        if self.session.connection.control.raw == Channel::HostOffline
            || self.session.connection.terminal.raw == Channel::HostOffline
        {
            self.session.connection.probe_due = Some(self.now + PROBE_S);
        }
    }

    fn retry_offline_channels(&mut self) {
        if self.session.connection.control.raw == Channel::HostOffline
            && let Some(host) = &mut self.session.host
        {
            host.send(client::ws::Command::RetryHost);
        }
        if self.session.connection.terminal.raw == Channel::HostOffline
            && let Some(host) = &mut self.session.terms.host
        {
            host.send(client::terminal::Command::RetryHost);
        }
    }
}
