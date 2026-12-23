//! What a crew member may do without being asked: how much, when it looks
//! around in its apps, and the ideas a look leaves for a person. Types and
//! pure rules; [`super::looks`] is the service, [`super::store`] keeps the
//! rows and `engine::look` runs a look.
//!
//! A member without settings is [`Level::Quiet`]. `CrewMember.initiative` is
//! not read: every member stored before this held `suggest` there.

use chrono::{DateTime, Datelike, Days, NaiveDate, NaiveTime, TimeZone, Utc, Weekday};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::events::day_start;
use super::model::{Issue, IssueCode};
use super::service::ServiceError;
use super::suggest::host_timezone;
use crate::crew::model::MemberId;

pub const MAX_LOOKS_PER_MEMBER: usize = 4;
/// Ideas a member may have waiting; no look runs while this many do.
pub const MAX_OPEN_IDEAS: usize = 5;
/// Ideas one look may leave.
pub const MAX_IDEAS_PER_LOOK: usize = 3;
pub const MAX_TITLE_CHARS: usize = 80;
pub const MAX_TEXT_CHARS: usize = 240;
pub const MAX_WHY_CHARS: usize = 160;
pub const MAX_TOPIC_CHARS: usize = 40;
pub const MAX_EDITED_TEXT_BYTES: usize = 2 * 1024;
/// Looks that failed in a row before the member waits for the next day.
pub const MAX_FAILURES: u32 = 3;
pub const IDEA_LIFETIME_MS: i64 = 3 * DAY_MS;
/// How long a dismissed or muted idea can come back.
pub const RESTORE_WINDOW_MS: i64 = 10 * 60 * 1000;
/// A title is not suggested again for this long.
pub const REPEAT_WINDOW_MS: i64 = 30 * DAY_MS;
const DAY_MS: i64 = 24 * 60 * 60 * 1000;

const EVERY_MS: std::ops::RangeInclusive<u64> = 15 * 60 * 1000..=24 * 60 * 60 * 1000;
const STOP_AT_PERCENT: std::ops::RangeInclusive<u8> = 10..=100;
const LOOKS_PER_DAY: std::ops::RangeInclusive<u32> = 1..=48;
const ACTS_PER_DAY: std::ops::RangeInclusive<u32> = 1..=50;
const MAX_MODEL_CHARS: usize = 200;

/// Which hire of a member something belongs to: a member hired again with
/// the same id never sees what the earlier one left.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Hire {
    pub member: MemberId,
    /// The member's `createdAt` (epoch ms).
    pub at: i64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    /// Works only when asked and on its routines.
    #[default]
    Quiet,
    /// Looks around and suggests; a person starts.
    Suggest,
    /// Not available yet: refused when set.
    Act,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Day {
    Mon,
    Tue,
    Wed,
    Thu,
    Fri,
    Sat,
    Sun,
}

impl From<Weekday> for Day {
    fn from(day: Weekday) -> Self {
        match day {
            Weekday::Mon => Self::Mon,
            Weekday::Tue => Self::Tue,
            Weekday::Wed => Self::Wed,
            Weekday::Thu => Self::Thu,
            Weekday::Fri => Self::Fri,
            Weekday::Sat => Self::Sat,
            Weekday::Sun => Self::Sun,
        }
    }
}

/// From `from` until just before `to` on each of `days`. With `to` earlier
/// than `from` it runs past midnight and belongs to the day it began on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Hours {
    pub days: Vec<Day>,
    /// `HH:MM`
    pub from: String,
    /// `HH:MM`
    pub to: String,
    /// IANA name.
    pub timezone: String,
}

impl Default for Hours {
    fn default() -> Self {
        Self {
            days: vec![Day::Mon, Day::Tue, Day::Wed, Day::Thu, Day::Fri, Day::Sat],
            from: "08:00".to_string(),
            to: "20:00".to_string(),
            timezone: host_timezone().name().to_string(),
        }
    }
}

impl Hours {
    fn read(&self) -> Result<(NaiveTime, NaiveTime, Tz), String> {
        let clock = |text: &str| {
            NaiveTime::parse_from_str(text, "%H:%M")
                .ok()
                .filter(|_| text.len() == 5)
                .ok_or_else(|| format!("{text:?} is not a time as HH:MM"))
        };
        let (from, to) = (clock(&self.from)?, clock(&self.to)?);
        if from == to {
            return Err("hours must start and end at different times".to_string());
        }
        if self.days.is_empty() {
            return Err("hours need at least one day".to_string());
        }
        let tz = self
            .timezone
            .parse::<Tz>()
            .map_err(|_| format!("unknown IANA timezone {:?}", self.timezone))?;
        Ok((from, to, tz))
    }

    /// The zone days are counted in.
    pub fn tz(&self) -> Tz {
        self.timezone.parse().unwrap_or_else(|_| host_timezone())
    }

    /// When the hours next begin; `None` while they are on.
    fn opens_at(&self, now_ms: i64) -> Option<Option<i64>> {
        let (Ok((from, to, tz)), Some(now)) =
            (self.read(), Utc.timestamp_millis_opt(now_ms).single())
        else {
            return Some(None);
        };
        let local = now.with_timezone(&tz);
        let (today, time) = (local.date_naive(), local.time());
        let on = |date: Option<NaiveDate>| {
            date.is_some_and(|date| self.days.contains(&Day::from(date.weekday())))
        };
        let open = if from < to {
            from <= time && time < to && on(Some(today))
        } else {
            (time >= from && on(Some(today))) || (time < to && on(today.pred_opt()))
        };
        if open {
            return None;
        }
        // Eight days reach the same weekday again when today's have passed.
        let next = (0..=8).find_map(|ahead| {
            let date = today.checked_add_days(Days::new(ahead));
            let start = instant(date.filter(|_| on(date))?, from, tz)?;
            (start > now).then(|| start.timestamp_millis())
        });
        Some(next)
    }
}

/// `time` on `date` in `tz`; a time a clock change skips is the first after
/// the gap.
fn instant(date: NaiveDate, time: NaiveTime, tz: Tz) -> Option<DateTime<Tz>> {
    let at = date.and_time(time);
    (0..24 * 4).find_map(|quarter| {
        (at + chrono::Duration::minutes(15 * quarter))
            .and_local_timezone(tz)
            .earliest()
    })
}

/// When the local day after `now_ms` begins.
fn next_day(tz: Tz, now_ms: i64) -> Option<i64> {
    let today = Utc
        .timestamp_millis_opt(now_ms)
        .single()?
        .with_timezone(&tz)
        .date_naive();
    instant(today.succ_opt()?, NaiveTime::MIN, tz).map(|at| at.timestamp_millis())
}

/// What a person set for one member.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub level: Level,
    /// How often each look checks its app.
    pub every_ms: u64,
    pub hours: Hours,
    /// Looks wait while a plan window of the member's account is this full.
    pub stop_at_percent: u8,
    /// Looks that think, a day.
    pub max_looks_per_day: u32,
    pub max_acts_per_day: u32,
    /// Option id; `None` is the agent's default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            level: Level::Quiet,
            every_ms: 30 * 60 * 1000,
            hours: Hours::default(),
            stop_at_percent: 80,
            max_looks_per_day: 12,
            max_acts_per_day: 10,
            model: None,
        }
    }
}

/// The settings a person changes; what is `None` stays.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SettingsChange {
    pub level: Option<Level>,
    pub every_ms: Option<u64>,
    pub hours: Option<Hours>,
    pub stop_at_percent: Option<u8>,
    pub max_looks_per_day: Option<u32>,
    pub max_acts_per_day: Option<u32>,
    /// `Some(None)` is the agent's default again.
    pub model: Option<Option<String>>,
}

impl SettingsChange {
    /// The change with its values inside their limits.
    pub(super) fn checked(mut self) -> Result<Self, ServiceError> {
        let mut issues = Vec::new();
        let mut push = |code, message: String| {
            issues.push(Issue {
                node_id: None,
                code,
                message,
            });
        };
        if let Some(every_ms) = self.every_ms.filter(|every| !EVERY_MS.contains(every)) {
            push(
                IssueCode::EventCadenceOutOfRange,
                format!(
                    "everyMs must be {}..={} (15 minutes to 24 hours), got {every_ms}",
                    EVERY_MS.start(),
                    EVERY_MS.end()
                ),
            );
        }
        if let Some(hours) = &mut self.hours {
            hours.days.sort_unstable();
            hours.days.dedup();
            if let Err(problem) = hours.read() {
                push(IssueCode::InvalidActiveHours, problem);
            }
        }
        if !issues.is_empty() {
            return Err(ServiceError::HasIssues(issues));
        }
        let refuse = |detail: String| Err(ServiceError::InvalidInput(detail));
        if self
            .stop_at_percent
            .is_some_and(|v| !STOP_AT_PERCENT.contains(&v))
        {
            return refuse("stopAtPercent must be 10 to 100".to_string());
        }
        if self
            .max_looks_per_day
            .is_some_and(|v| !LOOKS_PER_DAY.contains(&v))
        {
            return refuse("maxLooksPerDay must be 1 to 48".to_string());
        }
        if self
            .max_acts_per_day
            .is_some_and(|v| !ACTS_PER_DAY.contains(&v))
        {
            return refuse("maxActsPerDay must be 1 to 50".to_string());
        }
        if let Some(model) = self.model.take() {
            let model = model
                .map(|model| model.trim().to_string())
                .filter(|model| !model.is_empty());
            if model.as_ref().is_some_and(|model| {
                model.chars().count() > MAX_MODEL_CHARS || model.chars().any(char::is_control)
            }) {
                return refuse(format!(
                    "model must be one line of at most {MAX_MODEL_CHARS} characters"
                ));
            }
            self.model = Some(model);
        }
        Ok(self)
    }

    pub(super) fn apply(self, settings: &mut Settings) {
        fn set<T>(slot: &mut T, value: Option<T>) {
            if let Some(value) = value {
                *slot = value;
            }
        }
        set(&mut settings.level, self.level);
        set(&mut settings.every_ms, self.every_ms);
        set(&mut settings.hours, self.hours);
        set(&mut settings.stop_at_percent, self.stop_at_percent);
        set(&mut settings.max_looks_per_day, self.max_looks_per_day);
        set(&mut settings.max_acts_per_day, self.max_acts_per_day);
        set(&mut settings.model, self.model);
    }
}

/// Why no look runs now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HoldReason {
    Paused,
    OutsideHours,
    DailyLimit,
    PlanLimit,
    IdeasWaiting,
    Failing,
    NoLooks,
}

impl HoldReason {
    /// The stop reason of a look that was held after it had begun.
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Paused => "paused",
            Self::OutsideHours => "outside_hours",
            Self::DailyLimit => "daily_limit",
            Self::PlanLimit => "plan_limit",
            Self::IdeasWaiting => "ideas_waiting",
            Self::Failing => "failing",
            Self::NoLooks => "no_looks",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Holding {
    pub reason: HoldReason,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub until: Option<i64>,
}

/// What decides whether a member may look now, besides its settings.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Facts {
    pub now_ms: i64,
    /// Whether the member has a look that is on.
    pub looks_on: bool,
    pub paused: bool,
    /// When a pause of the whole crew ends.
    pub paused_until: Option<i64>,
    pub looks_today: u32,
    pub open_ideas: usize,
    pub failures: u32,
    pub failed_on: Option<i64>,
    /// `None` when it was not read or cannot be read; never blocks.
    pub plan_used: Option<f64>,
}

/// Why a member that is not quiet may not look now, the lasting reasons
/// first.
pub fn holding(settings: &Settings, facts: &Facts) -> Option<Holding> {
    let hold = |reason, until| Some(Holding { reason, until });
    let tz = settings.hours.tz();
    let tomorrow = || next_day(tz, facts.now_ms);
    if !facts.looks_on {
        return hold(HoldReason::NoLooks, None);
    }
    if facts.paused {
        return hold(HoldReason::Paused, facts.paused_until);
    }
    let failed_today = facts
        .failed_on
        .is_some_and(|at| at >= day_start(tz, facts.now_ms));
    if facts.failures >= MAX_FAILURES && failed_today {
        return hold(HoldReason::Failing, tomorrow());
    }
    if let Some(opens) = settings.hours.opens_at(facts.now_ms) {
        return hold(HoldReason::OutsideHours, opens);
    }
    if facts.looks_today >= settings.max_looks_per_day {
        return hold(HoldReason::DailyLimit, tomorrow());
    }
    if facts.open_ideas >= MAX_OPEN_IDEAS {
        return hold(HoldReason::IdeasWaiting, None);
    }
    if facts
        .plan_used
        .is_some_and(|used| used >= f64::from(settings.stop_at_percent))
    {
        return hold(HoldReason::PlanLimit, None);
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IdeaState {
    New,
    /// A person pressed Start and the member's agent has not taken it yet.
    Starting,
    Started,
    Dismissed,
    Muted,
    Expired,
}

/// An idea as it is stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Idea {
    pub id: String,
    pub hire: Hire,
    pub topic: String,
    pub created_at: i64,
    pub expires_at: i64,
    pub state: IdeaState,
    pub answered_at: Option<i64>,
    pub body: IdeaBody,
}

/// The part of an idea nothing is looked up by.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdeaBody {
    pub title: String,
    /// What Start sends.
    pub text: String,
    pub why: String,
    /// The label of the look that had it.
    pub source: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub edited: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat_id: Option<String>,
    /// Muting this idea is what muted its topic, so restoring it undoes that.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub muted_topic: bool,
}

/// What a person answers an idea with, besides Start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    Dismiss,
    Mute,
    Restore,
}

/// An idea as the model wrote it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Draft {
    pub title: String,
    pub text: String,
    #[serde(default)]
    pub why: String,
    pub topic: String,
}

impl Draft {
    /// The draft without control characters; `None` when a field is empty or
    /// too long. Nothing is cut: a shortened order may say something else.
    pub fn checked(self) -> Option<Self> {
        let fits = |text: &str, max: usize| text.chars().count() <= max;
        let draft = Self {
            title: one_line(&self.title),
            text: one_line(&self.text),
            why: one_line(&self.why),
            topic: topic_key(&self.topic),
        };
        let filled = !draft.title.is_empty() && !draft.text.is_empty() && !draft.topic.is_empty();
        (filled
            && fits(&draft.title, MAX_TITLE_CHARS)
            && fits(&draft.text, MAX_TEXT_CHARS)
            && fits(&draft.why, MAX_WHY_CHARS)
            && fits(&draft.topic, MAX_TOPIC_CHARS))
        .then_some(draft)
    }

    /// Two titles that differ in case or spacing are the same idea.
    pub(super) fn title_hash(&self) -> String {
        format!("{:x}", Sha256::digest(self.title.to_lowercase().as_bytes()))
    }
}

/// A topic as it is compared and stored.
pub fn topic_key(topic: &str) -> String {
    one_line(topic).to_lowercase()
}

/// `text` on one line, without characters that show nothing or change the
/// order others are read in: a person must see all that Start sends.
fn one_line(text: &str) -> String {
    let hidden = |c: char| {
        c.is_control()
            || matches!(
                c,
                '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}'
                    | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{e0000}'..='\u{e007f}'
            )
    };
    let shown: String = text
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|c| !hidden(*c))
        .collect();
    shown.split_whitespace().collect::<Vec<_>>().join(" ")
}
