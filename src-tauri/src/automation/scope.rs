//! Whose automation it is. `Automation.project_id` holds either a project id
//! or `crew:<memberId>`: a crew member's routine. The key is parsed here and
//! nowhere else.

use serde::{Deserialize, Serialize};

use super::model::{
    Automation, Isolation, Issue, IssueCode, Node, NodeKind, NodeSpec, Op, Purpose, Trigger,
};
use crate::crew::model::MemberId;

/// What a member's key starts with. Project ids never do: [`create`] refuses
/// one that does.
///
/// [`create`]: super::service::AutomationService::create
pub const MEMBER_PREFIX: &str = "crew:";

pub const CHAT_DEFAULT_TIMEOUT_MS: u64 = 2 * 60 * 60 * 1000;
pub const CHAT_MIN_TIMEOUT_MS: u64 = 60_000;
pub const CHAT_MAX_TIMEOUT_MS: u64 = 24 * 60 * 60 * 1000;

pub(super) fn default_chat_timeout_ms() -> u64 {
    CHAT_DEFAULT_TIMEOUT_MS
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    Project(String),
    Member(MemberId),
}

impl Scope {
    /// Reads an automation's `project_id`. A `crew:` key with an invalid
    /// member id reads as a project no host has.
    pub fn parse(project_id: &str) -> Self {
        project_id
            .strip_prefix(MEMBER_PREFIX)
            .and_then(|id| MemberId::parse(id).ok())
            .map_or_else(|| Self::Project(project_id.to_string()), Self::Member)
    }

    /// The `project_id` of `member`'s automations.
    pub fn member_key(member: &MemberId) -> String {
        format!("{MEMBER_PREFIX}{member}")
    }

    pub fn member(project_id: &str) -> Option<MemberId> {
        match Self::parse(project_id) {
            Self::Member(member) => Some(member),
            Self::Project(_) => None,
        }
    }
}

/// What happens to a slot that passed while the host was asleep or off.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Missed {
    /// One run when the host is back, however many slots passed.
    #[default]
    RunOnce,
    /// No run: a slot more than 15 minutes late is recorded `skipped`.
    Skip,
}

impl Missed {
    pub fn is_run_once(&self) -> bool {
        *self == Self::RunOnce
    }
}

pub const MISSED_AFTER_MS: i64 = 15 * 60 * 1000;

/// The rules that depend on the scope: a `chat` node needs a member, a `look`
/// node needs a member's look, and a member's routine runs only nodes that
/// keep the member's role, apps and approvals.
pub(super) fn check(automation: &Automation, issues: &mut Vec<Issue>) {
    let member = Scope::member(&automation.project_id).is_some();
    let mut push = |node: Option<&Node>, code, message: String| {
        issues.push(Issue {
            node_id: node.map(|n| n.id.clone()),
            code,
            message,
        });
    };
    for node in &automation.graph.nodes {
        let kind = node.spec.kind();
        if kind == NodeKind::Chat && !member {
            push(
                Some(node),
                IssueCode::ChatOutsideCrew,
                format!(
                    "{} is a chat node; only a crew member's routine has one",
                    node.id
                ),
            );
        }
        if kind == NodeKind::Look && !(member && automation.purpose == Purpose::Look) {
            push(
                Some(node),
                IssueCode::NodeNotAllowedInRoutine,
                format!("{} is a look node; only Troupe makes those", node.id),
            );
        } else if member && !allowed(kind, automation.purpose) {
            push(
                Some(node),
                IssueCode::NodeNotAllowedInRoutine,
                format!(
                    "{} would run without the member's role, apps and approvals; a routine uses chat, condition, transform, wait, fail, merge and approval",
                    node.id
                ),
            );
        }
        if let NodeSpec::Chat { timeout_ms, .. } = &node.spec {
            if !(CHAT_MIN_TIMEOUT_MS..=CHAT_MAX_TIMEOUT_MS).contains(timeout_ms) {
                push(
                    Some(node),
                    IssueCode::ChatTimeoutOutOfRange,
                    format!(
                        "timeout_ms must be {CHAT_MIN_TIMEOUT_MS}..={CHAT_MAX_TIMEOUT_MS} (1 minute to 24 hours), got {timeout_ms}"
                    ),
                );
            }
        }
    }
    if member && automation.isolation == Isolation::WorktreePerRun {
        push(
            None,
            IssueCode::WorktreeInRoutine,
            "a routine runs in the member's home folder, not in a worktree".to_string(),
        );
    }
}

fn allowed(kind: NodeKind, purpose: Purpose) -> bool {
    match kind {
        NodeKind::Look => purpose == Purpose::Look,
        NodeKind::Chat
        | NodeKind::Condition
        | NodeKind::Transform
        | NodeKind::Wait
        | NodeKind::Fail
        | NodeKind::Merge
        | NodeKind::Approval => purpose == Purpose::Routine,
        NodeKind::Agent | NodeKind::Http | NodeKind::McpTool | NodeKind::ForEach => false,
    }
}

/// Whether `ops` put a `chat` or `look` node into a graph. Refused outright
/// for a project's automation, where it could never be approved and clients
/// built before the node exists could not read the project's list.
pub(super) fn ops_add_chat(ops: &[Op]) -> bool {
    ops.iter().any(|op| {
        let spec = match op {
            Op::AddNode { node } => Some(&node.spec),
            Op::UpdateNode { spec, .. } => spec.as_ref(),
            _ => None,
        };
        spec.is_some_and(|spec| matches!(spec.kind(), NodeKind::Chat | NodeKind::Look))
    })
}

/// Whether `ops` make an app's events the trigger, refused for a project's
/// automation for the same reasons.
pub(super) fn ops_watch_app(ops: &[Op]) -> bool {
    ops.iter().any(|op| {
        matches!(
            op,
            Op::SetTrigger {
                trigger: Trigger::Event { .. }
            }
        )
    })
}
