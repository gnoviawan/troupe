//! The per-root-chat sub-agent task graph: dependency validation and state
//! transitions only. The engine owns every start, stop and wake side effect.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;

use crate::acp::orchestrator::run::{CallerRef, RunId, StartRequest};
use crate::acp::subagents::SubagentWorkspaceMode;
use crate::acp::work_turn::WorkTurn;

/// Unsettled graph tasks one chat may hold at once.
pub(crate) const MAX_UNSETTLED_TASKS: usize = 32;
/// Characters of one dependency result inlined in a dependent task prompt.
pub(crate) const DEPENDENCY_RESULT_CHARS: usize = 4_000;

/// Host-minted task id, `task-<12 hex>`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TaskId(pub String);

impl TaskId {
    pub(crate) fn mint() -> Self {
        Self(format!(
            "task-{}",
            &uuid::Uuid::new_v4().simple().to_string()[..12]
        ))
    }
}

/// The graph state one task is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskState {
    /// At least one dependency has not succeeded yet.
    Waiting,
    /// Every dependency succeeded; the host has not given it a run yet.
    Queued,
    /// The host gave it a run id and is starting or running it.
    Running,
    Succeeded,
    Failed,
    Cancelled,
    /// A dependency did not succeed, so the task never starts.
    Blocked,
}

impl TaskState {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Waiting => "waiting",
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
            Self::Blocked => "blocked",
        }
    }

    fn is_unsettled(self) -> bool {
        matches!(self, Self::Waiting | Self::Queued | Self::Running)
    }
}

/// One task in a `subagent_task_create` batch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskSpec {
    pub key: String,
    pub title: String,
    pub task: String,
    pub agent: String,
    pub(crate) workspace: SubagentWorkspaceMode,
    pub model: Option<String>,
    /// Keys of tasks in the same batch, keys of earlier tasks, or existing task ids.
    pub depends_on: Vec<String>,
}

impl TaskSpec {
    /// The raw start request, before dependency results are folded in.
    pub(crate) fn start_request(&self) -> StartRequest {
        StartRequest {
            agent: self.agent.clone(),
            task: self.task.clone(),
            workspace: self.workspace,
            title: Some(self.title.clone()),
            model: self.model.clone(),
        }
    }
}

/// A task id and title, for deterministic effects and wake text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TaskEffect {
    pub(crate) task_id: TaskId,
    pub(crate) title: String,
}

/// A task as the parent-facing tools report it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskSnapshot {
    pub task_id: TaskId,
    pub key: String,
    pub title: String,
    pub state: TaskState,
    /// Canonical dependency task ids.
    pub depends_on: Vec<TaskId>,
    pub subagent_id: Option<RunId>,
    pub ended_at: Option<u64>,
}

/// Everything the engine needs for one start attempt.
pub(crate) struct PlannedTask {
    pub(crate) caller: CallerRef,
    pub(crate) work: WorkTurn,
    pub(crate) request: StartRequest,
}

/// How the run behind a task ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TaskRunOutcome {
    Completed { result: Option<String>, at_ms: u64 },
    Failed { at_ms: u64 },
    Cancelled { at_ms: u64 },
}

impl TaskRunOutcome {
    fn at_ms(&self) -> u64 {
        match self {
            Self::Completed { at_ms, .. } | Self::Failed { at_ms } | Self::Cancelled { at_ms } => {
                *at_ms
            }
        }
    }
}

/// What one run settle changed in the graph.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct TaskSettleEffects {
    /// Queued tasks this call claimed for the engine to start.
    pub(crate) ready: Vec<TaskEffect>,
    /// Tasks this settle blocked, transitively and in insertion order.
    pub(crate) blocked: Vec<TaskEffect>,
    pub(crate) changed: bool,
    pub(crate) succeeded: usize,
    pub(crate) total: usize,
}

/// What `subagent_task_cancel` did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TaskCancelOutcome {
    Cancelled,
    StopRequested,
    AlreadyEnded,
}

impl TaskCancelOutcome {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Cancelled => "cancelled",
            Self::StopRequested => "stop_requested",
            Self::AlreadyEnded => "already_ended",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TaskCancellation {
    pub(crate) outcome: TaskCancelOutcome,
    /// The run the engine must stop for a running task.
    pub(crate) run: Option<RunId>,
    pub(crate) blocked: Vec<TaskEffect>,
}

/// A graph validation or lookup refusal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskGraphError {
    InvalidInput(&'static str),
    UnknownDependency(String),
    DuplicateKey(String),
    Cycle,
    TooMany { max: usize },
    NotFound,
}

impl std::fmt::Display for TaskGraphError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidInput(field) => write!(f, "invalid {field}"),
            Self::UnknownDependency(dep) => write!(f, "unknown task dependency {dep}"),
            Self::DuplicateKey(key) => write!(f, "duplicate task key {key}"),
            Self::Cycle => f.write_str("task dependencies contain a cycle"),
            Self::TooMany { max } => write!(f, "too many unsettled graph tasks (max {max})"),
            Self::NotFound => f.write_str("no such task in this chat"),
        }
    }
}

struct GraphTask {
    spec: TaskSpec,
    caller: CallerRef,
    /// The chat turn that created it.
    work: WorkTurn,
    depends_on: Vec<TaskId>,
    state: TaskState,
    run: Option<RunId>,
    result: Option<String>,
    ended_at: Option<u64>,
    start_claimed: bool,
}

impl GraphTask {
    fn effect(&self, task_id: &TaskId) -> TaskEffect {
        TaskEffect {
            task_id: task_id.clone(),
            title: self.spec.title.clone(),
        }
    }

    fn snapshot(&self, task_id: &TaskId) -> TaskSnapshot {
        TaskSnapshot {
            task_id: task_id.clone(),
            key: self.spec.key.clone(),
            title: self.spec.title.clone(),
            state: self.state,
            depends_on: self.depends_on.clone(),
            subagent_id: self.run.clone(),
            ended_at: self.ended_at,
        }
    }
}

/// One root chat's task graph. Every mutation is atomic and synchronous;
/// capacity, spawning and waking belong to the engine.
#[derive(Default)]
pub(crate) struct TaskGraph {
    tasks: BTreeMap<TaskId, GraphTask>,
    keys: HashMap<String, TaskId>,
    order: Vec<TaskId>,
}

impl TaskGraph {
    /// Add one atomic batch. `dependsOn` entries may name a key in the batch,
    /// a key already in the graph, or an existing task id.
    pub(crate) fn add_tasks(
        &mut self,
        caller: CallerRef,
        specs: Vec<TaskSpec>,
    ) -> Result<Vec<TaskId>, TaskGraphError> {
        if specs.is_empty() {
            return Err(TaskGraphError::InvalidInput("tasks"));
        }
        let unsettled = self
            .tasks
            .values()
            .filter(|task| task.state.is_unsettled())
            .count();
        if unsettled + specs.len() > MAX_UNSETTLED_TASKS {
            return Err(TaskGraphError::TooMany {
                max: MAX_UNSETTLED_TASKS,
            });
        }
        let mut batch_keys = HashMap::new();
        for (index, spec) in specs.iter().enumerate() {
            if spec.key.trim().is_empty() {
                return Err(TaskGraphError::InvalidInput("key"));
            }
            if self.keys.contains_key(&spec.key) {
                return Err(TaskGraphError::DuplicateKey(spec.key.clone()));
            }
            if batch_keys.insert(spec.key.clone(), index).is_some() {
                return Err(TaskGraphError::DuplicateKey(spec.key.clone()));
            }
        }
        let mut batch_dependencies: Vec<Vec<usize>> = vec![Vec::new(); specs.len()];
        for (index, spec) in specs.iter().enumerate() {
            for dep in &spec.depends_on {
                if dep.trim().is_empty() {
                    return Err(TaskGraphError::InvalidInput("dependsOn"));
                }
                if let Some(dep_index) = batch_keys.get(dep) {
                    batch_dependencies[index].push(*dep_index);
                    continue;
                }
                let known_key = self.keys.contains_key(dep);
                let known_id = self.tasks.contains_key(&TaskId(dep.clone()));
                if !known_key && !known_id {
                    return Err(TaskGraphError::UnknownDependency(dep.clone()));
                }
            }
        }
        refuse_cycles(&batch_dependencies)?;

        let mut ids = Vec::new();
        for _ in &specs {
            let id = loop {
                let candidate = TaskId::mint();
                if !self.tasks.contains_key(&candidate) && !ids.contains(&candidate) {
                    break candidate;
                }
            };
            ids.push(id);
        }
        for ((spec, id), owner) in specs
            .into_iter()
            .zip(ids.iter())
            .zip(std::iter::repeat(caller))
        {
            let mut depends_on = Vec::new();
            for dep in &spec.depends_on {
                let resolved = if let Some(index) = batch_keys.get(dep) {
                    ids[*index].clone()
                } else if let Some(existing) = self.keys.get(dep) {
                    existing.clone()
                } else {
                    TaskId(dep.clone())
                };
                if !depends_on.contains(&resolved) {
                    depends_on.push(resolved);
                }
            }
            let dead_dependency = depends_on.iter().any(|dep| {
                self.tasks.get(dep).is_some_and(|dep| {
                    matches!(
                        dep.state,
                        TaskState::Failed | TaskState::Cancelled | TaskState::Blocked
                    )
                })
            });
            self.keys.insert(spec.key.clone(), id.clone());
            self.order.push(id.clone());
            self.tasks.insert(
                id.clone(),
                GraphTask {
                    spec,
                    work: WorkTurn::of_chat(&owner.session.0),
                    caller: owner,
                    depends_on,
                    state: if dead_dependency {
                        TaskState::Blocked
                    } else {
                        TaskState::Waiting
                    },
                    run: None,
                    result: None,
                    ended_at: None,
                    start_claimed: false,
                },
            );
        }
        Ok(ids)
    }

    /// Promote waiting tasks whose dependencies all succeeded, then claim
    /// every unclaimed queued task for a start attempt. Claimed tasks stay
    /// parked until [`release_parked`](Self::release_parked) runs on a settle.
    pub(crate) fn ready(&mut self) -> Vec<TaskEffect> {
        let order = self.order.clone();
        for id in &order {
            let deps_succeeded = self.tasks.get(id).is_some_and(|task| {
                task.state == TaskState::Waiting
                    && task.depends_on.iter().all(|dep| {
                        self.tasks
                            .get(dep)
                            .is_some_and(|dep| dep.state == TaskState::Succeeded)
                    })
            });
            if deps_succeeded {
                if let Some(task) = self.tasks.get_mut(id) {
                    task.state = TaskState::Queued;
                }
            }
        }
        let mut ready = Vec::new();
        for id in &order {
            if let Some(task) = self.tasks.get_mut(id) {
                if task.state == TaskState::Queued && !task.start_claimed {
                    task.start_claimed = true;
                    ready.push(task.effect(id));
                }
            }
        }
        ready
    }

    /// Build the dependent prompt at start time, with each dependency result
    /// tail-capped to [`DEPENDENCY_RESULT_CHARS`].
    pub(crate) fn plan(&self, task_id: &TaskId) -> Option<PlannedTask> {
        let task = self.tasks.get(task_id)?;
        (task.state == TaskState::Queued).then(|| PlannedTask {
            caller: task.caller.clone(),
            work: task.work.clone(),
            request: StartRequest {
                agent: task.spec.agent.clone(),
                task: self.prompt_for(task),
                workspace: task.spec.workspace,
                title: Some(task.spec.title.clone()),
                model: task.spec.model.clone(),
            },
        })
    }

    fn prompt_for(&self, task: &GraphTask) -> String {
        if task.depends_on.is_empty() {
            return task.spec.task.clone();
        }
        let mut prompt = task.spec.task.clone();
        prompt.push_str("\n\nResults of the tasks this depends on:");
        for dep_id in &task.depends_on {
            let Some(dep) = self.tasks.get(dep_id) else {
                continue;
            };
            let result = dep.result.as_deref().unwrap_or("(no result)");
            let (result, cut) = tail_chars(result, DEPENDENCY_RESULT_CHARS);
            let _ = write!(prompt, "\n\n## {}\n", dep.spec.title);
            if cut {
                let _ = writeln!(
                    prompt,
                    "[Truncated to the last {DEPENDENCY_RESULT_CHARS} characters.]"
                );
            }
            prompt.push_str(result);
        }
        prompt
    }

    /// Attach the pre-minted run id before the engine starts the child, so a
    /// start that fails after announcing still settles this same task.
    pub(crate) fn mark_running(&mut self, task_id: &TaskId, run: RunId) -> bool {
        let Some(task) = self.tasks.get_mut(task_id) else {
            return false;
        };
        if task.state != TaskState::Queued {
            return false;
        }
        task.state = TaskState::Running;
        task.run = Some(run);
        task.start_claimed = false;
        true
    }

    /// Mark a still-queued task failed when pre-launch checks refuse it before
    /// a capacity reservation is taken, blocking its dependents in order.
    pub(crate) fn fail_queued(&mut self, task_id: &TaskId, at_ms: u64) {
        let Some(task) = self.tasks.get_mut(task_id) else {
            return;
        };
        if task.state != TaskState::Queued {
            return;
        }
        task.state = TaskState::Failed;
        task.ended_at = Some(at_ms);
        task.start_claimed = false;
        let mut blocked = Vec::new();
        self.block_dependents(task_id, at_ms, &mut blocked);
    }

    /// A run settled and freed capacity: make parked queued tasks claimable.
    pub(crate) fn release_parked(&mut self) {
        for task in self.tasks.values_mut() {
            if task.state == TaskState::Queued {
                task.start_claimed = false;
            }
        }
    }

    /// Settle the task that owns `run`, block its dependents when it did not
    /// complete, and claim every task that is ready afterwards.
    pub(crate) fn on_run_settled(
        &mut self,
        run: &RunId,
        outcome: TaskRunOutcome,
    ) -> TaskSettleEffects {
        let Some(task_id) = self
            .tasks
            .iter()
            .find_map(|(id, task)| (task.run.as_ref() == Some(run)).then(|| id.clone()))
        else {
            return self.effects(Vec::new(), Vec::new(), false);
        };
        let at_ms = outcome.at_ms();
        {
            let Some(task) = self.tasks.get_mut(&task_id) else {
                return self.effects(Vec::new(), Vec::new(), false);
            };
            if task.state != TaskState::Running {
                return self.effects(Vec::new(), Vec::new(), false);
            }
            match outcome {
                TaskRunOutcome::Completed { result, .. } => {
                    task.state = TaskState::Succeeded;
                    task.result = result;
                }
                TaskRunOutcome::Failed { .. } => task.state = TaskState::Failed,
                TaskRunOutcome::Cancelled { .. } => task.state = TaskState::Cancelled,
            }
            task.ended_at = Some(at_ms);
        }
        let mut blocked = Vec::new();
        let succeeded = self
            .tasks
            .get(&task_id)
            .is_some_and(|task| task.state == TaskState::Succeeded);
        if !succeeded {
            self.block_dependents(&task_id, at_ms, &mut blocked);
        }
        self.release_parked();
        let ready = self.ready();
        self.effects(ready, blocked, true)
    }

    /// Cancel a waiting or queued task, or mark a running one cancelled and
    /// return the run the engine must stop. Dependents are blocked at once.
    pub(crate) fn cancel(
        &mut self,
        task_id: &TaskId,
        at_ms: u64,
    ) -> Result<TaskCancellation, TaskGraphError> {
        let Some(task) = self.tasks.get_mut(task_id) else {
            return Err(TaskGraphError::NotFound);
        };
        let (outcome, run) = match task.state {
            TaskState::Waiting | TaskState::Queued => (TaskCancelOutcome::Cancelled, None),
            TaskState::Running => (TaskCancelOutcome::StopRequested, task.run.clone()),
            TaskState::Succeeded
            | TaskState::Failed
            | TaskState::Cancelled
            | TaskState::Blocked => {
                return Ok(TaskCancellation {
                    outcome: TaskCancelOutcome::AlreadyEnded,
                    run: None,
                    blocked: Vec::new(),
                });
            }
        };
        task.state = TaskState::Cancelled;
        task.ended_at = Some(at_ms);
        task.start_claimed = false;
        let mut blocked = Vec::new();
        self.block_dependents(task_id, at_ms, &mut blocked);
        Ok(TaskCancellation {
            outcome,
            run,
            blocked,
        })
    }

    /// Cancel every task the callers in `sessions` created that has no run
    /// yet. Returns how many.
    pub(crate) fn cancel_unstarted_of(&mut self, sessions: &HashSet<String>, at_ms: u64) -> usize {
        self.cancel_unstarted(at_ms, |task| sessions.contains(&task.caller.session.0))
    }

    /// The same for the tasks whose work `is_its` names.
    pub(crate) fn cancel_unstarted_for(
        &mut self,
        is_its: impl Fn(&WorkTurn) -> bool,
        at_ms: u64,
    ) -> usize {
        self.cancel_unstarted(at_ms, |task| is_its(&task.work))
    }

    fn cancel_unstarted(&mut self, at_ms: u64, wanted: impl Fn(&GraphTask) -> bool) -> usize {
        let unstarted: Vec<TaskId> = self
            .tasks
            .iter()
            .filter(|(_, task)| {
                matches!(task.state, TaskState::Waiting | TaskState::Queued) && wanted(task)
            })
            .map(|(id, _)| id.clone())
            .collect();
        // All at once: cancelling one by one would report the rest blocked.
        for id in &unstarted {
            if let Some(task) = self.tasks.get_mut(id) {
                task.state = TaskState::Cancelled;
                task.ended_at = Some(at_ms);
                task.start_claimed = false;
            }
        }
        for id in &unstarted {
            self.block_dependents(id, at_ms, &mut Vec::new());
        }
        unstarted.len()
    }

    fn block_dependents(&mut self, root: &TaskId, at_ms: u64, blocked: &mut Vec<TaskEffect>) {
        let order = self.order.clone();
        for id in order {
            let should_block = self.tasks.get(&id).is_some_and(|task| {
                matches!(task.state, TaskState::Waiting | TaskState::Queued)
                    && task.depends_on.contains(root)
            });
            if !should_block {
                continue;
            }
            let effect = {
                let Some(task) = self.tasks.get_mut(&id) else {
                    continue;
                };
                task.state = TaskState::Blocked;
                task.ended_at = Some(at_ms);
                task.start_claimed = false;
                task.effect(&id)
            };
            blocked.push(effect);
            self.block_dependents(&id, at_ms, blocked);
        }
    }

    fn effects(
        &self,
        ready: Vec<TaskEffect>,
        blocked: Vec<TaskEffect>,
        changed: bool,
    ) -> TaskSettleEffects {
        let (succeeded, total) = self.progress();
        TaskSettleEffects {
            ready,
            blocked,
            changed,
            succeeded,
            total,
        }
    }

    pub(crate) fn progress(&self) -> (usize, usize) {
        (
            self.tasks
                .values()
                .filter(|task| task.state == TaskState::Succeeded)
                .count(),
            self.tasks.len(),
        )
    }

    pub(crate) fn snapshot(&self, task_id: &TaskId) -> Option<TaskSnapshot> {
        self.tasks.get(task_id).map(|task| task.snapshot(task_id))
    }

    pub(crate) fn snapshots(&self) -> Vec<TaskSnapshot> {
        self.order
            .iter()
            .filter_map(|id| self.snapshot(id))
            .collect()
    }
}

fn refuse_cycles(batch_dependencies: &[Vec<usize>]) -> Result<(), TaskGraphError> {
    fn visit(
        index: usize,
        dependencies: &[Vec<usize>],
        marks: &mut [u8],
    ) -> Result<(), TaskGraphError> {
        match marks[index] {
            1 => return Err(TaskGraphError::Cycle),
            2 => return Ok(()),
            _ => {}
        }
        marks[index] = 1;
        for dep in &dependencies[index] {
            visit(*dep, dependencies, marks)?;
        }
        marks[index] = 2;
        Ok(())
    }

    let mut marks = vec![0; batch_dependencies.len()];
    for index in 0..batch_dependencies.len() {
        visit(index, batch_dependencies, &mut marks)?;
    }
    Ok(())
}

/// Keep the last `max` characters, reporting whether anything was cut.
fn tail_chars(text: &str, max: usize) -> (&str, bool) {
    let chars = text.chars().count();
    if chars <= max {
        return (text, false);
    }
    let start = text
        .char_indices()
        .nth(chars - max)
        .map_or(text.len(), |(index, _)| index);
    (&text[start..], true)
}

/// The one graph line folded into a settle wake's plain-text prompt.
pub(crate) fn task_graph_line(
    succeeded: usize,
    total: usize,
    starting: &[String],
    blocked: &[String],
) -> String {
    let mut line = format!("Task graph: {succeeded} of {total} succeeded");
    for (label, titles) in [("starting", starting), ("blocked", blocked)] {
        if !titles.is_empty() {
            let _ = write!(line, "; {label}: {}", titles.join(", "));
        }
    }
    line.push('.');
    line
}

impl TaskSettleEffects {
    /// The wake line for this settle, or `None` when the graph did not change.
    pub(crate) fn wake_line(&self) -> Option<String> {
        let titles = |effects: &[TaskEffect]| {
            effects
                .iter()
                .map(|effect| effect.title.clone())
                .collect::<Vec<_>>()
        };
        self.changed.then(|| {
            task_graph_line(
                self.succeeded,
                self.total,
                &titles(&self.ready),
                &titles(&self.blocked),
            )
        })
    }
}

#[cfg(test)]
#[path = "tasks_tests.rs"]
mod tasks_tests;
