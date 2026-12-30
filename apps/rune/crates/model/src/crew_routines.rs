//! The routines of teammates and of groups: the host's records and runs, the live list the `routines` watch
//! replaces, and what a run reads as in plain words. The host owns every fact; this module
//! only orders, compares and describes them.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use troupe_protocol::ws::{CrewNoteFrom, CrewPageProblem, CrewRoutinePage};

use crate::crew_circles::WENT_IN_CIRCLES;
use crate::crew_routine_event as event;
use crate::crew_routine_page as page;
use crate::crew_routine_when::When;

/// The Crew watch scope that carries every routine of the crew.
pub const SCOPE: &str = "routines";
/// The host's limits on what a person writes.
pub const MAX_NAME_CHARS: usize = 80;
pub const MAX_MESSAGE_BYTES: usize = 8 * 1024;
pub const MAX_ASK_BYTES: usize = 2 * 1024;
/// A run that starts this long after its slot was late: the computer was asleep.
pub const LATE_MS: i64 = 15 * 60_000;
/// The first line of the message a routine posts in the member's chat.
const MARKER: &str = "Routine · ";

/// What happens to a slot the computer slept through.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Missed {
    #[default]
    RunOnce,
    Skip,
}

impl Missed {
    pub const ALL: [Missed; 2] = [Missed::RunOnce, Missed::Skip];

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Missed::RunOnce => "Run when it wakes",
            Missed::Skip => "Skip it",
        }
    }

    #[must_use]
    pub fn wire(self) -> &'static str {
        match self {
            Missed::RunOnce => "run_once",
            Missed::Skip => "skip",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    Running,
    Succeeded,
    Failed,
    Cancelled,
    Skipped,
    /// A state this client does not know yet.
    #[serde(other)]
    Unknown,
}

/// What started a run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trigger {
    #[default]
    Scheduled,
    CatchUp,
    Manual,
    /// Something new in an app.
    Event,
    /// A start this client does not know yet.
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LastRun {
    pub run_id: String,
    pub status: RunStatus,
    #[serde(default)]
    pub finished_at: Option<i64>,
}

/// Whose a routine or a run is: a teammate's, or a group's whose conversation has it. The host names
/// exactly one of them.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
pub enum Whose {
    #[serde(rename = "memberId")]
    Member(String),
    #[serde(rename = "groupId")]
    Group(String),
}

impl Whose {
    #[must_use]
    pub fn member(&self) -> Option<&str> {
        match self {
            Whose::Member(id) => Some(id),
            Whose::Group(_) => None,
        }
    }

    #[must_use]
    pub fn group(&self) -> Option<&str> {
        match self {
            Whose::Group(id) => Some(id),
            Whose::Member(_) => None,
        }
    }

    /// The field that names it in a request, and the id in it.
    #[must_use]
    pub fn on_wire(&self) -> (&'static str, &str) {
        match self {
            Whose::Member(id) => ("memberId", id),
            Whose::Group(id) => ("groupId", id),
        }
    }
}

/// The routine that posted a message in a group, by the name it had then.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ByRoutine {
    pub id: String,
    #[serde(default)]
    pub name: String,
    pub run_id: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrewRoutine {
    pub id: String,
    #[serde(flatten)]
    pub whose: Whose,
    /// Which teammate answers in the group. None when its leader does, and for a teammate's own.
    #[serde(default)]
    pub answers: Option<String>,
    pub name: String,
    #[serde(default)]
    pub message: String,
    /// The automation `Schedule` JSON, or an event trigger this client only describes.
    #[serde(default)]
    pub when: Value,
    #[serde(default)]
    pub when_label: String,
    #[serde(default)]
    pub missed: Missed,
    #[serde(default)]
    pub enabled: bool,
    /// On, approved and with a slot ahead.
    #[serde(default)]
    pub armed: bool,
    /// The member set it up and nobody has approved this revision.
    #[serde(default)]
    pub proposed: bool,
    /// Who suggested it, by name, while `proposed`.
    #[serde(default)]
    pub proposed_by: Option<String>,
    /// The answer in which the member suggested it. None for one a person made, and from an older
    /// host.
    #[serde(default, deserialize_with = "readable")]
    pub from: Option<CrewNoteFrom>,
    #[serde(default)]
    pub revision: i64,
    /// Slots in the next seven days, epoch ms.
    #[serde(default)]
    pub upcoming: Vec<i64>,
    #[serde(default)]
    pub last_run: Option<LastRun>,
    /// Failed runs nobody has looked at yet.
    #[serde(default)]
    pub unseen_failures: u32,
    /// How often something arrived for it since midnight. Only a host that runs event routines
    /// sends it, and only on those.
    #[serde(default)]
    pub events_today: Option<u32>,
    /// Its app checks have failed since the last one that worked.
    #[serde(default)]
    pub failing: Option<bool>,
    /// An event routine's next app check, or a clock routine's next slot.
    #[serde(default)]
    pub next_run_at: Option<i64>,
    /// How a routine stands that watches a page.
    #[serde(default, deserialize_with = "readable")]
    pub page: Option<CrewRoutinePage>,
}

/// A place or a page this client cannot read hides no routine.
fn readable<'de, D: Deserializer<'de>, T: DeserializeOwned>(from: D) -> Result<Option<T>, D::Error> {
    Ok(serde_json::from_value(Value::deserialize(from)?).ok())
}

impl CrewRoutine {
    /// Started by something arriving, not by a clock.
    #[must_use]
    pub fn is_event(&self) -> bool {
        self.is_page() || self.when.get("kind").and_then(Value::as_str) == Some("app_items")
    }

    /// Started by a page that changed or a price that fell.
    #[must_use]
    pub fn is_page(&self) -> bool {
        page::is_page(&self.when)
    }

    /// Why its page cannot be read now, or could not when it gave up.
    #[must_use]
    pub fn page_problem(&self) -> Option<CrewPageProblem> {
        self.page.as_ref()?.problem.filter(|_| !self.proposed)
    }

    /// It turned itself off: its price was reached, or its page could not be read for a week.
    #[must_use]
    pub fn is_over(&self) -> bool {
        !self.enabled && !self.proposed && self.page.as_ref().is_some_and(|page| page.over.is_some())
    }

    /// Nothing starts it any more and nobody paused it: [`Self::spent`] or [`Self::is_over`].
    #[must_use]
    pub fn ended(&self, now: i64) -> bool {
        self.is_over() || self.spent(now)
    }

    /// It is on, and its app or its page cannot be looked at right now.
    #[must_use]
    pub fn is_failing(&self) -> bool {
        self.enabled && !self.proposed && self.failing == Some(true)
    }

    /// The app its checks read, by registry id.
    #[must_use]
    pub fn app_id(&self) -> Option<&str> {
        self.when.get("server_id").and_then(Value::as_str)
    }

    /// A one-time routine whose moment is gone. The host turned it off when that came, and it
    /// never runs again until a person picks a new time. One paused before its moment is not.
    #[must_use]
    pub fn spent(&self, now: i64) -> bool {
        let once = self.when.get("kind").and_then(Value::as_str) == Some("at");
        let gone = self.when.get("at").and_then(Value::as_i64).is_some_and(|at| at <= now);
        once && gone && !self.proposed && !self.armed
    }

    /// Its slots after `now`, soonest first. One that an app starts has none: its next check is not a run.
    #[must_use]
    pub fn slots(&self, now: i64) -> Vec<i64> {
        let slots = self.next_run_at.iter().chain(&self.upcoming).copied();
        let mut out: Vec<i64> = slots.filter(|at| *at > now && !self.is_event()).collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    /// What of its app is used to look for something new: "Search mail".
    #[must_use]
    pub fn tool_words(&self) -> Option<String> {
        event::tool_words(&self.when, &self.when_label)
    }

    /// When it runs: plain words where the schedule has them, else the host's label. A date that
    /// short months do not have is said behind it.
    #[must_use]
    pub fn when_words(&self, zone: &str, at: impl Fn(i64) -> String) -> String {
        if self.is_event() {
            let words = if self.is_page() { page::row_words(&self.when, zone) } else { event::row_words(&self.when, &self.when_label, zone) };
            return words.unwrap_or_else(|| self.when_label.clone());
        }
        let when = When::parse(&self.when);
        let words = when.words(zone, at).unwrap_or_else(|| self.when_label.clone());
        match when.skipped() {
            Some(skipped) => format!("{words} · {}", skipped.trim_end_matches('.')),
            None => words,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoutineRun {
    pub run_id: String,
    pub routine_id: String,
    #[serde(flatten)]
    pub whose: Whose,
    #[serde(default)]
    pub routine_name: String,
    #[serde(default)]
    pub scheduled_for: i64,
    #[serde(default)]
    pub started_at: i64,
    #[serde(default)]
    pub finished_at: Option<i64>,
    pub status: RunStatus,
    #[serde(default)]
    pub stop_reason: Option<String>,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub chat_id: Option<String>,
    #[serde(default)]
    pub trigger: Trigger,
    /// How many new items an event run was started with. A page counts what changed on it.
    #[serde(default)]
    pub event_count: Option<u32>,
}

impl RoutineRun {
    /// When it ended, or began while it still runs.
    #[must_use]
    pub fn at(&self) -> i64 {
        self.finished_at.unwrap_or(self.started_at)
    }

    /// It started well after its slot. What an app brings has no slot to be late for.
    #[must_use]
    pub fn late(&self) -> bool {
        self.status == RunStatus::Succeeded
            && self.trigger != Trigger::Event
            && self.started_at - self.scheduled_for > LATE_MS
    }

    /// The host stopped it, because its teammate did the same step again and again.
    #[must_use]
    pub fn went_in_circles(&self) -> bool {
        self.status == RunStatus::Failed && self.stop_reason.as_deref() == Some(WENT_IN_CIRCLES)
    }

    /// What was wrong with the app it needed, when that is why it failed.
    #[must_use]
    pub fn app_problem(&self) -> Option<AppProblem<'_>> {
        self.stop_reason.as_deref().filter(|_| self.status == RunStatus::Failed).and_then(AppProblem::parse)
    }

    /// Why the page it watches could not be read, when that is why it failed.
    #[must_use]
    pub fn page_problem(&self) -> Option<CrewPageProblem> {
        self.stop_reason.as_deref().filter(|_| self.status == RunStatus::Failed).and_then(page::problem)
    }

    /// `words` with how much the app brought: "Answered two emails · 3 new items".
    #[must_use]
    pub fn with_items(&self, words: String) -> String {
        match self.event_count {
            None | Some(0) => words,
            Some(1) => format!("{words} · 1 new item"),
            Some(n) => format!("{words} · {n} new items"),
        }
    }

    fn summary(&self) -> Option<&str> {
        self.summary.as_deref().map(str::trim).filter(|s| !s.is_empty())
    }

    /// One plain line about how it went. `clock` prints a time of day.
    #[must_use]
    pub fn line<'a>(&self, who: impl Into<Who<'a>>, clock: impl Fn(i64) -> String) -> String {
        let who = who.into();
        match self.status {
            RunStatus::Running => "Working on it".to_owned(),
            RunStatus::Cancelled => "Stopped by you".to_owned(),
            RunStatus::Succeeded if self.late() => {
                format!("Ran at {} when the computer woke", clock(self.started_at))
            }
            RunStatus::Succeeded => self.summary().unwrap_or("Finished").to_owned(),
            RunStatus::Failed => {
                let reason = self.stop_reason.as_deref().unwrap_or("");
                only_slot_words(reason, who).unwrap_or_else(|| reason_words(reason, who))
            }
            RunStatus::Skipped | RunStatus::Unknown => {
                reason_words(self.stop_reason.as_deref().unwrap_or(""), who)
            }
        }
    }

    /// The line for Recent runs, where a late run's result says more than its lateness.
    #[must_use]
    pub fn result<'a>(&self, who: impl Into<Who<'a>>, clock: impl Fn(i64) -> String) -> String {
        match (self.status, self.summary()) {
            (RunStatus::Succeeded, Some(summary)) => summary.to_owned(),
            _ => self.line(who, clock),
        }
    }
}

/// Whom the words about a run speak of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who<'a> {
    /// The teammate whose routine ran.
    Member(&'a str),
    /// The group whose routine ran, and who answered there, where this device knows it. The host does
    /// not say it of a run.
    Group { group: &'a str, member: Option<&'a str> },
}

impl<'a> From<&'a str> for Who<'a> {
    fn from(member: &'a str) -> Self {
        Self::Member(member)
    }
}

impl<'a> Who<'a> {
    /// Whose routine it is.
    fn home(self) -> &'a str {
        match self {
            Self::Member(name) | Self::Group { group: name, .. } => name,
        }
    }

    /// Who worked, or `nameless`.
    fn teammate(self, nameless: &'a str) -> &'a str {
        match self {
            Self::Member(name) => name,
            Self::Group { member, .. } => member.unwrap_or(nameless),
        }
    }
}

/// What puts an app problem right.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Remedy {
    /// Sign in to the app again.
    SignIn,
    /// Change the routine, or the apps its member has.
    Edit,
    /// Nothing here: the next check may work.
    Wait,
}

/// Why the host could not check a routine's app: the reason code, and the app's name behind it.
/// `app_not_connected` has no name, and nor may the reason of an older host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AppProblem<'a> {
    code: &'a str,
    pub app: Option<&'a str>,
}

impl<'a> AppProblem<'a> {
    /// None for a reason that is not about an app. The name is all that follows the first colon,
    /// since it may hold more of them.
    #[must_use]
    pub fn parse(reason: &'a str) -> Option<AppProblem<'a>> {
        let (code, app) = reason.split_once(':').map_or((reason, ""), |(code, app)| (code, app.trim()));
        let code = code.trim();
        code.starts_with("app_").then_some(AppProblem { code, app: (!app.is_empty()).then_some(app) })
    }

    #[must_use]
    pub fn words(&self, member: &str) -> String {
        let first = self.app.unwrap_or("An app");
        let app = self.app.unwrap_or("an app");
        match self.code {
            "app_sign_in_needed" => format!("{first} needs you to sign in"),
            "app_unavailable" => format!("{first} didn't answer"),
            "app_not_connected" => format!("{member} no longer has this app"),
            "app_tool_missing" => format!("{first} no longer offers this check"),
            "app_tool_not_read_only" => format!("Troupe can't check {app} safely"),
            "app_check_failed" | "app_items_invalid" => format!("Couldn't read what's new in {app}"),
            "app_items_too_many" => format!("{first} lists too much at once"),
            _ => format!("Couldn't check {app}"),
        }
    }

    #[must_use]
    pub fn remedy(&self) -> Remedy {
        match self.code {
            "app_sign_in_needed" => Remedy::SignIn,
            "app_not_connected" | "app_tool_missing" | "app_tool_not_read_only" | "app_check_failed"
            | "app_items_invalid" | "app_items_too_many" => Remedy::Edit,
            _ => Remedy::Wait,
        }
    }
}

/// Why a one-time routine failed at its only slot. A repeating routine is skipped for the same
/// reasons, and its next slot makes up for it.
fn only_slot_words(reason: &str, who: Who<'_>) -> Option<String> {
    match (reason, who) {
        ("paused", _) => Some("Paused when it was due".to_owned()),
        ("member_busy", Who::Member(name)) => Some(format!("{name} was busy when it was due")),
        ("overlap", _) => Some("The run before was still going when it was due".to_owned()),
        _ => None,
    }
}

/// Whether a `VALIDATION_ERROR` refuses a one-time routine because its moment is gone. The
/// issue code (`schedule_in_past`) is not on a replayed refusal; the message always is.
#[must_use]
pub fn time_has_passed(message: &str) -> bool {
    message.contains("time of this routine has passed")
}

/// A run's stop reason in plain words.
#[must_use]
pub fn reason_words<'a>(reason: &str, who: impl Into<Who<'a>>) -> String {
    let who = who.into();
    let member = who.teammate("The teammate");
    if let Some(problem) = AppProblem::parse(reason) {
        return problem.words(member);
    }
    if let Some(problem) = page::problem(reason) {
        return page::stopped_words(problem).to_owned();
    }
    match reason {
        "paused" => "Paused, didn't run".to_owned(),
        "archived" => "Archived, didn't run".to_owned(),
        "nobody_answers" => format!("Nobody answers in {}", who.home()),
        // A group's message waits there for a day.
        "member_busy" if matches!(who, Who::Group { .. }) => "Waited a whole day and never started".to_owned(),
        "member_busy" => format!("{member} was busy"),
        "missed" => "Skipped, your computer was asleep".to_owned(),
        "still_working" => "Still working after 2 hours".to_owned(),
        "member_gone" => format!("{member} isn't on the crew any more"),
        "host_stopped" | "stranded" => "Troupe stopped mid-run".to_owned(),
        "turn_failed" => format!("{member} couldn't finish it"),
        WENT_IN_CIRCLES => format!("{member} went round in circles"),
        "account_move_failed" => format!("{member} couldn't go on after an account change"),
        "cannot_ask_first" => format!("Not sent, {}'s AI can't ask you first", who.teammate("the teammate")),
        "agent_not_installed" => format!("{member}'s AI isn't installed"),
        "agent_did_not_start" => format!("{member}'s AI didn't start"),
        "chat_unavailable" | "chat_did_not_open" | "chat_refused_the_turn" => {
            format!("{member}'s chat didn't open")
        }
        "routines_unavailable" | "crew_unavailable" => {
            "Routines weren't running on your computer".to_owned()
        }
        "not_a_routine" => "It was changed outside Crew".to_owned(),
        "overlap" => "Still running from last time".to_owned(),
        _ => "Didn't finish".to_owned(),
    }
}

/// Whether this client has the routines, and why not.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Loading,
    Ready,
    /// The host does not know routines.
    Unsupported,
    Error(String),
}

/// The most runs the host lists at once.
pub const RUNS_LISTED: usize = 100;

/// Whether the host may have left out runs that were going on at `since` or later: it listed as
/// many as it can and they do not reach far enough back. It lists by start, and a run can take
/// hours, so the list has to reach a day further.
#[must_use]
pub fn runs_cut(runs: &[RoutineRun], since: i64) -> bool {
    const DAY: i64 = 24 * 3_600_000;
    runs.len() >= RUNS_LISTED && runs.iter().all(|run| run.started_at >= since - DAY)
}

/// Every teammate's and every group's routines, as the host last sent them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Routines {
    pub status: Status,
    all: Vec<CrewRoutine>,
    for_groups: bool,
    watches_pages: bool,
    /// How many of the newest list this client could not read.
    pub left_out: usize,
}

impl Routines {
    /// Replace the list with the host's. Answers whose it is and the routine for each proposal that
    /// was not waiting before; nothing in the first list is news. A routine this client cannot read
    /// is left out rather than hiding the rest.
    pub fn replace(&mut self, value: &Value) -> Result<Vec<(Whose, String)>, serde_json::Error> {
        let of_members: Vec<Value> = serde_json::from_value(value.get("routines").cloned().unwrap_or(Value::Null))?;
        // An older host has none for groups and does not say so.
        let of_groups = value.get("groupRoutines").and_then(Value::as_array);
        let for_groups = of_groups.is_some();
        let sent = of_members.iter().chain(of_groups.into_iter().flatten());
        let next: Vec<CrewRoutine> = sent.clone().filter_map(|routine| CrewRoutine::deserialize(routine).ok()).collect();
        self.left_out = sent.count() - next.len();
        let mut proposals = Vec::new();
        if self.status == Status::Ready {
            for routine in next.iter().filter(|r| r.proposed) {
                if !self.get(&routine.id).is_some_and(|old| old.proposed) {
                    proposals.push((routine.whose.clone(), routine.id.clone()));
                }
            }
        }
        self.all = next;
        self.for_groups = for_groups;
        self.watches_pages = value.get("watchesPages").and_then(Value::as_bool).unwrap_or(false);
        self.status = Status::Ready;
        Ok(proposals)
    }

    /// The host has routines for groups too.
    #[must_use]
    pub fn for_groups(&self) -> bool {
        self.for_groups
    }

    /// The host can watch a page or a price.
    #[must_use]
    pub fn watches_pages(&self) -> bool {
        self.watches_pages
    }

    /// Put one routine a command answered with in the list, ahead of the watch.
    pub fn upsert(&mut self, routine: CrewRoutine) {
        match self.all.iter_mut().find(|r| r.id == routine.id) {
            // The watch may already have carried a newer edit than this reply.
            Some(old) if old.revision > routine.revision => {}
            Some(old) => *old = routine,
            None => self.all.push(routine),
        }
    }

    pub fn remove(&mut self, id: &str) {
        self.all.retain(|r| r.id != id);
    }

    /// Everyone's, in the host's order.
    #[must_use]
    pub fn all(&self) -> &[CrewRoutine] {
        &self.all
    }

    #[must_use]
    pub fn get(&self, id: &str) -> Option<&CrewRoutine> {
        self.all.iter().find(|r| r.id == id)
    }

    /// One member's routines: what waits for a check first, then the host's order.
    #[must_use]
    pub fn of(&self, member: &str) -> Vec<&CrewRoutine> {
        self.those(|whose| whose.member() == Some(member))
    }

    /// The same for one group.
    #[must_use]
    pub fn of_group(&self, group: &str) -> Vec<&CrewRoutine> {
        self.those(|whose| whose.group() == Some(group))
    }

    fn those(&self, of: impl Fn(&Whose) -> bool) -> Vec<&CrewRoutine> {
        let mut out: Vec<_> = self.all.iter().filter(|r| of(&r.whose)).collect();
        out.sort_by_key(|r| !r.proposed);
        out
    }

    /// How many routines stop when a member leaves. None while the list is unknown.
    #[must_use]
    pub fn count(&self, member: &str) -> Option<usize> {
        (self.status == Status::Ready).then(|| self.of(member).len())
    }

    /// The next `n` routines across the crew, each once with its next slot, soonest first. The
    /// host skips a slot of a `held` routine, whose member or group is paused, but still lists it.
    #[must_use]
    pub fn coming_up(&self, now: i64, n: usize, held: impl Fn(&CrewRoutine, i64) -> bool) -> Vec<(i64, &CrewRoutine)> {
        let next = |r: &CrewRoutine| {
            r.upcoming.iter().copied().filter(|at| *at > now && !held(r, *at)).min()
        };
        let on = self.all.iter().filter(|r| r.enabled && !r.proposed);
        let mut out: Vec<_> = on.filter_map(|r| Some((next(r)?, r))).collect();
        out.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.name.cmp(&b.1.name)));
        out.truncate(n);
        out
    }
}

/// The runs of a reply, newest first. A run this client cannot read is left out rather than
/// hiding the rest.
#[must_use]
pub fn parse_runs(value: &Value) -> Vec<RoutineRun> {
    let mut runs: Vec<RoutineRun> = value
        .get("runs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|run| serde_json::from_value(run.clone()).ok())
        .collect();
    runs.sort_by_key(|run| std::cmp::Reverse(run.started_at));
    runs
}

/// What finished since `midnight`, newest first.
#[must_use]
pub fn done_since(runs: &[RoutineRun], midnight: i64) -> Vec<&RoutineRun> {
    let mut out: Vec<_> = runs
        .iter()
        .filter(|run| run.status == RunStatus::Succeeded && run.at() >= midnight)
        .collect();
    out.sort_by_key(|run| std::cmp::Reverse(run.at()));
    out
}

/// A routine's post in the member's chat: its name, and the message under it.
#[must_use]
pub fn chat_marker(text: &str) -> Option<(&str, &str)> {
    posted(MARKER, text)
}

/// A post of the host's own in a member's chat: the name after `marker`, and what is under it.
pub(crate) fn posted<'a>(marker: &str, text: &'a str) -> Option<(&'a str, &'a str)> {
    let rest = text.strip_prefix(marker)?;
    let (name, body) = rest.split_once('\n').unwrap_or((rest, ""));
    let name = name.trim();
    (!name.is_empty()).then_some((name, body.trim()))
}

/// A new routine's name, from what it does: its first line. A long one gives its first sentence, else the words that
/// fit and "…". A clause alone would be a name that is not true: "Every Monday" of "Every Monday, list what to order",
/// or "Answer the reviews" of "Answer the reviews, but post nothing".
#[must_use]
pub fn name_from(message: &str) -> String {
    const WANT: usize = 48;
    const LEAST: usize = 12;
    // The host refuses control characters in a name, a tab included.
    let one_line = |line: &str| {
        let words = line.split(|c: char| c.is_whitespace() || c.is_control()).filter(|word| !word.is_empty());
        words.collect::<Vec<_>>().join(" ")
    };
    // A bullet or the comma of an unfinished thought is no part of a name.
    let bare = |line: &str| {
        let line = one_line(line);
        let line = line.trim_start_matches([' ', ',', ';', ':', '.', '-', '*', '•', '，', '、']);
        without_end_marks(line).to_owned()
    };
    let line = message.lines().map(bare).find(|line| !line.is_empty());
    let line = line.or_else(|| message.lines().map(one_line).find(|line| !line.is_empty())).unwrap_or_default();
    // Where the character with this number starts, in bytes. None past the end.
    let at = |n: usize| line.char_indices().nth(n).map(|(at, _)| at);
    let (Some(least), Some(most), Some(cut)) = (at(LEAST), at(WANT), at(WANT - 1)) else { return line };
    if let Some(name) = sentence_end(&line, least, most).map(|end| without_end_marks(&line[..end])).filter(|name| !name.is_empty()) {
        return name.to_owned();
    }
    // A word longer than the name, an address or a language without spaces, is cut where it is.
    let fits = if line[cut..].starts_with(' ') { Some(cut) } else { line[..cut].rfind(' ') };
    format!("{}…", without_end_marks(&line[..fits.filter(|&end| end >= least).unwrap_or(cut)]))
}

fn without_end_marks(words: &str) -> &str {
    words.trim_end_matches([' ', '.', '!', ',', ';', ':', '，', '；', '：', '。', '、', '،'])
}

/// Where the first sentence of `line` ends, between two bytes. "Mr. Budi" and "2.5" do not end one.
fn sentence_end(line: &str, least: usize, most: usize) -> Option<usize> {
    let marks = line.match_indices(['.', '!', '?']).filter(|(at, _)| (least..=most).contains(at));
    let ends = marks.filter(|&(at, _)| {
        let word = line[..at].rsplit(' ').next().unwrap_or("");
        let mut after = line[at + 1..].chars();
        word.chars().count() > 3 && after.next() == Some(' ') && after.next().is_some_and(|c| c.is_alphabetic() && !c.is_lowercase())
    });
    // A question keeps its mark.
    ends.map(|(at, mark)| if mark == "?" { at + 1 } else { at }).next()
}

/// The longest whole-character prefix of `text` within `max` bytes.
#[must_use]
pub fn clip_bytes(text: &str, max: usize) -> &str {
    let mut end = text.len().min(max);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

#[cfg(test)]
#[path = "crew_routines_tests.rs"]
mod tests;
