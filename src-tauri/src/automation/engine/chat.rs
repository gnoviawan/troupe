//! The `chat` node: one turn in a crew member's own home chat, or one message in
//! a group and the turn that answers it. The engine knows only [`MemberChats`];
//! `crew::routine_chat` is the host's.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use futures::future::BoxFuture;
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use super::nodes::{render_text, NodeError, NodeScope};
use super::Engine;
use crate::acp::config::AgentConfig;
use crate::automation::events::{arrived_text, notice_text};
use crate::automation::initiative::{Hire, KeptIdea, PlanReading, StartOutcome};
use crate::automation::model::{
    AutomationChanged, AutomationId, Node, NodeId, NodeKind, Run, RunId, Template,
};
use crate::automation::page::Notice;
use crate::automation::scope::Owner;
use crate::crew::model::MemberId;

pub(super) const UNAVAILABLE: &str = "routines_unavailable";
pub(super) const MEMBER_GONE: &str = "member_gone";
const PAUSED: &str = "paused";
/// The group takes no messages until somebody brings it back.
const ARCHIVED: &str = "archived";
/// Nobody leads the group, or who should answer is not in it any more.
const NOBODY_ANSWERS: &str = "nobody_answers";
const MEMBER_BUSY: &str = "member_busy";
const STILL_WORKING: &str = "still_working";

/// Crew members' home chats, as a routine uses them.
pub trait MemberChats: Send + Sync {
    /// The member's home folder; `None` when no such member is on the crew
    /// or the folder is unusable.
    fn home(&self, member: &MemberId) -> Option<PathBuf>;

    /// Whether the host may start no turn for the member now.
    fn paused(&self, member: &MemberId) -> bool;

    /// Whose look it is; `None` when no such member is on the crew.
    fn looker(&self, member: &MemberId) -> Option<Looker>;

    /// What the member keeps about its work. Reads files: call it where
    /// blocking is fine.
    fn notes(&self, member: &MemberId) -> Notes;

    /// What `agent_id` starts from; `None` when it is not installed here.
    fn agent(&self, agent_id: &str) -> Option<AgentConfig>;

    /// How full the plan is that `agent` runs on; `None` when it cannot be
    /// read.
    fn plan_used<'a>(&'a self, agent: &'a AgentConfig) -> BoxFuture<'a, Option<PlanReading>>;

    /// Whether one of the chats `hire` has when this is called, the home chat or
    /// the one for its own ideas, holds the turn `turn_id`: never
    /// [`StartOutcome::Sent`].
    fn find_turn(&self, hire: &Hire, turn_id: String) -> BoxFuture<'static, StartOutcome>;

    /// The rules that let the member of `hire` do something without asking.
    fn rules(&self, hire: &Hire) -> Vec<LookRule>;

    /// Has `hire`, which may act, start one of the `ideas` a look just left,
    /// if a rule covers it. Nothing else ever starts them unasked. Answers
    /// once the member's agent has the turn.
    fn act(&self, hire: Hire, ideas: Vec<KeptIdea>) -> BoxFuture<'static, ()>;

    /// Starts one turn in the member's home chat, opening the chat first
    /// when needed, and waits for the turn to end. `started` gets the chat
    /// once the member's agent took the turn. `cancel` stops the wait and
    /// the turn.
    fn post(
        &self,
        member: &MemberId,
        post: RoutinePost,
        started: TurnStarted,
        cancel: CancellationToken,
    ) -> BoxFuture<'_, Result<RoutineTurn, RoutinePostError>>;

    /// The folder all homes are in; `None` when this host has no crew.
    fn crew_folder(&self) -> Option<PathBuf>;

    /// [`Self::post`] for a group: puts the text in its conversation once for
    /// the run and waits until the turn that answers it is over. The group's
    /// queue says how long that may take, so `post.timeout` is not looked at.
    fn post_in_group(
        &self,
        to: GroupPost,
        post: RoutinePost,
        started: TurnStarted,
        cancel: CancellationToken,
    ) -> BoxFuture<'_, Result<RoutineTurn, RoutinePostError>>;
}

/// Where a group's routine posts.
#[derive(Debug, Clone)]
pub struct GroupPost {
    pub group_id: String,
    /// The member who answers; `None` for who leads the group.
    pub answers: Option<String>,
    /// Cancelled before the run is when the host goes down: the turn is not
    /// stopped then.
    pub host_stops: CancellationToken,
}

/// The member a look thinks for.
#[derive(Debug, Clone)]
pub struct Looker {
    pub hire: Hire,
    pub name: String,
    pub agent_id: String,
}

/// A rule an idea can name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LookRule {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone, Default)]
pub struct Notes {
    /// The start of ROLE.md.
    pub role: String,
    /// The end of MEMORY.md.
    pub memory: String,
}

/// Called with the chat id as soon as a turn runs in it.
pub type TurnStarted = Box<dyn FnOnce(&str) + Send>;

#[derive(Debug, Clone)]
pub struct RoutinePost {
    pub run_id: RunId,
    pub routine_id: AutomationId,
    pub routine_name: String,
    pub text: String,
    /// How long the turn may take once it started.
    pub timeout: Duration,
}

#[derive(Debug, Clone)]
pub struct RoutineTurn {
    pub chat_id: String,
    pub summary: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RoutinePostError {
    /// The member or the crew is paused.
    Paused,
    /// The chat never became free.
    Busy,
    /// The group is archived.
    Archived,
    NobodyAnswers,
    MemberGone,
    /// The chat could not take the turn; the reason is safe to show.
    Unavailable(&'static str),
    /// The turn in the group ended without an answer; safe to show as well.
    Failed(String),
    /// The turn still runs; it is left alone.
    TimedOut,
    /// The run was cancelled, and the turn with it if one had started.
    Cancelled,
}

/// Records the chat on the run and tells watchers, so a run links to its chat
/// while it works and after a crash.
fn record_start(engine: &Engine, run: &Run, project_id: &str) -> TurnStarted {
    let store = Arc::clone(&engine.store);
    let changes = engine.changes.clone();
    let run_id = run.id.clone();
    let change = AutomationChanged {
        project_id: project_id.to_string(),
        automation_id: Some(run.automation_id.clone()),
        proposed: false,
        proposed_by: None,
    };
    Box::new(move |chat_id: &str| {
        if let Err(error) = store.set_conversation(&run_id, chat_id) {
            log::warn!("[Automation] chat of run {run_id} not recorded: {error}");
        }
        let _ = changes.send(change);
    })
}

pub(super) async fn run(
    scope: &NodeScope<'_>,
    message: &Template,
    timeout_ms: u64,
    answers: Option<&str>,
) -> Result<Value, NodeError> {
    let engine = scope.run.engine;
    let run = scope.run.run;
    let Some(chats) = engine.member_chats.clone() else {
        return Err(NodeError::failed(UNAVAILABLE));
    };
    // Validation keeps chat nodes out of projects; a graph that got past it
    // must still never reach a chat.
    let Some(owner) = Owner::of(scope.run.project_id) else {
        return Err(NodeError::failed("chat_outside_crew"));
    };
    let routine_name = match engine.store.get(&run.automation_id) {
        Ok(Some(automation)) => automation.name,
        // Deleted since the run started: its cancel is on the way.
        Ok(None) => return Err(NodeError::Cancelled),
        Err(error) => {
            log::error!("[Automation] run {} routine unreadable: {error}", run.id);
            return Err(NodeError::failed("routine_unreadable"));
        }
    };
    let event = run.event.as_ref();
    let notice = event.and_then(|event| event.notice.as_ref());
    let text = match event.and_then(|event| notice_text(event, &routine_name)) {
        Some(text) => text,
        None => {
            let mut text = render_text(message, &scope.render_context(None))?;
            if let Some(event) = event {
                text.push_str("\n\n");
                text.push_str(&arrived_text(event));
            }
            text
        }
    };
    let post = RoutinePost {
        run_id: run.id.clone(),
        routine_id: run.automation_id.clone(),
        routine_name,
        text,
        timeout: Duration::from_millis(timeout_ms),
    };
    let started = record_start(engine, run, scope.run.project_id);
    let cancel = scope.run.cancel.clone();
    let posted = match owner {
        Owner::Member(member) => chats.post(&member, post, started, cancel),
        Owner::Group(group_id) => {
            let to = GroupPost {
                group_id,
                answers: answers.map(str::to_string),
                host_stops: engine.shutdown.clone(),
            };
            chats.post_in_group(to, post, started, cancel)
        }
    };
    match posted.await {
        Ok(turn) => {
            let summary = notice.map(Notice::summary).or(turn.summary);
            Ok(json!({ "chat_id": turn.chat_id, "summary": summary }))
        }
        Err(RoutinePostError::Paused) => Err(NodeError::Skipped(PAUSED)),
        Err(RoutinePostError::Busy) => Err(NodeError::Skipped(MEMBER_BUSY)),
        Err(RoutinePostError::Archived) => Err(NodeError::Skipped(ARCHIVED)),
        Err(RoutinePostError::NobodyAnswers) => Err(NodeError::failed(NOBODY_ANSWERS)),
        Err(RoutinePostError::Failed(reason)) => Err(NodeError::failed(reason)),
        Err(RoutinePostError::MemberGone) => Err(NodeError::failed(MEMBER_GONE)),
        Err(RoutinePostError::Unavailable(reason)) => Err(NodeError::failed(reason)),
        Err(RoutinePostError::TimedOut) => Err(NodeError::failed(STILL_WORKING)),
        Err(RoutinePostError::Cancelled) => Err(NodeError::Cancelled),
    }
}

/// What the last `chat` node of `nodes` (in walk order) reported.
pub(super) fn summary(nodes: &[&Node], outputs: &HashMap<NodeId, Value>) -> Option<String> {
    nodes
        .iter()
        .rev()
        .filter(|node| node.spec.kind() == NodeKind::Chat)
        .find_map(|node| outputs.get(&node.id)?["summary"].as_str())
        .map(str::to_string)
}
