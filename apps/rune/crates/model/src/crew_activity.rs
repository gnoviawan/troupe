//! The Activity feed: what the crew asked, sent, finished and failed at over the last days, read
//! from the approval ledger and the routine runs.

use crate::crew_requests::{ApprovalRequest, RequestState};
use crate::crew_routines::{RoutineRun, RunStatus};

/// How far back the feed goes.
pub const KEEP_MS: i64 = 7 * 24 * 3_600_000;
pub const MAX_ROWS: usize = 200;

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
            Filter::Sent => "Sent for you",
            Filter::Failed => "Failed",
        }
    }

    #[must_use]
    pub fn takes(self, row: &Row) -> bool {
        match self {
            Filter::All => true,
            Filter::NeedsYou => matches!(row.what, What::Waiting(_)),
            Filter::Sent => matches!(row.what, What::Auto(_)),
            Filter::Failed => matches!(row.what, What::Failed(_)),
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
    Failed(&'a RoutineRun),
    Done(&'a RoutineRun),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row<'a> {
    pub at: i64,
    pub what: What<'a>,
}

/// Everything of the last [`KEEP_MS`], newest first. A request that still waits is always in it.
/// `member` keeps one member's; `owner` names the member behind a request.
#[must_use]
pub fn feed<'a>(
    requests: &'a [ApprovalRequest],
    runs: &'a [RoutineRun],
    now: i64,
    member: Option<&str>,
    owner: impl Fn(&ApprovalRequest) -> Option<&'a str>,
) -> Vec<Row<'a>> {
    let since = now - KEEP_MS;
    let asked = requests.iter().filter(|r| member.is_none() || owner(r) == member).filter_map(|r| {
        let what = match r.state {
            RequestState::Pending => What::Waiting(r),
            RequestState::AutoAllowed => What::Auto(r),
            RequestState::Answered => What::Answered(r),
            RequestState::Expired | RequestState::Other => return None,
        };
        let at = if r.is_pending() {
            r.created_at
        } else {
            r.resolved_at.or(r.answer.as_ref().map(|a| a.at)).unwrap_or(r.created_at)
        };
        let at = i64::try_from(at).unwrap_or(i64::MAX);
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
    let mut out: Vec<Row<'a>> = asked.chain(ran).collect();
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

impl What<'_> {
    /// The row's first line, about the member called `name`.
    #[must_use]
    pub fn title(&self, name: &str) -> String {
        match self {
            What::Waiting(r) => match act(&r.title) {
                Some(act) => format!("{name} wants to {act}"),
                None => format!("{name} asks: {}", r.title),
            },
            What::Auto(r) => match act(&r.title) {
                Some(act) => format!("{name} was allowed to {act}"),
                None => format!("Allowed for {name}: {}", r.title),
            },
            What::Answered(r) => {
                let edited = r.answer.as_ref().is_some_and(|a| a.edited);
                match (act(&r.title), edited, r.allowed()) {
                    (Some(act), true, _) => format!("You edited {name}'s request to {act}"),
                    (None, true, _) => format!("You edited {name}'s request: {}", r.title),
                    (Some(act), _, true) => format!("You allowed {name} to {act}"),
                    (None, _, true) => format!("You allowed {name}: {}", r.title),
                    (Some(act), _, false) => format!("You didn't allow {name} to {act}"),
                    (None, _, false) => format!("You didn't allow {name}: {}", r.title),
                }
            }
            What::Failed(run) => format!("{} stopped", run.routine_name),
            What::Done(run) => format!("{name} · {}", run.routine_name),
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
fn act(title: &str) -> Option<String> {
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
