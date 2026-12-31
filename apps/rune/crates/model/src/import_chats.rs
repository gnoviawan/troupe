//! The "Import chats" dialog (`use-import-chats.ts`, `ImportChatsDialog.tsx`): the agent
//! whose chats are offered, the listing of the sessions it keeps for the working copy,
//! the selection, the run that imports the chosen chats one at a time, and the texts
//! the dialog shows for each state. The listing and the import themselves run in the
//! ACP store (`acp::import`); this keeps what the dialog shows of them.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use crate::settings::account_chip::CLAUDE_CONFIG_ID;

/// `ImportChatsPhase`.
#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    Loading,
    Ready { agent_id: String, sessions: Vec<Value> },
    Unsupported,
    Unavailable,
    Error(String),
}

/// `ImportRunSummary`: counts of the last run that left chats behind.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub imported: usize,
    pub failed: usize,
    pub skipped: usize,
}

/// Where a row stands in the run in progress (`RowRun`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowRun {
    Idle,
    Outside,
    Queued,
    InFlight,
    Done,
    Failed,
}

/// What a finished run asks the dialog's host to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finished {
    /// Chats imported this run: a success toast names them when non-zero.
    pub imported: usize,
    /// Every chosen chat came in: the dialog closes.
    pub close: bool,
    /// The listing is read again (without its loading state).
    pub relist: bool,
    /// `(session id, raw host message)` of each chat that failed, for the log only.
    pub failures: Vec<(String, String)>,
}

/// The dialog's state.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImportChats {
    pub open: bool,
    /// The working copy whose chats are offered.
    pub cwd: String,
    pub project_id: String,
    /// The agent the user picked in the dialog's Agent select.
    pub picked_config: Option<String>,
    pub phase: Option<Phase>,
    pub selected: BTreeSet<String>,
    pub importing: bool,
    /// A stop was asked for: the chat in flight finishes, no other starts.
    pub stopping: bool,
    pub progress: usize,
    pub summary: Option<Summary>,
    /// The chats of the run in progress, in import order.
    pub run_ids: Vec<String>,
    /// How each chat of the run in progress ended so far (true: failed).
    pub row_status: BTreeMap<String, bool>,
    /// The user-facing reason per chat that failed in the last run.
    pub row_errors: BTreeMap<String, String>,
    /// Bumped by every listing, close and agent change: an older answer is dropped.
    pub listing: u64,
    /// The listing current when the run started.
    run_listing: u64,
    /// The outcomes of the run in progress, by session id.
    finished: BTreeMap<String, Value>,
}

/// `importFailureText`: the host's internal codes stay in the log.
pub fn failure_text(message: Option<&str>) -> &'static str {
    let raw = message.unwrap_or_default();
    if raw.contains("ACP_IMPORT_INCOMPLETE") {
        return "Part of this chat's history could not be read.";
    }
    if raw.contains("ACP_IMPORT_STILL_LOADING") {
        return "The agent is still loading this chat. Try again in a moment.";
    }
    let lower = raw.to_lowercase();
    if lower.contains("timed out") || lower.contains("timeout") || lower.contains("no answer within") {
        return "The agent took too long to respond.";
    }
    "This chat could not be imported."
}

/// `formatImportSummary`: "2 imported, 1 failed, 3 skipped".
pub fn summary_text(summary: Summary) -> String {
    let mut parts = vec![format!("{} imported", summary.imported)];
    if summary.failed > 0 {
        parts.push(format!("{} failed", summary.failed));
    }
    if summary.skipped > 0 {
        parts.push(format!("{} skipped", summary.skipped));
    }
    parts.join(", ")
}

/// `importLabel`.
pub fn import_label(count: usize) -> String {
    match count {
        0 => "Import".into(),
        1 => "Import 1 chat".into(),
        n => format!("Import {n} chats"),
    }
}

/// The toast a run with imported chats shows.
pub fn imported_toast(imported: usize) -> String {
    if imported == 1 { "Imported 1 chat".into() } else { format!("Imported {imported} chats") }
}

/// The dialog's title: it names the agent when one is configured.
pub fn title(config_name: Option<&str>) -> String {
    config_name.map_or_else(|| "Import chats".into(), |name| format!("Import chats from {name}"))
}

/// The dialog's description.
pub fn description(agent_name: &str) -> String {
    format!("Bring in chats from {agent_name} sessions you ran outside Troupe. You can continue them here afterwards.")
}

/// The configured agent the dialog reads: the user's pick, else Claude, else the
/// composer's agent, else the first.
pub fn config_id(configs: &[(String, String)], picked: Option<&str>, selected: Option<&str>) -> Option<String> {
    let has = |id: Option<&str>| id.filter(|id| configs.iter().any(|(c, _)| c == id)).map(str::to_owned);
    has(picked).or_else(|| has(Some(CLAUDE_CONFIG_ID))).or_else(|| has(selected)).or_else(|| configs.first().map(|(id, _)| id.clone()))
}

/// A session's title, trimmed; none when blank.
pub fn session_title(session: &Value) -> Option<String> {
    let title = session.get("title").and_then(Value::as_str).map(crate::js_trim)?;
    (!title.is_empty()).then(|| title.to_owned())
}

/// A session's id.
pub fn session_id(session: &Value) -> String {
    session.get("sessionId").and_then(Value::as_str).unwrap_or_default().to_owned()
}

/// A session's `updatedAt` as Unix ms.
pub fn session_updated(session: &Value) -> Option<f64> {
    let at = session.get("updatedAt").and_then(Value::as_str)?;
    crate::acp::date_parse(at).map(|ms| ms as f64)
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// `(year, month 1-12, day, hour, minute)` of `ms` in a zone `offset_min` east of UTC.
fn civil(ms: f64, offset_min: i64) -> (i64, usize, i64, i64, i64) {
    let local = (ms / 60_000.0).floor() as i64 + offset_min;
    let (days, minute_of_day) = (local.div_euclid(1440), local.rem_euclid(1440));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month as usize, day, minute_of_day / 60, minute_of_day % 60)
}

/// The local midnight that starts the day of `now`, in Unix ms.
fn start_of_day(now: f64, offset_min: i64) -> f64 {
    let local = (now / 60_000.0).floor() as i64 + offset_min;
    ((local.div_euclid(1440) * 1440 - offset_min) * 60_000) as f64
}

fn clock(hour: i64, minute: i64) -> String {
    let h12 = if hour % 12 == 0 { 12 } else { hour % 12 };
    format!("{h12}:{minute:02} {}", if hour < 12 { "AM" } else { "PM" })
}

fn short_date(ms: f64, now: f64, offset_min: i64) -> String {
    let (year, month, day, ..) = civil(ms, offset_min);
    let this_year = civil(now, offset_min).0;
    if year == this_year { format!("{} {day}", MONTHS[month - 1]) } else { format!("{} {day}, {year}", MONTHS[month - 1]) }
}

/// `formatChatShortTime` (`en-US`): "Just now", "9m ago", "3h ago", "Yesterday", "Nov 8".
pub fn short_time(ms: Option<f64>, now: f64, offset_min: i64) -> String {
    let Some(ms) = ms.filter(|ms| ms.is_finite() && *ms > 0.0) else { return String::new() };
    let today = start_of_day(now, offset_min);
    if ms >= today {
        let minutes = ((now - ms) / 60_000.0).floor().max(0.0) as i64;
        return match minutes {
            0 => "Just now".into(),
            1..=59 => format!("{minutes}m ago"),
            _ => format!("{}h ago", minutes / 60),
        };
    }
    if ms >= today - 86_400_000.0 {
        return "Yesterday".into();
    }
    short_date(ms, now, offset_min)
}

/// `formatChatFullTime` (`en-US`): "Today, 3:04 PM", "Yesterday, 9:00 AM", "Nov 8, 3:04 PM".
pub fn full_time(ms: Option<f64>, now: f64, offset_min: i64) -> String {
    let Some(ms) = ms.filter(|ms| ms.is_finite() && *ms > 0.0) else { return String::new() };
    let (.., hour, minute) = civil(ms, offset_min);
    let at = clock(hour, minute);
    let today = start_of_day(now, offset_min);
    if ms >= today {
        return format!("Today, {at}");
    }
    if ms >= today - 86_400_000.0 {
        return format!("Yesterday, {at}");
    }
    format!("{}, {at}", short_date(ms, now, offset_min))
}

/// The time a row shows: a titled row keeps a short time so its title has room; an
/// untitled row has only its time to tell it apart.
pub fn row_time(session: &Value, now: f64, offset_min: i64) -> String {
    let updated = session_updated(session);
    if session_title(session).is_some() { short_time(updated, now, offset_min) } else { full_time(updated, now, offset_min) }
}

impl ImportChats {
    /// The dialog opens on a working copy: a fresh listing starts. Returns the listing token.
    pub fn open(&mut self, cwd: &str, project_id: &str) -> u64 {
        *self = ImportChats { listing: self.listing, open: true, cwd: cwd.to_owned(), project_id: project_id.to_owned(), ..ImportChats::default() };
        self.begin_listing(true)
    }

    /// The dialog closed: an answer still out is dropped.
    pub fn close(&mut self) {
        let listing = self.listing + 1;
        *self = ImportChats { listing, ..ImportChats::default() };
    }

    /// A listing starts; the first one shows the loading state. Returns its token.
    pub fn begin_listing(&mut self, first: bool) -> u64 {
        self.listing += 1;
        if first {
            self.phase = Some(Phase::Loading);
            self.summary = None;
            self.row_errors.clear();
        }
        self.listing
    }

    /// The user picked another agent: a fresh listing starts. Returns its token.
    pub fn pick_config(&mut self, config_id: &str) -> u64 {
        self.picked_config = Some(config_id.to_owned());
        self.summary = None;
        self.row_errors.clear();
        self.begin_listing(true)
    }

    /// The listing `token` answered: `listImportableSessions`'s value, or the error text.
    pub fn listed(&mut self, token: u64, result: Result<&Value, &str>) {
        if token != self.listing || !self.open {
            return;
        }
        let value = match result {
            Ok(value) => value,
            Err(message) => {
                // `error.message`: the text without the error's name.
                let words = ["Error: ", "AcpTransportError: "].iter().find_map(|name| message.strip_prefix(name));
                self.phase = Some(Phase::Error(words.unwrap_or(message).to_owned()));
                return;
            }
        };
        self.phase = Some(match value.get("status").and_then(Value::as_str) {
            Some("ready") => {
                let sessions = value.get("sessions").and_then(Value::as_array).cloned().unwrap_or_default();
                let ids: BTreeSet<String> = sessions.iter().map(session_id).collect();
                self.selected.retain(|id| ids.contains(id));
                let agent_id = value.get("agentId").and_then(Value::as_str).unwrap_or_default().to_owned();
                Phase::Ready { agent_id, sessions }
            }
            Some("unsupported") => Phase::Unsupported,
            _ => Phase::Unavailable,
        });
    }

    /// The listed sessions, when the listing is ready.
    pub fn sessions(&self) -> &[Value] {
        match &self.phase {
            Some(Phase::Ready { sessions, .. }) => sessions,
            _ => &[],
        }
    }

    pub fn ready(&self) -> bool {
        matches!(self.phase, Some(Phase::Ready { .. }))
    }

    pub fn toggle(&mut self, session_id: &str) {
        if self.importing {
            return;
        }
        if !self.selected.remove(session_id) {
            self.selected.insert(session_id.to_owned());
        }
    }

    pub fn select_all(&mut self) {
        if self.importing {
            return;
        }
        self.selected = self.sessions().iter().map(session_id).collect();
    }

    pub fn clear_selection(&mut self) {
        if !self.importing {
            self.selected.clear();
        }
    }

    /// The Select-all box: off, mixed or on.
    pub fn all_state(&self) -> (bool, bool) {
        let (count, total) = (self.selected.len(), self.sessions().len());
        (count > 0 && count == total, count > 0 && count < total)
    }

    pub fn request_stop(&mut self) {
        if self.importing {
            self.stopping = true;
        }
    }

    /// `importSelected`: the run starts on the chosen sessions, in list order. Returns the
    /// agent id and the sessions to send, or none when there is nothing to import.
    pub fn start_import(&mut self) -> Option<(String, Vec<Value>)> {
        if self.importing {
            return None;
        }
        let Some(Phase::Ready { agent_id, sessions }) = &self.phase else { return None };
        let chosen: Vec<Value> = sessions.iter().filter(|s| self.selected.contains(&session_id(s))).cloned().collect();
        if chosen.is_empty() {
            return None;
        }
        let agent_id = agent_id.clone();
        self.importing = true;
        self.stopping = false;
        self.progress = 0;
        self.summary = None;
        self.row_errors.clear();
        self.run_ids = chosen.iter().map(session_id).collect();
        self.row_status.clear();
        self.finished.clear();
        self.run_listing = self.listing;
        Some((agent_id, chosen))
    }

    /// One chat of the run ended (`onProgress`).
    pub fn progressed(&mut self, done: usize, outcome: &Value) {
        if !self.importing {
            return;
        }
        let id = session_id_of(outcome);
        self.progress = done;
        self.row_status.insert(id.clone(), outcome.get("status").and_then(Value::as_str) == Some("failed"));
        self.finished.insert(id, outcome.clone());
    }

    /// The chat being imported right now.
    pub fn in_flight(&self) -> Option<&str> {
        if !self.importing {
            return None;
        }
        self.run_ids.get(self.progress).map(String::as_str)
    }

    /// Where `session_id` stands in the run in progress.
    pub fn row_run(&self, session_id: &str) -> RowRun {
        if !self.importing {
            return RowRun::Idle;
        }
        if self.in_flight() == Some(session_id) {
            return RowRun::InFlight;
        }
        match self.row_status.get(session_id) {
            Some(true) => RowRun::Failed,
            Some(false) => RowRun::Done,
            None if self.run_ids.iter().any(|id| id == session_id) => RowRun::Queued,
            None => RowRun::Outside,
        }
    }

    /// The run ended: with the outcomes the import answered, or none when the run itself
    /// failed (every chat without an outcome then counts as failed).
    pub fn finish(&mut self, outcomes: Option<&Value>) -> Finished {
        let thrown = outcomes.is_none();
        for outcome in outcomes.and_then(Value::as_array).into_iter().flatten() {
            self.finished.insert(session_id_of(outcome), outcome.clone());
        }
        let status = |o: &Value| o.get("status").and_then(Value::as_str).map(str::to_owned);
        let imported = self.finished.values().filter(|o| status(o).as_deref() == Some("imported")).count();
        let failed: Vec<(String, String)> = self
            .finished
            .iter()
            .filter(|(_, o)| status(o).as_deref() == Some("failed"))
            .map(|(id, o)| (id.clone(), o.get("message").and_then(Value::as_str).unwrap_or("no message").to_owned()))
            .collect();
        let unfinished: Vec<String> = self.run_ids.iter().filter(|id| !self.finished.contains_key(*id)).cloned().collect();
        let stale = self.run_listing != self.listing || !self.open;
        let failures_empty = failed.is_empty();
        let mut done = Finished { imported, close: false, relist: false, failures: failed };
        let finished = std::mem::take(&mut self.finished);
        self.importing = false;
        self.stopping = false;
        self.run_ids.clear();
        self.row_status.clear();
        // The user moved on while this ran: the newer listing stays.
        if stale {
            return done;
        }
        if failures_empty && unfinished.is_empty() {
            done.close = true;
            return done;
        }
        let mut errors: BTreeMap<String, String> = finished
            .iter()
            .filter(|(_, o)| status(o).as_deref() == Some("failed"))
            .map(|(id, o)| (id.clone(), failure_text(o.get("message").and_then(Value::as_str)).to_owned()))
            .collect();
        if thrown {
            for id in &unfinished {
                errors.insert(id.clone(), failure_text(None).to_owned());
            }
        }
        self.summary = Some(Summary { imported, failed: errors.len(), skipped: if thrown { 0 } else { unfinished.len() } });
        self.row_errors = errors;
        // Chats that came in leave the list now; the relisting confirms it.
        if let Some(Phase::Ready { sessions, .. }) = &mut self.phase {
            sessions.retain(|s| finished.get(&session_id(s)).is_none_or(|o| status(o).as_deref() == Some("failed")));
            let ids: BTreeSet<String> = sessions.iter().map(session_id).collect();
            self.selected.retain(|id| ids.contains(id));
        }
        done.relist = true;
        done
    }

    /// The footer's status line (`footerStatus`).
    pub fn footer_status(&self) -> Option<String> {
        if self.stopping {
            return Some("Stopping after this chat…".into());
        }
        if self.importing {
            let total = self.run_ids.len();
            return Some(format!("Importing {} of {total}…", (self.progress + 1).min(total)));
        }
        if let Some(summary) = self.summary {
            return Some(summary_text(summary));
        }
        (self.ready() && !self.sessions().is_empty()).then(|| format!("{} selected", self.selected.len()))
    }

    /// The primary button's label: "Try again" after a run with failures.
    pub fn primary_label(&self) -> String {
        let count = self.selected.len();
        if self.summary.is_some_and(|s| s.failed > 0) && count > 0 {
            return "Try again".into();
        }
        import_label(count)
    }

    pub fn can_import(&self) -> bool {
        self.ready() && !self.selected.is_empty() && !self.importing
    }
}

fn session_id_of(outcome: &Value) -> String {
    outcome.get("sessionId").and_then(Value::as_str).unwrap_or_default().to_owned()
}

#[cfg(test)]
#[path = "import_chats_tests.rs"]
mod tests;
