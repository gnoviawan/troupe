//! Whose automation it is. `Automation.project_id` holds a project id, or
//! `crew:<memberId>` for a crew member's routine, or `crew:group:<groupId>` for
//! a group's. The key is parsed here and nowhere else. Whoever only wants to know
//! that a key is no project's asks [`Scope::is_crews`]: a question for the member
//! lets a call of a project reach a group's routine.

use serde::ser::SerializeMap;
use serde::{Deserialize, Serialize, Serializer};

use super::model::{
    Automation, Isolation, Issue, IssueCode, Node, NodeKind, NodeSpec, Op, Purpose, Trigger,
};
use crate::crew::model::{validate_slug, MemberId};

/// What the key of a member or a group starts with. Project ids never do:
/// [`create`] refuses one that does.
///
/// [`create`]: super::service::AutomationService::create
pub const CREW_PREFIX: &str = "crew:";
/// What a group's key starts with. No member's does: its id has no colon.
const GROUP_PREFIX: &str = "crew:group:";

pub const CHAT_DEFAULT_TIMEOUT_MS: u64 = 2 * 60 * 60 * 1000;
pub const CHAT_MIN_TIMEOUT_MS: u64 = 60_000;
pub const CHAT_MAX_TIMEOUT_MS: u64 = 24 * 60 * 60 * 1000;

pub(super) fn default_chat_timeout_ms() -> u64 {
    CHAT_DEFAULT_TIMEOUT_MS
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    Project(String),
    Crew(Owner),
}

/// Who of the crew has an automation. On the wire it is `memberId` or
/// `groupId`, whichever it is.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Owner {
    Member(MemberId),
    /// The id of a group. It owns the routine and not who leads it.
    Group(String),
}

impl Scope {
    /// Reads an automation's `project_id`. A `crew:` key with an invalid
    /// id reads as a project no host has.
    pub fn parse(project_id: &str) -> Self {
        Owner::of(project_id).map_or_else(|| Self::Project(project_id.to_string()), Self::Crew)
    }

    /// The `project_id` of `member`'s automations.
    pub fn member_key(member: &MemberId) -> String {
        format!("{CREW_PREFIX}{member}")
    }

    /// The member who has it; `None` also for a group's. See
    /// [`Self::is_crews`].
    pub fn member(project_id: &str) -> Option<MemberId> {
        match Self::parse(project_id) {
            Self::Crew(Owner::Member(member)) => Some(member),
            Self::Crew(Owner::Group(_)) | Self::Project(_) => None,
        }
    }

    /// Whether it is the crew's, and so no project's, also when the id behind
    /// the prefix is no longer one.
    #[must_use]
    pub fn is_crews(project_id: &str) -> bool {
        project_id.starts_with(CREW_PREFIX)
    }
}

impl Owner {
    /// Who of the crew has the automations of `project_id`.
    pub fn of(project_id: &str) -> Option<Self> {
        if let Some(group) = project_id.strip_prefix(GROUP_PREFIX) {
            return validate_slug("group", group)
                .is_ok()
                .then(|| Self::Group(group.to_string()));
        }
        let member = project_id.strip_prefix(CREW_PREFIX)?;
        MemberId::parse(member).ok().map(Self::Member)
    }

    /// The `project_id` of its automations.
    #[must_use]
    pub fn key(&self) -> String {
        match self {
            Self::Member(member) => Scope::member_key(member),
            Self::Group(group) => format!("{GROUP_PREFIX}{group}"),
        }
    }

    /// The id by itself, for a log.
    #[must_use]
    pub fn id(&self) -> &str {
        match self {
            Self::Member(member) => member.as_str(),
            Self::Group(group) => group,
        }
    }
}

impl From<&MemberId> for Owner {
    fn from(member: &MemberId) -> Self {
        Self::Member(member.clone())
    }
}

impl Serialize for Owner {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let name = match self {
            Self::Member(_) => "memberId",
            Self::Group(_) => "groupId",
        };
        let mut map = serializer.serialize_map(Some(1))?;
        map.serialize_entry(name, self.id())?;
        map.end()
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

/// The rules that depend on the scope: a `chat` node needs a member or a group,
/// a `look` node needs a member's look, and a routine runs only nodes that keep
/// the member's role, apps and approvals.
pub(super) fn check(automation: &Automation, issues: &mut Vec<Issue>) {
    let owner = Owner::of(&automation.project_id);
    let is_crews = owner.is_some();
    let may_look = matches!(owner, Some(Owner::Member(_))) && automation.purpose == Purpose::Look;
    let mut push = |node: Option<&Node>, code, message: String| {
        issues.push(Issue {
            node_id: node.map(|n| n.id.clone()),
            code,
            message,
        });
    };
    for node in &automation.graph.nodes {
        let kind = node.spec.kind();
        if kind == NodeKind::Chat && !is_crews {
            push(
                Some(node),
                IssueCode::ChatOutsideCrew,
                format!(
                    "{} is a chat node; only a crew member's routine has one",
                    node.id
                ),
            );
        }
        if kind == NodeKind::Look && !may_look {
            push(
                Some(node),
                IssueCode::NodeNotAllowedInRoutine,
                format!("{} is a look node; only Troupe makes those", node.id),
            );
        } else if is_crews && !allowed(kind, automation.purpose) {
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
    if is_crews && automation.isolation == Isolation::WorktreePerRun {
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
