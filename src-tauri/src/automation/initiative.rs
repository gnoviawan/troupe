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
/// What a member started by itself and a person stopped or refused, in a row,
/// before the member only suggests again.
pub const REFUSALS_IN_A_ROW: u32 = 2;
pub const IDEA_LIFETIME_MS: i64 = 3 * DAY_MS;
/// An idea that comes back unsent waits at least this long for another start.
pub const IDEA_RETRY_MS: i64 = DAY_MS;
/// How long a dismissed or muted idea can come back.
pub const RESTORE_WINDOW_MS: i64 = 10 * 60 * 1000;
/// A title is not suggested again for this long.
pub const REPEAT_WINDOW_MS: i64 = 30 * DAY_MS;
/// How long a plan reading counts; without a newer one the plan is unknown.
pub const PLAN_READING_LIFETIME_MS: i64 = 60 * 60 * 1000;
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
    /// Also starts what its rules cover by itself (`crew::act`).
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

/// How full a plan was when somebody asked.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlanReading {
    /// The fullest window, in percent.
    pub percent: f64,
    /// Epoch ms.
    pub at: i64,
}

impl PlanReading {
    /// Whether it still says how full the plan is. An older one could hold
    /// looks back after a window began again, or let them use up a full one.
    pub fn fresh(&self, now_ms: i64) -> bool {
        now_ms.saturating_sub(self.at) <= PLAN_READING_LIFETIME_MS
    }
}

/// Why no look runs now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HoldReason {
    /// The host cannot start the member's agent without its tools.
    AgentNotSupported,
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
            Self::AgentNotSupported => "agent_not_supported",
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
    /// Whether the member's agent is one the host cannot keep from tools.
    pub agent_unsupported: bool,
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
    if facts.agent_unsupported {
        return hold(HoldReason::AgentNotSupported, None);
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
    /// The text of a start nobody knows the end of, and whether a person had
    /// edited it. The next start may find that turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maybe_sent: Option<(String, bool)>,
    /// How many starts a person stopped before the agent got the turn.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub stopped_starts: u32,
    /// The member started it by itself, not a person. In a waiting idea it
    /// did, if [`Self::maybe_sent`] was.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub by_member: bool,
}

fn is_zero(count: &u32) -> bool {
    *count == 0
}

impl Idea {
    /// The id of the turn a start sends: `idea-<ideaId>`, the same for each
    /// start, so the idea runs once. A turn that was stopped never runs, so
    /// the start after that one gets an id of its own: `idea-<ideaId>-<n>`
    /// after `n` stopped starts. The one turn of a start by the member itself
    /// ends in [`BY_MEMBER`], so what it does asks by its own rules however
    /// the idea goes on. Clients know these turns by `idea-`.
    pub fn turn_id(&self) -> String {
        if self.body.by_member {
            return format!("{IDEA_TURN}{}{BY_MEMBER}", self.id);
        }
        match self.body.stopped_starts {
            0 => format!("{IDEA_TURN}{}", self.id),
            n => format!("{IDEA_TURN}{}-{n}", self.id),
        }
    }
}

const IDEA_TURN: &str = "idea-";
const BY_MEMBER: &str = "-self";

/// Whether `turn_id` is that of an idea a member started by itself.
#[must_use]
pub fn is_begun_alone(turn_id: &str) -> bool {
    turn_id.starts_with(IDEA_TURN) && turn_id.ends_with(BY_MEMBER)
}

/// An idea a look left, with the rules it says it needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptIdea {
    pub id: String,
    /// Ids as the model wrote them.
    pub rules: Vec<String>,
}

/// How the start of an idea ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartOutcome {
    /// The member's agent took the turn, in this chat.
    Sent(String),
    /// This chat already held the turn: an earlier start was accepted.
    Found(String),
    NotSent,
    /// A person stopped it before the agent got the turn.
    Stopped,
    /// Nobody can tell whether the turn was accepted.
    Unknown,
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
    /// The ids of the rules that cover all of it.
    #[serde(default)]
    pub rules: Vec<String>,
}

impl Draft {
    /// The draft without control characters; `None` when a field is empty, too
    /// long or hides something. Nothing is cut: a shortened order may say
    /// something else, and a person must see all that Start sends.
    pub fn checked(self) -> Option<Self> {
        let fields = [&self.title, &self.text, &self.why, &self.topic];
        if fields.into_iter().any(|text| hides_something(text)) {
            return None;
        }
        let fits = |text: &str, max: usize| text.chars().count() <= max;
        let draft = Self {
            title: one_line(&self.title),
            text: one_line(&self.text),
            why: one_line(&self.why),
            topic: topic_key(&self.topic),
            rules: self.rules,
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

/// `text` on one line, without control characters.
fn one_line(text: &str) -> String {
    let words = text.split(char::is_whitespace);
    let shown = words.map(|word| word.chars().filter(|c| !c.is_control()).collect::<String>());
    shown
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The flags of England, Scotland and Wales, the only emoji that need tag
/// characters.
const TAGGED_FLAGS: [&str; 3] = [
    "\u{1f3f4}\u{e0067}\u{e0062}\u{e0065}\u{e006e}\u{e0067}\u{e007f}",
    "\u{1f3f4}\u{e0067}\u{e0062}\u{e0073}\u{e0063}\u{e0074}\u{e007f}",
    "\u{1f3f4}\u{e0067}\u{e0062}\u{e0077}\u{e006c}\u{e0073}\u{e007f}",
];

/// Whether `text` holds a character that shows nothing or reorders others,
/// anywhere but where an emoji or a script needs it.
pub(crate) fn hides_something(text: &str) -> bool {
    let text = TAGGED_FLAGS.iter().fold(text.to_string(), |text, flag| {
        text.replace(flag, "\u{1f3f4}")
    });
    let chars: Vec<char> = text.chars().collect();
    chars.iter().enumerate().any(|(at, c)| {
        let before = at.checked_sub(1).map(|at| chars[at]);
        let after = chars.get(at + 1).copied();
        let both = |fits: fn(char) -> bool| before.is_some_and(fits) && after.is_some_and(fits);
        match c {
            // How an emoji shows, or a digit in a keycap.
            '\u{fe0e}' | '\u{fe0f}' => {
                let keycap = before.is_some_and(|c| matches!(c, '0'..='9' | '#' | '*'))
                    && after == Some('\u{20e3}');
                !(keycap || before.is_some_and(is_pictograph))
            }
            '\u{200d}' => {
                let joins = |c: char| is_pictograph(c) || c == '\u{fe0f}';
                !(before.is_some_and(joins) && after.is_some_and(is_pictograph)
                    || both(joins_letters))
            }
            '\u{200c}' => !both(joins_letters),
            _ => is_invisible(*c),
        }
    })
}

/// Characters that show nothing or change the order of others. The joiners
/// and the two selectors emoji use are judged by what is next to them.
fn is_invisible(c: char) -> bool {
    matches!(
        c,
        '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}'
            | '\u{180b}'..='\u{180f}' | '\u{200b}' | '\u{200e}' | '\u{200f}'
            | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}'
            | '\u{fe00}'..='\u{fe0d}' | '\u{feff}' | '\u{ffa0}' | '\u{fff0}'..='\u{fffb}'
            | '\u{1bca0}'..='\u{1bca3}' | '\u{1d173}'..='\u{1d17a}' | '\u{e0000}'..='\u{e0fff}'
    )
}

/// Symbols and emoji, skin tones included.
fn is_pictograph(c: char) -> bool {
    matches!(
        c,
        '\u{a9}' | '\u{ae}' | '\u{203c}' | '\u{2049}' | '\u{2122}' | '\u{2139}'
            | '\u{2190}'..='\u{21ff}' | '\u{2300}'..='\u{23ff}' | '\u{2460}'..='\u{24ff}'
            | '\u{25a0}'..='\u{27bf}' | '\u{2900}'..='\u{297f}' | '\u{2b00}'..='\u{2bff}'
            | '\u{3030}' | '\u{303d}' | '\u{3297}' | '\u{3299}' | '\u{1f000}'..='\u{1faff}'
    )
}

/// Arabic, the scripts of South and Southeast Asia, and others whose letters
/// change shape next to a joiner.
fn joins_letters(c: char) -> bool {
    c.is_alphanumeric()
        && matches!(c, '\u{600}'..='\u{109f}' | '\u{1780}'..='\u{1cff}' | '\u{a800}'..='\u{abff}'
            | '\u{fb50}'..='\u{fdff}' | '\u{fe70}'..='\u{fefc}')
        || is_virama(c)
}

/// The signs that join two consonants in Indic scripts; they are no letters.
fn is_virama(c: char) -> bool {
    matches!(
        c,
        '\u{94d}'
            | '\u{9cd}'
            | '\u{a4d}'
            | '\u{acd}'
            | '\u{b4d}'
            | '\u{bcd}'
            | '\u{c4d}'
            | '\u{ccd}'
            | '\u{d4d}'
            | '\u{dca}'
            | '\u{1039}'
            | '\u{103a}'
            | '\u{17d2}'
    )
}
