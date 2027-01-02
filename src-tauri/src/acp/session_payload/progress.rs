//! How full the session's context is and the plan its agent follows: the
//! newest `usage_update` and `plan_update` records. A client that opens a
//! chat saw none of its events, so without them it shows neither until the
//! agent's next report.
//!
//! Each value is the newest by seq, so a cache can merge a backward log scan
//! with live appends in either order.

use serde::Serialize;
use serde_json::Value;

use crate::acp::opencode_status::{saved_by_opencode, Goal, UsageMarks, GOAL};
use crate::acp::session_persistence::PersistedEventRecord;

/// What a `usage_update` says about the chat. Its `rateLimit` and
/// `limitReached` stay out: they are about the moment it was sent. A report
/// that has only those comes with 0 tokens and sets nothing, as in the live
/// clients (`_onUsageUpdate`), so the last real count stays.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ContextUsage {
    pub used: u64,
    pub size: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost: Option<Value>,
    #[serde(flatten)]
    pub marks: UsageMarks,
    pub seq: u64,
}

impl ContextUsage {
    fn of_record(record: &PersistedEventRecord) -> Option<Self> {
        let count = |field: &str| {
            let count = record.payload.get(field).and_then(Value::as_u64);
            count.filter(|count| *count > 0)
        };
        Some(Self {
            used: count("used")?,
            size: count("size")?,
            cost: record.payload.get("cost").cloned(),
            marks: UsageMarks::of(&record.payload),
            seq: record.seq,
        })
    }
}

/// The entries of a `plan_update`. An empty list means "no plan any more" and
/// is sent as it is.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct SessionPlan {
    pub entries: Value,
    pub seq: u64,
}

impl SessionPlan {
    fn of_record(record: &PersistedEventRecord) -> Option<Self> {
        let entries = record.payload.get("plan")?.get("entries")?;
        entries.is_array().then(|| Self {
            entries: entries.clone(),
            seq: record.seq,
        })
    }
}

/// The newest goal a `session_info_update` set. A cleared goal is kept as
/// `None`, so an older record cannot bring it back, and is not sent.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionGoal {
    pub goal: Option<Goal>,
    pub seq: u64,
}

impl SessionGoal {
    fn of_record(record: &PersistedEventRecord) -> Option<Self> {
        let goal = record.payload.get(GOAL)?;
        Some(Self {
            goal: if goal.is_null() {
                None
            } else {
                Some(Goal::of(goal)?)
            },
            seq: record.seq,
        })
    }

    fn is_unset(goal: &Option<Self>) -> bool {
        goal.as_ref().is_none_or(|goal| goal.goal.is_none())
    }

    fn serialize<S: serde::Serializer>(goal: &Option<Self>, out: S) -> Result<S::Ok, S::Error> {
        goal.as_ref()
            .and_then(|goal| goal.goal.as_ref())
            .serialize(out)
    }
}

/// The payload's `usage` and `plan`, each absent when no record set it.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct SessionProgress {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage: Option<ContextUsage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan: Option<SessionPlan>,
    #[serde(
        skip_serializing_if = "SessionGoal::is_unset",
        serialize_with = "SessionGoal::serialize"
    )]
    pub goal: Option<SessionGoal>,
}

impl SessionProgress {
    /// What one record sets; records of other types set nothing.
    #[must_use]
    pub fn of_record(record: &PersistedEventRecord) -> Self {
        match record.type_.as_str() {
            "usage_update" => Self {
                usage: ContextUsage::of_record(record),
                ..Self::default()
            },
            "plan_update" => Self {
                plan: SessionPlan::of_record(record),
                ..Self::default()
            },
            "session_info_update" => Self {
                goal: SessionGoal::of_record(record),
                ..Self::default()
            },
            _ => Self::default(),
        }
    }

    /// The newest values in seq-sorted `records`.
    #[must_use]
    pub fn of_records(records: &[PersistedEventRecord]) -> Self {
        let mut progress = Self::default();
        for record in records.iter().rev() {
            progress.merge(Self::of_record(record));
            if progress.is_complete() {
                break;
            }
        }
        progress
    }

    /// Keep the newer of each value.
    pub fn merge(&mut self, other: Self) {
        if other.usage.as_ref().map(|usage| usage.seq) > self.usage.as_ref().map(|usage| usage.seq)
        {
            self.usage = other.usage;
        }
        if other.plan.as_ref().map(|plan| plan.seq) > self.plan.as_ref().map(|plan| plan.seq) {
            self.plan = other.plan;
        }
        if other.goal.as_ref().map(|goal| goal.seq) > self.goal.as_ref().map(|goal| goal.seq) {
            self.goal = other.goal;
        }
    }

    /// Both values are set, so no older record can change them. Only an
    /// agent that reports usage once per turn has goals.
    #[must_use]
    pub fn is_complete(&self) -> bool {
        self.plan.is_some()
            && self
                .usage
                .as_ref()
                .is_some_and(|usage| !usage.marks.per_turn || self.goal.is_some())
    }

    /// Read usage saved before the host marked it by the agent that saved it.
    #[must_use]
    pub fn saved_under(mut self, namespace: Option<&str>) -> Self {
        if let Some(usage) = self.usage.as_mut() {
            usage.marks.per_turn |= saved_by_opencode(namespace);
        }
        self
    }
}
