//! The Activity feed: what the crew asked, sent, finished and failed at over the last days, read
//! from the approval ledger, the routine runs, the hand-offs and the jobs. What a teammate remembered
//! or learned, another AI and a limit are in [`crate::crew_activity_told`].

pub use troupe_crew_words::names::act;
use troupe_protocol::ws::{CrewWork, CrewWorkWhy};

use crate::crew_activity_told::{Learned, Limited, Moved, Noted};
use crate::crew_handoffs::{Capped, HandOffs, Handed, failed_words};
use crate::crew_requests::{ApprovalRequest, RequestState};
use crate::crew_rooms::Turn;
use crate::crew_routines::{RoutineRun, RunStatus, Whose};
use crate::crew_works_told::{self as works, Stand};

/// How far back the feed goes.
pub const KEEP_MS: i64 = 7 * 24 * 3_600_000;
pub const MAX_ROWS: usize = 200;
/// The most resolved requests the host lists, those of Code chats included.
pub const RESOLVED_LISTED: usize = 50;
/// Equal rows this close to each other are one line.
const ONE_LINE_MS: i64 = 3_600_000;

/// The feed's segments, in order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    NeedsYou,
    Sent,
    Failed,
}

impl Filter {
    pub const ALL: [Filter; 4] = [Filter::All, Filter::NeedsYou, Filter::Sent, Filter::Failed];

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Filter::All => "All",
            Filter::NeedsYou => "Needs you",
            Filter::Sent => "Without asking",
            Filter::Failed => "Failed",
        }
    }

    #[must_use]
    pub fn takes(self, row: &Row) -> bool {
        match self {
            Filter::All => true,
            Filter::NeedsYou => matches!(row.what, What::Waiting(_) | What::Job(_, Stand::NeedsYou)),
            Filter::Sent => matches!(row.what, What::Auto(_)),
            Filter::Failed => match row.what {
                What::Job(work, Stand::NeedsYou) => work.why == Some(CrewWorkWhy::Failed),
                What::Failed(_) | What::NotDone(_) | What::Limited(_) => true,
                _ => false,
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum What<'a> {
    /// Waits for an answer.
    Waiting(&'a ApprovalRequest),
    /// Went ahead without asking.
    Auto(&'a ApprovalRequest),
    Answered(&'a ApprovalRequest),
    /// Its chat or the host stopped before anyone answered.
    Expired(&'a ApprovalRequest),
    Failed(&'a RoutineRun),
    Done(&'a RoutineRun),
    /// The person stopped it.
    Stopped(&'a RoutineRun),
    /// It never started: the computer slept, or its teammate was busy.
    Skipped(&'a RoutineRun),
    /// What one turn handed to others.
    Handed(&'a Handed<'a>),
    /// A request that reached its hand-off limit.
    Capped(&'a Capped<'a>),
    /// A hand-off that failed.
    NotDone(&'a Turn),
    /// What a teammate goes on with, round after round, until it is done.
    Job(&'a CrewWork, Stand),
    /// What one answer changed in the notes of a teammate.
    Noted(&'a Noted<'a>),
    /// What they learned to do in one answer, or got from somebody.
    Learned(&'a Learned<'a>),
    /// They went on with another AI.
    Moved(&'a Moved),
    /// The limit of their AI stopped them.
    Limited(&'a Limited),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row<'a> {
    pub at: i64,
    pub what: What<'a>,
}

impl<'a> Row<'a> {
    #[must_use]
    pub fn id(&self) -> &'a str {
        match self.what {
            What::Waiting(r) | What::Auto(r) | What::Answered(r) | What::Expired(r) => &r.request_id,
            What::Failed(run) | What::Done(run) | What::Stopped(run) | What::Skipped(run) => &run.run_id,
            What::Handed(handed) => &handed.first().id,
            What::Capped(capped) => &capped.turn.id,
            What::NotDone(turn) => &turn.id,
            What::Job(work, _) => &work.id,
            What::Noted(noted) => &noted.first().id,
            What::Learned(learned) => &learned.first().id,
            What::Moved(moved) => &moved.chat,
            What::Limited(limited) => &limited.chat,
        }
    }
}

/// When a request was made, or resolved.
fn asked_at(r: &ApprovalRequest) -> i64 {
    let at = if r.is_pending() {
        r.created_at
    } else {
        r.resolved_at.or(r.answer.as_ref().map(|a| a.at)).unwrap_or(r.created_at)
    };
    i64::try_from(at).unwrap_or(i64::MAX)
}

/// Whether the host may have left out requests of the last [`KEEP_MS`]: it listed as many
/// resolved ones as it can, and none is older. Every pending one is always listed.
#[must_use]
pub fn requests_cut(requests: &[ApprovalRequest], now: i64) -> bool {
    let resolved = || requests.iter().filter(|r| !r.is_pending());
    resolved().count() >= RESOLVED_LISTED && resolved().all(|r| asked_at(r) >= now - KEEP_MS)
}

/// Everything of the last [`KEEP_MS`], newest first. A request that still waits is always in it.
/// `member` keeps one member's, without what they answered for a group; `owner` names the member on
/// the crew behind a request. The ledger also has every Code chat's requests, which name no member
/// and are left out.
#[must_use]
pub fn feed<'a>(
    requests: &'a [ApprovalRequest],
    runs: &'a [RoutineRun],
    hand_offs: &'a HandOffs<'a>,
    now: i64,
    member: Option<&str>,
    owner: impl Fn(&ApprovalRequest) -> Option<&'a str>,
) -> Vec<Row<'a>> {
    let since = now - KEEP_MS;
    let crews = |r: &ApprovalRequest| {
        let who = owner(r);
        (r.member_id.is_some() || who.is_some()) && (member.is_none() || who == member)
    };
    let asked = requests.iter().filter(|r| crews(r)).filter_map(|r| {
        let what = match r.state {
            RequestState::Pending => What::Waiting(r),
            RequestState::AutoAllowed => What::Auto(r),
            RequestState::Answered => What::Answered(r),
            RequestState::Expired => What::Expired(r),
            RequestState::Other => return None,
        };
        let at = asked_at(r);
        (r.is_pending() || at >= since).then_some(Row { at, what })
    });
    let ran = runs.iter().filter(|run| member.is_none() || run.whose.member() == member).filter_map(|run| {
        let what = match run.status {
            RunStatus::Failed => What::Failed(run),
            RunStatus::Succeeded => What::Done(run),
            RunStatus::Cancelled => What::Stopped(run),
            // The person paused it, and a routine that comes often would fill the page with that.
            RunStatus::Skipped if run.stop_reason.as_deref() == Some("paused") => return None,
            RunStatus::Skipped => What::Skipped(run),
            RunStatus::Running | RunStatus::Unknown => return None,
        };
        (run.at() >= since).then_some(Row { at: run.at(), what })
    });
    // Who asked and who did it are both in it.
    let has = |turn: &Turn| member.is_none_or(|id| turn.member_id == id || turn.from_member_id.as_deref() == Some(id));
    let handed = hand_offs.handed.iter().filter(|handed| handed.turns.iter().any(|turn| has(turn)));
    let handed = handed.map(|handed| Row { at: handed.first().created_at, what: What::Handed(handed) });
    let capped = hand_offs.capped.iter().filter(|capped| has(capped.turn));
    let capped = capped.map(|capped| Row { at: capped.turn.created_at, what: What::Capped(capped) });
    let failed = hand_offs.failed.iter().filter(|turn| has(turn));
    let failed = failed.map(|turn| Row { at: turn.finished_at.unwrap_or(turn.created_at), what: What::NotDone(turn) });
    let handed = handed.chain(capped).chain(failed).filter(|row| row.at >= since);
    let mut out: Vec<Row<'a>> = asked.chain(ran).chain(handed).collect();
    out.sort_by_key(|row| std::cmp::Reverse(row.at));
    out
}

/// `rows` with a row for each of `jobs`, and without the rows its rounds would add beside it: the
/// routine's run it began in, what a round handed on and the limit that stopped it. What failed and
/// what was asked for keep theirs. `turns` are the hand-offs the rows were read from.
#[must_use]
pub fn with_jobs<'a>(mut rows: Vec<Row<'a>>, jobs: &[(&'a CrewWork, Stand)], turns: &[Turn], now: i64) -> Vec<Row<'a>> {
    let turns = works::oldest_first(turns);
    for (work, stand) in jobs {
        let at = match stand {
            Stand::Quiet => continue,
            Stand::Done | Stand::Left => work.ended_at.unwrap_or(work.created_at),
            _ => work.created_at,
        };
        let row = Row { at: works::ms(at), what: What::Job(*work, *stand) };
        if matches!(stand, Stand::Done | Stand::Left) && row.at < now - KEEP_MS {
            continue;
        }
        let handed_on = works::handed_on(&turns, work);
        let of_round = |turn: &Turn| handed_on.contains(turn.id.as_str()) || turn.chat_turn_id.as_deref().is_some_and(|id| works::has_turn(work, id));
        rows.retain(|row| match row.what {
            What::Done(run) => !works::began_in_run(work, &run.run_id),
            What::Handed(handed) => !of_round(handed.first()),
            What::Capped(capped) => !of_round(capped.turn),
            _ => true,
        });
        rows.push(row);
    }
    rows.sort_by_key(|row| std::cmp::Reverse(row.at));
    rows
}

/// Whether each word of `query` stands in one of `texts`, in any case.
#[must_use]
pub fn matches(query: &str, texts: &[&str]) -> bool {
    let texts: Vec<String> = texts.iter().map(|text| text.to_lowercase()).collect();
    query.to_lowercase().split_whitespace().all(|word| texts.iter().any(|text| text.contains(word)))
}

/// The rows a segment lists.
#[must_use]
pub fn shown<'a>(rows: &[Row<'a>], filter: Filter) -> Vec<Row<'a>> {
    rows.iter().filter(|row| filter.takes(row)).take(MAX_ROWS).copied().collect()
}

#[must_use]
pub fn count(rows: &[Row], filter: Filter) -> usize {
    rows.iter().filter(|row| filter.takes(row)).count()
}

/// One line of a day: a row, or equal rows of one hour.
#[derive(Clone, Debug, PartialEq)]
pub struct Line<'a> {
    /// At least one, newest first.
    rows: Vec<Row<'a>>,
}

impl<'a> Line<'a> {
    #[must_use]
    pub fn newest(&self) -> &Row<'a> {
        &self.rows[0]
    }

    #[must_use]
    pub fn rows(&self) -> &[Row<'a>] {
        &self.rows
    }

    /// The id of its oldest row, which stays while newer ones join the line.
    #[must_use]
    pub fn id(&self) -> &'a str {
        self.rows[self.rows.len() - 1].id()
    }

    fn takes(&self, row: &Row<'a>) -> bool {
        let newest = self.newest();
        newest.at - row.at < ONE_LINE_MS && same(&newest.what).is_some_and(|what| same(&row.what) == Some(what))
    }
}

/// What two rows have in common when they read the same.
#[derive(PartialEq)]
enum Same<'a> {
    Done(&'a Whose, &'a str),
    Failed(&'a Whose, &'a str, Option<&'a str>),
    Skipped(&'a Whose, &'a str, Option<&'a str>),
    Auto(Option<&'a str>, &'a str, Option<&'a str>),
}

/// None for what a person did or has to do, for a hand-off, for a job, and for what one answer left
/// behind: each of those is its own line.
fn same<'a>(what: &What<'a>) -> Option<Same<'a>> {
    match *what {
        What::Done(run) => Some(Same::Done(&run.whose, &run.routine_id)),
        What::Failed(run) => Some(Same::Failed(&run.whose, &run.routine_id, run.stop_reason.as_deref())),
        What::Skipped(run) => Some(Same::Skipped(&run.whose, &run.routine_id, run.stop_reason.as_deref())),
        What::Auto(r) => Some(Same::Auto(r.member_id.as_deref(), &r.title, r.rule_id.as_deref())),
        What::Waiting(_) | What::Answered(_) | What::Expired(_) | What::Stopped(_) => None,
        What::Handed(_) | What::Capped(_) | What::NotDone(_) | What::Job(..) => None,
        What::Noted(_) | What::Learned(_) | What::Moved(_) | What::Limited(_) => None,
    }
}

/// What happened on one local day.
#[derive(Clone, Debug, PartialEq)]
pub struct Day<'a> {
    /// Its local midnight.
    pub start: i64,
    pub lines: Vec<Line<'a>>,
}

/// `rows`, newest first, by local day. `day_start` answers the local midnight before a moment.
#[must_use]
pub fn days<'a>(rows: &[Row<'a>], day_start: impl Fn(i64) -> i64) -> Vec<Day<'a>> {
    let mut out: Vec<Day<'a>> = Vec::new();
    for row in rows {
        let start = day_start(row.at);
        match out.last_mut().filter(|day| day.start == start) {
            Some(day) => match day.lines.iter_mut().find(|line| line.takes(row)) {
                Some(line) => line.rows.push(*row),
                None => day.lines.push(Line { rows: vec![*row] }),
            },
            None => out.push(Day { start, lines: vec![Line { rows: vec![*row] }] }),
        }
    }
    out
}

/// Who a row is about when its member is not on the crew any more.
pub const PAST: &str = "A past teammate";

impl What<'_> {
    /// The row's first line, about the member called `name`.
    #[must_use]
    pub fn title(&self, name: &str) -> String {
        let within = if name == PAST { "a past teammate" } else { name };
        match self {
            What::Waiting(r) => match act(&r.title) {
                Some(act) => format!("{name} wants to {act}"),
                None => format!("{name} asks: {}", r.title),
            },
            What::Auto(r) => match act(&r.title) {
                Some(act) => format!("{name} was allowed to {act}"),
                None => format!("Allowed for {within}: {}", r.title),
            },
            What::Answered(r) if r.is_check() => format!("You asked {within} to check: {}", r.title),
            What::Answered(r) => {
                let edited = r.answer.as_ref().is_some_and(|a| a.edited);
                match (act(&r.title), edited, r.allowed()) {
                    (Some(act), true, _) => format!("You edited {within}'s request to {act}"),
                    (None, true, _) => format!("You edited {within}'s request: {}", r.title),
                    (Some(act), _, true) => format!("You allowed {within} to {act}"),
                    (None, _, true) => format!("You allowed {within}: {}", r.title),
                    (Some(act), _, false) => format!("You didn't allow {within} to {act}"),
                    (None, _, false) => format!("You didn't allow {within}: {}", r.title),
                }
            }
            What::Expired(r) => match act(&r.title) {
                Some(act) => format!("{name}'s request to {act} ran out"),
                None => format!("{name}'s request ran out: {}", r.title),
            },
            // One that is still going after hours did not finish either. The second line says why.
            What::Failed(run) | What::Stopped(run) => format!("{} didn't finish", routine(run)),
            What::Skipped(run) => format!("{} didn't run", routine(run)),
            What::Done(run) => format!("{name} finished {}", quoted(&run.routine_name).as_deref().unwrap_or("a routine")),
            What::Handed(handed) => handed.title(),
            What::Capped(capped) => capped.title(),
            What::NotDone(turn) => failed_words(turn),
            What::Job(work, stand) => works::title(work, *stand, name),
            What::Noted(noted) => noted.title(name),
            What::Learned(learned) => learned.title(name),
            What::Moved(moved) => moved.title(name),
            What::Limited(limited) => limited.title(name),
        }
    }
}

/// A name a person gave, in quotes: it can read like a part of the sentence. None for an empty one.
fn quoted(name: &str) -> Option<String> {
    let name = name.trim();
    (!name.is_empty()).then(|| format!("“{name}”"))
}

/// A run's routine, where a sentence starts with it.
fn routine(run: &RoutineRun) -> String {
    quoted(&run.routine_name).unwrap_or_else(|| "A routine".to_owned())
}

#[cfg(test)]
#[path = "crew_activity_tests.rs"]
mod tests;
