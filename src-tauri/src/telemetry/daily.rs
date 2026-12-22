//! Totals of a UTC day, sent as one event for each key after that day ends.
//! Each kind keeps its running totals in a file of its own, so a day that
//! ended while the host was off is sent at the next start.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use chrono::{DateTime, Utc};
use parking_lot::Mutex;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::catalog::{TelemetryEvent, Tier};
use super::sender::Queued;
use super::state::InstallId;
use super::{policy, start_of_utc_day, utc_day, write_owner_only, Telemetry};

pub const FORCE_ENV: &str = "TROUPE_TELEMETRY_FLUSH_DAY";
/// The ingest Worker rejects a batch that holds an event older than 30 days.
const KEEP_DAYS: i64 = 28;

pub trait DailyTotals: Clone + PartialEq + Serialize + DeserializeOwned {
    const FILE: &'static str;

    /// What the totals are kept apart by: a day has one row for each key.
    fn key(&self) -> String;
    fn event(&self) -> TelemetryEvent;
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DayUsage<T> {
    pub day: i64,
    pub usage: T,
}

impl<T: DailyTotals> DayUsage<T> {
    /// The same day and key always make the same event id, so PostHog keeps
    /// one of a send that was repeated after a crash.
    fn queued(&self, install_id: InstallId) -> Queued {
        let event = self.usage.event();
        let id = format!(
            "{}:{}:{}:{}",
            event.name(),
            install_id.to_wire(),
            self.day,
            self.usage.key()
        );
        let mut bytes = [0; 16];
        bytes.copy_from_slice(&Sha256::digest(id.as_bytes())[..16]);
        let noon = start_of_utc_day(self.day) + chrono::Duration::hours(12);
        Queued {
            uuid: uuid::Builder::from_random_bytes(bytes).into_uuid(),
            ..Queued::new(event, install_id, noon)
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DayLog<T> {
    /// The install ID the totals were counted under. Totals of an earlier ID
    /// never leave under a new one.
    pub install_id: Option<InstallId>,
    pub days: Vec<DayUsage<T>>,
    #[serde(skip)]
    unsaved: bool,
}

impl<T> Default for DayLog<T> {
    fn default() -> Self {
        Self {
            install_id: None,
            days: Vec::new(),
            unsaved: false,
        }
    }
}

impl<T: DailyTotals> DayLog<T> {
    fn count(&mut self, install_id: InstallId, day: i64, count: impl FnOnce(&mut Self, i64)) {
        self.prune(Some(install_id), day);
        self.install_id = Some(install_id);
        self.unsaved = true;
        count(self, day);
    }

    /// The day's row with the key of `empty`, which starts it when it is new.
    pub(super) fn row(&mut self, day: i64, empty: T) -> &mut T {
        let key = empty.key();
        let known = self
            .days
            .iter()
            .position(|row| row.day == day && row.usage.key() == key);
        let at = known.unwrap_or_else(|| {
            self.days.push(DayUsage { day, usage: empty });
            self.days.len() - 1
        });
        &mut self.days[at].usage
    }

    /// Keeps what may still be sent: nothing without an `owner` (usage stats
    /// are off), nothing another install ID counted, no day too old to accept.
    fn prune(&mut self, owner: Option<InstallId>, today: i64) {
        let before = self.days.len();
        if owner.is_none() || self.install_id != owner {
            self.days.clear();
        }
        self.days.retain(|row| row.day >= today - KEEP_DAYS);
        self.unsaved |= self.days.len() != before;
    }

    fn queue(&self, install_id: InstallId, wanted: impl Fn(i64) -> bool, queue: &mut Vec<Queued>) {
        if self.install_id != Some(install_id) {
            return;
        }
        for row in self.days.iter().filter(|row| wanted(row.day)) {
            let queued = row.queued(install_id);
            if !queue.iter().any(|other| other.uuid == queued.uuid) {
                queue.push(queued);
            }
        }
    }

    /// Drops the finished days in `batch`. A total that grew since it was
    /// queued stays and is sent again under the same event id.
    fn forget_sent(&mut self, batch: &[Queued], today: i64) {
        let Some(install_id) = self.install_id else {
            return;
        };
        let before = self.days.len();
        self.days.retain(|row| {
            let sent = row.queued(install_id);
            row.day >= today
                || !batch
                    .iter()
                    .any(|queued| queued.uuid == sent.uuid && queued.event == sent.event)
        });
        self.unsaved |= self.days.len() != before;
    }
}

fn path<T: DailyTotals>(dir: &Path) -> PathBuf {
    dir.join(T::FILE)
}

/// A file that cannot be read counts as unsaved, so the next save replaces or
/// deletes it. Otherwise an opt-out would leave it on disk.
pub fn load<T: DailyTotals>(dir: &Path) -> DayLog<T> {
    let read = match std::fs::read(path::<T>(dir)) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return DayLog::default(),
        read => read,
    };
    read.ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_else(|| DayLog {
            unsaved: true,
            ..DayLog::default()
        })
}

fn save<T: DailyTotals>(dir: &Path, log: &DayLog<T>) -> std::io::Result<()> {
    if log.days.is_empty() {
        return match std::fs::remove_file(path::<T>(dir)) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        };
    }
    write_owner_only(dir, T::FILE, log)
}

/// One kind of totals, in memory and on disk.
pub(super) struct Daily<T> {
    log: Mutex<DayLog<T>>,
    /// Held over the copy and the write, so an older copy never lands on a
    /// newer one.
    file: Mutex<()>,
}

impl<T: DailyTotals> Daily<T> {
    pub(super) fn load(dir: &Path) -> Self {
        Self {
            log: Mutex::new(load(dir)),
            file: Mutex::new(()),
        }
    }

    /// Writes the newest totals once, whoever calls.
    pub(super) fn save(&self, dir: &Path) {
        let _file = self.file.lock();
        let log = {
            let mut log = self.log.lock();
            if !std::mem::take(&mut log.unsaved) {
                return;
            }
            log.clone()
        };
        if let Err(error) = save(dir, &log) {
            self.log.lock().unsaved = true;
            tracing::warn!(target: "telemetry", %error, "could not write {}", T::FILE);
        }
    }
}

impl Telemetry {
    /// `true` when `count` ran and the totals need a save. It does not run
    /// while usage stats may not leave.
    pub(super) fn count_today<T: DailyTotals>(
        &self,
        totals: &Daily<T>,
        now: DateTime<Utc>,
        count: impl FnOnce(&mut DayLog<T>, i64),
    ) -> bool {
        let state = self.state.lock();
        if !policy::allowed(Tier::Usage, &state, &self.env.lock()) {
            return false;
        }
        totals
            .log
            .lock()
            .count(state.install_id, utc_day(now), count);
        true
    }

    pub(super) fn prune_daily_totals(&self, now: DateTime<Utc>) {
        let today = utc_day(now);
        let state = self.state.lock();
        let owner =
            policy::allowed(Tier::Usage, &state, &self.env.lock()).then_some(state.install_id);
        self.agent_usage.log.lock().prune(owner, today);
        self.chat_opens.log.lock().prune(owner, today);
        drop(state);
        self.save_daily_totals();
    }

    /// Queues the totals of every finished day. They follow the ping's spread
    /// over the first hour, so hosts do not all send at 00:00 UTC.
    pub(super) fn queue_daily_totals(&self, now: DateTime<Utc>) {
        self.prune_daily_totals(now);
        let forced = self.daily_totals_forced.swap(false, Ordering::Relaxed);
        let today = utc_day(now);
        let state = self.state.lock();
        if !policy::allowed(Tier::Usage, &state, &self.env.lock()) {
            return;
        }
        let mut pending = self.pending.lock();
        let due = pending.ping_due.is_none_or(|(_, due)| now >= due);
        let wanted = |day: i64| forced || (due && day < today);
        let queue = &mut pending.queue;
        self.agent_usage
            .log
            .lock()
            .queue(state.install_id, wanted, queue);
        self.chat_opens
            .log
            .lock()
            .queue(state.install_id, wanted, queue);
    }

    pub(super) fn forget_sent_totals(&self, batch: &[Queued], now: DateTime<Utc>) {
        let today = utc_day(now);
        self.agent_usage.log.lock().forget_sent(batch, today);
        self.chat_opens.log.lock().forget_sent(batch, today);
        self.save_daily_totals();
    }

    pub(super) fn save_daily_totals(&self) {
        self.agent_usage.save(&self.dir);
        self.chat_opens.save(&self.dir);
    }
}
