//! The Activity feed: what the crew asked, sent, finished and failed at over the last days, read
//! from the approval ledger, the routine runs and the hand-offs.

use crate::crew_handoffs::{Capped, HandOffs, Handed, failed_words};
use crate::crew_requests::{ApprovalRequest, RequestState};
use crate::crew_rooms::Turn;
use crate::crew_routines::{RoutineRun, RunStatus};

/// How far back the feed goes.
pub const KEEP_MS: i64 = 7 * 24 * 3_600_000;
pub const MAX_ROWS: usize = 200;
/// The most resolved requests the host lists, those of Code chats included.
pub const RESOLVED_LISTED: usize = 50;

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
            Filter::Sent => "On their own",
            Filter::Failed => "Failed",
        }
    }

    #[must_use]
    pub fn takes(self, row: &Row) -> bool {
        match self {
            Filter::All => true,
            Filter::NeedsYou => matches!(row.what, What::Waiting(_)),
            Filter::Sent => matches!(row.what, What::Auto(_)),
            Filter::Failed => matches!(row.what, What::Failed(_) | What::NotDone(_)),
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
    /// What one turn handed to others.
    Handed(&'a Handed<'a>),
    /// A request that reached its hand-off limit.
    Capped(&'a Capped<'a>),
    /// A hand-off that failed.
    NotDone(&'a Turn),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row<'a> {
    pub at: i64,
    pub what: What<'a>,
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
/// `member` keeps one member's; `owner` names the member on the crew behind a request. The ledger
/// also has every Code chat's requests, which name no member and are left out.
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
    let ran = runs.iter().filter(|run| member.is_none_or(|id| run.member_id == id)).filter_map(|run| {
        let what = match run.status {
            RunStatus::Failed => What::Failed(run),
            RunStatus::Succeeded => What::Done(run),
            _ => return None,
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

/// The rows a segment lists.
#[must_use]
pub fn shown<'a>(rows: &[Row<'a>], filter: Filter) -> Vec<Row<'a>> {
    rows.iter().filter(|row| filter.takes(row)).take(MAX_ROWS).copied().collect()
}

#[must_use]
pub fn count(rows: &[Row], filter: Filter) -> usize {
    rows.iter().filter(|row| filter.takes(row)).count()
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
            // One that never started or is still going after hours did not finish either.
            What::Failed(run) => format!("{} didn't finish", run.routine_name),
            What::Done(run) => format!("{name} · {}", run.routine_name),
            What::Handed(handed) => handed.title(),
            What::Capped(capped) => capped.title(),
            What::NotDone(turn) => failed_words(turn),
        }
    }
}

/// Words a request's title starts with when it says what the member would do.
const VERBS: [&str; 32] = [
    "add", "answer", "archive", "book", "call", "change", "create", "delete", "draft", "edit", "fetch", "forward",
    "label", "make", "move", "open", "pay", "post", "publish", "read", "refund", "remove", "rename", "reply", "run",
    "schedule", "search", "send", "share", "update", "upload", "write",
];

/// What a title asks to do, to follow "wants to". The member writes the title, so one that is
/// not a plain "Send the reply" or "wants to post" is None, and is quoted as it stands.
pub(crate) fn act(title: &str) -> Option<String> {
    let title = title.trim();
    if let Some(rest) = title.strip_prefix("wants to ") {
        return Some(rest.to_owned());
    }
    let (first, rest) = title.split_once(' ')?;
    let first = first.to_lowercase();
    VERBS.contains(&first.as_str()).then(|| format!("{first} {rest}"))
}

#[cfg(test)]
#[path = "crew_activity_tests.rs"]
mod tests;
