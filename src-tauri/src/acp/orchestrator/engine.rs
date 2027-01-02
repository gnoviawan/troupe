//! The orchestrator engine: the one API the host MCP tools, the stop
//! interception and the chat/agent lifecycle hooks call. No wire types
//! cross it.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use tokio::runtime::Handle;

use crate::acp::config::{AgentConfig, AgentId, SessionId};
use crate::acp::install::AcpInstallService;
use crate::acp::manager::{AcpManager, ChildOrigin, SessionCreationContext};
use crate::acp::orchestrator::lifecycle::{now_millis, ChildLease, Reservation, StartProgress};
use crate::acp::orchestrator::profiles::{self, SubagentApprovals, SubagentProfile};
use crate::acp::orchestrator::run::{
    bounded, CallerRef, ChildRun, RunBody, RunCapture, RunEnd, RunId, RunLedger, RunLookupError,
    RunSummary, StartError, StartRequest, Starting, StopError, StopOrigin, StopOutcome,
    WaitOutcome,
};
use crate::acp::orchestrator::settings::{OrchestratorSettings, SettingsInput, SettingsStore};
use crate::acp::orchestrator::sinks::{RerouteFilter, RunWatcher};
use crate::acp::orchestrator::tasks::TaskGraph;
use crate::acp::orchestrator::wake::WakeRegistry;
use crate::acp::subagents::{SubagentAgent, SubagentWorkspace, SubagentWorkspaceMode};
use crate::acp::work_turn::WorkTurn;
use crate::automation::agents::{self, AgentRegistry};
use crate::crew::session_asking::ask_first;
use crate::web::{EventSink, WsRelaySink};

/// How long `start` may take end to end; every step below it has its own
/// bound, so reaching this means a wedged host.
pub(super) const SPAWN_BOUND: Duration = Duration::from_secs(120);
/// `subagent_start` task and `subagent_send` message length bound.
pub(super) const MAX_TASK_CHARS: usize = 8_000;

pub struct OrchestratorEngine {
    pub(super) manager: Arc<AcpManager>,
    pub(super) relay: Option<Arc<WsRelaySink>>,
    pub(super) registry: AgentRegistry,
    pub(super) store: Option<Arc<crate::web::store::WebStore>>,
    pub(super) installed: Option<Arc<AcpInstallService>>,
    pub(super) settings: SettingsStore,
    pub(super) ledger: Mutex<RunLedger>,
    /// The durable run ledger; written under `ledger`'s lock.
    pub(super) durable: crate::acp::orchestrator::ledger::RunLedgerStore,
    /// This process's boot id; keys the one continue prompt per restart.
    pub(super) boot_id: String,
    pub(super) task_graphs: Mutex<std::collections::HashMap<String, TaskGraph>>,
    pub(super) wake: WakeRegistry,
    pub(super) handle: Handle,
    /// Test seam: holding its write lock pauses a wait that found its run
    /// settled, after the read and before the answer.
    #[cfg(test)]
    pub(super) wait_gate: tokio::sync::RwLock<()>,
}

impl OrchestratorEngine {
    pub(crate) fn new(
        manager: Arc<AcpManager>,
        data_dir: PathBuf,
        installed: Option<Arc<AcpInstallService>>,
        handle: Handle,
    ) -> Self {
        let engine = Self {
            registry: AgentRegistry::open(data_dir.join(agents::FILE_NAME)),
            store: None,
            installed,
            settings: SettingsStore::open(&data_dir),
            ledger: Mutex::new(RunLedger::new()),
            durable: crate::acp::orchestrator::ledger::RunLedgerStore::open(&data_dir),
            boot_id: uuid::Uuid::new_v4().simple().to_string(),
            task_graphs: Mutex::new(std::collections::HashMap::new()),
            wake: WakeRegistry::new(),
            relay: None,
            manager,
            handle,
            #[cfg(test)]
            wait_gate: tokio::sync::RwLock::new(()),
        };
        engine.migrate_bare_switches();
        engine
    }

    pub(crate) fn with_relay(mut self, relay: Arc<WsRelaySink>) -> Self {
        self.relay = Some(relay);
        self
    }

    /// Report this engine's runs to the manager's activity probe, so the idle
    /// reaper keeps a parent agent while its runs work (issue #2222).
    pub(crate) fn attach_activity_source(self: &Arc<Self>) {
        let weak = Arc::downgrade(self);
        let source: std::sync::Weak<dyn crate::acp::manager::ParentActivitySource> = weak;
        self.manager.set_parent_activity_source(source);
    }

    /// The run the caller's session belongs to (the spawning run of a
    /// nested call), with the ids a new run derives from it.
    fn caller_context(&self, caller: &CallerRef) -> (String, Option<RunId>, AgentId, u8) {
        let ledger = self.ledger.lock();
        if let Some(parent) = ledger.run_with_session(caller) {
            return (
                parent.root.clone(),
                Some(parent.run.clone()),
                parent.parent_agent.clone(),
                parent.depth + 1,
            );
        }
        (caller.session.0.clone(), None, caller.agent.clone(), 1)
    }

    /// The root of the caller's chat: the root of its run, else the session
    /// itself. Lookups of another chat's run answer `NotFound`.
    pub(super) fn caller_root(&self, caller: &CallerRef) -> String {
        let ledger = self.ledger.lock();
        ledger
            .run_with_session(caller)
            .map(|run| run.root.clone())
            .unwrap_or_else(|| caller.session.0.clone())
    }

    /// The chat that the session `session` of the agent `agent` works for: the
    /// root of its run, else the session itself.
    pub(crate) fn root_of(&self, agent: &str, session: &str) -> String {
        self.caller_root(&CallerRef {
            agent: AgentId(agent.to_string()),
            session: SessionId(session.to_string()),
        })
    }

    /// The child session of `run` when the caller session started it.
    /// `None` is indistinguishable between another chat's run, an unknown run
    /// and a settled run (whose questions are already closed).
    pub(crate) fn child_session_for_caller(
        &self,
        caller: &CallerRef,
        run: &RunId,
    ) -> Option<SessionId> {
        let ledger = self.ledger.lock();
        let entry = ledger.runs.get(run)?;
        if entry.parent_session_id != caller.session.0 {
            return None;
        }
        entry.session().cloned()
    }

    /// Whether `session` is that of a run that asks first in its work.
    pub(crate) fn child_asks_first(&self, session: &str) -> bool {
        let work: Vec<WorkTurn> = {
            let ledger = self.ledger.lock();
            let runs = ledger.runs.values();
            let of_session = runs.filter(|entry| {
                let id = entry.session_id.as_ref();
                id.is_some_and(|id| id.0 == session)
            });
            of_session.map(|entry| entry.work.clone()).collect()
        };
        // Looked up without the lock: it reads the store of the groups.
        work.iter().any(|work| work.asking().is_some())
    }

    /// The caller session's workspace root, from the caller agent's
    /// authoritative session roots.
    async fn caller_cwd(&self, caller: &CallerRef) -> Result<String, StartError> {
        let roots = self
            .manager
            .agent_session_roots(&caller.agent)
            .await
            .map_err(|_| StartError::InvalidInput("session"))?;
        roots
            .into_iter()
            .find(|(session, _)| *session == caller.session.0)
            .map(|(_, root)| root.to_string_lossy().into_owned())
            .ok_or(StartError::InvalidInput("session"))
    }

    /// The project of the chat the run renders in.
    pub(super) fn project_id(&self, root: &str) -> Option<String> {
        let persistence = self.manager.persistence()?;
        let metadata = persistence.metadata(root).ok()?;
        metadata
            .project_id
            .filter(|project| !project.is_empty())
            .clone()
    }

    /// The chat turn `caller` works for: its run's, or its chat's own.
    pub(super) fn work_of(&self, caller: &CallerRef) -> WorkTurn {
        let ledger = self.ledger.lock();
        let run = ledger.run_with_session(caller).map(|run| run.work.clone());
        drop(ledger);
        run.unwrap_or_else(|| WorkTurn::of_chat(&caller.session.0))
    }

    pub(super) fn checks(
        &self,
        caller: &CallerRef,
        req: &StartRequest,
    ) -> Result<StartChecks, StartError> {
        let settings = self.settings.get();
        if !settings.enabled {
            return Err(StartError::Disabled);
        }
        let agent = req.agent.trim();
        if agent.is_empty() || agent.len() > crate::acp::subagents::MAX_ID_CHARS {
            return Err(StartError::InvalidInput("agent"));
        }
        let task_chars = req.task.chars().count();
        if task_chars == 0 || task_chars > MAX_TASK_CHARS {
            return Err(StartError::InvalidInput("task"));
        }
        if req
            .title
            .as_deref()
            .is_some_and(|title| title.trim().is_empty() || title.chars().count() > 512)
        {
            return Err(StartError::InvalidInput("title"));
        }
        if req
            .model
            .as_deref()
            .is_some_and(|model| model.trim().is_empty() || model.chars().count() > 512)
        {
            return Err(StartError::InvalidInput("model"));
        }
        // A profile id first, then a bare catalog id's implicit default.
        let launchable = self.launchable();
        let Some(resolved) = launchable
            .find(&settings, agent)
            .or_else(|| launchable.find(&settings, &self.canonical_agent(agent)))
        else {
            let allowed = launchable
                .resolve(&settings)
                .into_iter()
                .filter(|resolved| resolved.agent_name.is_some() && resolved.profile.enabled)
                .map(|resolved| resolved.profile.id)
                .collect();
            return Err(StartError::UnknownAgent {
                agent: agent.to_string(),
                allowed,
            });
        };
        let profile = resolved.profile;
        if !profile.enabled {
            return Err(StartError::AgentNotAllowed(profile.id));
        }
        let (root, parent_run, parent_agent, depth) = self.caller_context(caller);
        if depth > settings.max_depth {
            return Err(StartError::Depth {
                max: settings.max_depth,
            });
        }
        let config = self.resolve_for_caller(&profile.agent_id, caller, &root)?;
        let model = req.model.clone().or_else(|| profile.model.clone());
        Ok(StartChecks {
            root,
            parent_run,
            parent_agent,
            depth,
            work: self.work_of(caller),
            config,
            model,
            profile,
            settings,
        })
    }

    /// Validate a start without taking capacity. Task-graph creation uses the
    /// same gates as `subagent_start`; the later launch checks them again.
    pub(crate) fn check_start(
        &self,
        caller: &CallerRef,
        req: &StartRequest,
    ) -> Result<(), StartError> {
        self.checks(caller, req).map(|_| ())
    }

    pub async fn start(
        self: &Arc<Self>,
        caller: CallerRef,
        req: StartRequest,
    ) -> Result<RunSummary, StartError> {
        self.start_until(caller, req, tokio_util::sync::CancellationToken::new())
            .await
    }

    /// [`start`](Self::start), given up when `abandoned` fires (the tool
    /// caller hung up): the start is cancelled and cleaned up like one a
    /// closing chat cancels, so no child runs that nobody holds the id of.
    pub async fn start_until(
        self: &Arc<Self>,
        caller: CallerRef,
        req: StartRequest,
        abandoned: tokio_util::sync::CancellationToken,
    ) -> Result<RunSummary, StartError> {
        let checks = self.checks(&caller, &req)?;
        let reservation = self.reserve(&checks, &abandoned)?;
        self.start_reserved(caller, req, checks, reservation, abandoned)
            .await
    }

    /// Complete a start whose capacity slot is already held by `reservation`.
    /// The task graph reserves capacity and transitions the task to `Running`
    /// atomically before launching the child here.
    pub(super) async fn start_reserved(
        self: &Arc<Self>,
        caller: CallerRef,
        req: StartRequest,
        checks: StartChecks,
        reservation: Reservation,
        abandoned: tokio_util::sync::CancellationToken,
    ) -> Result<RunSummary, StartError> {
        let run = Arc::new(reservation.run.clone());
        let cancel = reservation.cancel.clone();
        let progress: Arc<Mutex<StartProgress>> = Arc::default();
        let start = {
            let engine = self.clone();
            let run = Arc::clone(&run);
            let progress = Arc::clone(&progress);
            let caller = caller.clone();
            let req = req.clone();
            async move {
                engine
                    .start_inner(&caller, &req, checks, run, progress)
                    .await
            }
        };
        // A timeout or a cancel drops `start_inner` at an await point; every
        // failure, wherever it happened, is cleaned up below.
        let outcome = tokio::select! {
            biased;
            outcome = tokio::time::timeout(SPAWN_BOUND, start) => outcome.unwrap_or_else(|_| {
                Err(StartError::SpawnFailed("starting the subagent timed out".to_string()))
            }),
            () = cancel.cancelled() => Err(StartError::SpawnFailed(
                "the subagent was stopped while it was starting".to_string(),
            )),
        };
        if let Err(error) = &outcome {
            let end = if cancel.is_cancelled() {
                if abandoned.is_cancelled() {
                    if let Some(entry) = self.ledger.lock().runs.get_mut(&run) {
                        entry.stop_origin.get_or_insert(StopOrigin::Parent);
                    }
                }
                RunEnd::Cancelled
            } else {
                RunEnd::Failed(bounded(&error.to_string(), 512))
            };
            self.abort_start(&run, &progress, end).await;
        } else {
            crate::telemetry::count(crate::telemetry::heartbeat::Tick::SubagentStarted);
        }
        drop(reservation);
        outcome
    }

    fn reserve_with(
        self: &Arc<Self>,
        checks: &StartChecks,
        abandoned: &tokio_util::sync::CancellationToken,
        claim_slot: impl FnOnce(&RunId) -> bool,
    ) -> Result<Option<Reservation>, StartError> {
        let mut ledger = self.ledger.lock();
        let parent = checks.parent_run.as_ref();
        if parent.is_some_and(|parent| ledger.is_stopped(parent)) {
            return Err(StartError::CallerStopped);
        }
        let max = checks.settings.max_running;
        if ledger.occupied_of_root(&checks.root) >= max as usize {
            return Err(StartError::Capacity { max });
        }
        let run = loop {
            let candidate = RunId::mint();
            if !ledger.runs.contains_key(&candidate) && !ledger.starting.contains_key(&candidate) {
                break candidate;
            }
        };
        if !claim_slot(&run) {
            return Ok(None);
        }
        let cancel = abandoned.child_token();
        ledger.starting.insert(
            run.clone(),
            Starting {
                root: checks.root.clone(),
                parent_agent: checks.parent_agent.clone(),
                parent_run: checks.parent_run.clone(),
                work: checks.work.clone(),
                cancel: cancel.clone(),
            },
        );
        ledger.touch_parent(&checks.parent_agent);
        Ok(Some(Reservation {
            engine: self.clone(),
            run,
            cancel,
        }))
    }

    /// Take a capacity slot for a new run of the checked chat: the check
    /// and the claim happen under one lock, so parallel starts cannot both
    /// pass it. The slot is released when the returned reservation drops.
    fn reserve(
        self: &Arc<Self>,
        checks: &StartChecks,
        abandoned: &tokio_util::sync::CancellationToken,
    ) -> Result<Reservation, StartError> {
        self.reserve_with(checks, abandoned, |_| true)?
            .ok_or_else(|| StartError::SpawnFailed("failed to claim capacity slot".to_string()))
    }

    /// Atomically take a capacity slot and mark `task_id` `Running` under the
    /// `ledger -> task_graphs` lock order, so an excess or concurrently ended
    /// task is never observable as `Running`. Returns `Ok(None)` when the task
    /// is no longer `Queued`.
    pub(super) fn reserve_for_task(
        self: &Arc<Self>,
        root: &str,
        task_id: &crate::acp::orchestrator::tasks::TaskId,
        checks: &StartChecks,
        abandoned: &tokio_util::sync::CancellationToken,
    ) -> Result<Option<Reservation>, StartError> {
        self.reserve_with(checks, abandoned, |run| {
            self.task_graphs
                .lock()
                .get_mut(root)
                .is_some_and(|graph| graph.mark_running(task_id, run.clone()))
        })
    }

    async fn start_inner(
        self: &Arc<Self>,
        caller: &CallerRef,
        req: &StartRequest,
        checks: StartChecks,
        run: Arc<RunId>,
        progress: Arc<Mutex<StartProgress>>,
    ) -> Result<RunSummary, StartError> {
        let StartChecks {
            root,
            parent_run,
            parent_agent,
            depth,
            work,
            config,
            model,
            profile,
            ..
        } = checks;
        let agent_name = config.name.clone();
        let config_id = config.config_id.clone();
        let cwd = self.caller_cwd(caller).await?;
        let (workspace, base_commit) = match req.workspace {
            SubagentWorkspaceMode::Shared => (
                SubagentWorkspace {
                    mode: SubagentWorkspaceMode::Shared,
                    path: None,
                    branch: None,
                    base: None,
                    diff_stat: None,
                },
                None,
            ),
            SubagentWorkspaceMode::Worktree => {
                // On its own task: git keeps working when a cancel or timeout
                // drops this start, so the task, not this future, hands the
                // worktree over (or removes it, when the start was abandoned).
                let prepare = {
                    let cwd = cwd.clone();
                    let run = (*run).clone();
                    let progress = Arc::clone(&progress);
                    tokio::spawn(async move {
                        let prepared =
                            crate::acp::orchestrator::worktree::prepare(&cwd, &run).await?;
                        if let (Some(path), Some(branch)) =
                            (&prepared.workspace.path, &prepared.workspace.branch)
                        {
                            let made = (cwd.clone(), path.clone(), branch.clone());
                            let abandoned = {
                                let mut progress = progress.lock();
                                if !progress.abandoned {
                                    progress.worktree = Some(made.clone());
                                }
                                progress.abandoned
                            };
                            if abandoned {
                                crate::acp::orchestrator::worktree::discard(made.0, made.1, made.2)
                                    .await;
                                return Err("the start was abandoned".to_string());
                            }
                        }
                        Ok(prepared)
                    })
                };
                match prepare.await {
                    Ok(Ok(prepared)) => (prepared.workspace, prepared.base_commit),
                    Ok(Err(error)) => return Err(StartError::WorkspaceUnavailable(error)),
                    Err(error) => return Err(StartError::WorkspaceUnavailable(error.to_string())),
                }
            }
        };
        let capture = Arc::new(RunCapture::default());
        let sinks: Vec<Arc<dyn EventSink>> = vec![
            Arc::new(RerouteFilter::new(
                root.clone(),
                self.manager.sinks().to_vec(),
            )),
            Arc::new(RunWatcher::new(
                self.clone(),
                (*run).clone(),
                capture.clone(),
            )),
        ];
        let run_log = crate::logging::redact_session_id(run.as_str());
        let chat_log = crate::logging::redact_session_id(&root);
        log::info!("[orchestrator] run {run_log} starting in chat {chat_log} (depth {depth})");
        let project_id = self.project_id(&root);
        let (launch, _plan) = super::opencode::planned(config.clone(), &profile, &work);
        let spawned = self
            .manager
            .spawn_private(
                launch,
                project_id.as_deref(),
                // The chat's own Claude account, as its agent runs on.
                &crate::acp::claude_agent::LaunchChat::Existing(SessionId(root.clone())),
                sinks,
                crate::acp::manager::SubagentSessions::Orchestrated,
            )
            .await
            .map_err(|error| {
                log::warn!("[orchestrator] agent {agent_name} spawn failed: {error}");
                StartError::SpawnFailed(error)
            })?;
        progress.lock().child = Some(spawned.agent_id.clone());
        if let Some(why) = profiles::cannot_ask(&spawned.capabilities, &profile) {
            return Err(StartError::SpawnFailed(why));
        }
        let child_agent = spawned.agent_id;
        let child_cwd = match workspace.mode {
            SubagentWorkspaceMode::Worktree => {
                workspace.path.clone().unwrap_or_else(|| cwd.clone())
            }
            SubagentWorkspaceMode::Shared => cwd.clone(),
        };
        let parent_dispatch_id = parent_run.as_ref().map(|parent| parent.dispatch_id());
        let entry = ChildRun {
            run: (*run).clone(),
            root: root.clone(),
            parent_agent,
            parent_session_id: caller.session.0.clone(),
            parent_run,
            depth,
            work: work.clone(),
            identity: SubagentAgent {
                name: agent_name.clone(),
                config_id,
                agent_id: child_agent.0.clone(),
            },
            profile_id: profile.id.clone(),
            execution_policy: Some((config.clone(), profile.clone(), model.clone())),
            child_cwd: child_cwd.clone(),
            session_id: None,
            title: req.title.clone().unwrap_or_else(|| {
                if crate::acp::agent_aliases::same_config(&profile.id, &profile.agent_id) {
                    agent_name.clone()
                } else {
                    format!("{agent_name} ({})", profile.id)
                }
            }),
            task: req.task.clone(),
            model: model.clone(),
            created_ms: now_millis(),
            workspace,
            base_commit,
            body: RunBody::Spawning {
                child_agent: child_agent.clone(),
            },
            stop_origin: None,
            result: None,
            waiters: Vec::new(),
            capture,
            queued_prompts: std::collections::VecDeque::new(),
            durability: Default::default(),
        };
        self.ledger.lock().insert(entry);

        let origin = ChildOrigin {
            root_session_id: root.clone(),
            parent_session_id: caller.session.0.clone(),
            parent_dispatch_id,
            dispatch_id: run.dispatch_id(),
            depth,
            auto_approve: profile.approvals == SubagentApprovals::AllowAll,
            work: work.clone(),
        };
        let inherited = self
            .manager
            .mcp_servers_for_child(&caller.session.0, &root, &child_agent)
            .await;
        let created = self
            .manager
            .new_session_with_context(
                &child_agent,
                child_cwd,
                inherited,
                SessionCreationContext {
                    project_id,
                    ephemeral: true,
                    child_origin: Some(origin),
                    ..SessionCreationContext::default()
                },
            )
            .await;
        let (session, advertised) = match created {
            Ok(created) => (created.session_id, created.config_options),
            Err(error) => {
                log::warn!("[orchestrator] run {run_log} session/new failed: {error}");
                return Err(StartError::SpawnFailed(error));
            }
        };
        if !self.promote_started(&run, &session) {
            log::info!("[orchestrator] run {run_log} was stopped while its session was created");
            return Err(StartError::SpawnFailed(
                "the subagent was stopped while it was starting".to_string(),
            ));
        }
        // A refused model switch keeps the agent's own model, and the record
        // then names none.
        let model = profiles::apply_to_session(
            &self.manager,
            &child_agent,
            &session,
            model,
            &profile,
            advertised.as_deref(),
            &run_log,
        )
        .await;
        if let Some(entry) = self.ledger.lock().runs.get_mut(&run) {
            entry.model = model;
        }
        let held = super::opencode::hold(&self.manager, &child_agent, &session, &profile);
        held.await.map_err(StartError::SpawnFailed)?;
        let asks = ask_first(&self.manager, &child_agent, &session, &work);
        asks.await.map_err(StartError::SpawnFailed)?;

        // Announce: from here on, failures settle through the card path,
        // even while the announce itself is still queued on the driver.
        let announce = self
            .ledger
            .lock()
            .runs
            .get(&run)
            .map(|entry| entry.record());
        if let Some(record) = announce {
            progress.lock().announced = true;
            if let Err(error) = self
                .manager
                .upsert_subagent_record(&self.parent_agent_of(&run), record, None)
                .await
            {
                log::warn!("[orchestrator] run {run_log} announce failed: {error}");
                return Err(StartError::SpawnFailed(error));
            }
        }

        let content = vec![agent_client_protocol::v1::schema::ContentBlock::Text(
            agent_client_protocol::v1::schema::TextContent::new(req.task.clone()),
        )];
        let started = self
            .manager
            .start_prompt(&child_agent, session.clone(), content, None, None)
            .await;
        let started = match started {
            Ok(started) => started,
            Err(error) => {
                log::warn!("[orchestrator] run {run_log} prompt failed: {error}");
                return Err(StartError::SpawnFailed(bounded(&error, 512)));
            }
        };
        let engine = self.clone();
        let supervise_run = (*run).clone();
        let lease = ChildLease {
            manager: self.manager.clone(),
            child: child_agent,
        };
        self.handle.spawn(async move {
            engine.supervise(supervise_run, lease, started).await;
        });
        self.ledger
            .lock()
            .runs
            .get(&run)
            .map(|entry| entry.summary(self.durable.on_disk()))
            .ok_or_else(|| StartError::SpawnFailed("the run vanished during startup".to_string()))
    }

    fn parent_agent_of(&self, run: &RunId) -> AgentId {
        self.ledger
            .lock()
            .runs
            .get(run)
            .map(|entry| entry.parent_agent.clone())
            .unwrap_or_default()
    }

    /// Wait for the run to settle, or report the budget end as an outcome.
    pub async fn wait(
        &self,
        caller: CallerRef,
        run: RunId,
        budget: Duration,
    ) -> Result<WaitOutcome, RunLookupError> {
        enum Waiting {
            Settled(Box<RunSummary>),
            Waiter(tokio::sync::oneshot::Receiver<RunSummary>),
        }
        let root = self.caller_root(&caller);
        let waiting = {
            let mut ledger = self.ledger.lock();
            let Some(entry) = ledger.runs.get_mut(&run) else {
                return Err(RunLookupError);
            };
            if entry.parent_session_id != caller.session.0 {
                return Err(RunLookupError);
            }
            // An interrupted run resumes on its own: wait for its real end.
            // An end still being saved keeps the run live or interrupted.
            if !entry.is_live() && !entry.is_interrupted() {
                // Read in the lock hold that saw the run settled: a resume
                // right after it cannot swap in its own turn.
                Waiting::Settled(Box::new(entry.summary(self.durable.on_disk())))
            } else {
                // A waiter whose caller timed out or hung up is dropped here,
                // so a wait-and-retry loop cannot grow the list.
                entry.waiters.retain(|waiter| !waiter.is_closed());
                let (tx, rx) = tokio::sync::oneshot::channel();
                entry.waiters.push(tx);
                Waiting::Waiter(rx)
            }
        };
        let waiter = match waiting {
            Waiting::Settled(summary) => {
                #[cfg(test)]
                let _paused = self.wait_gate.read().await;
                return Ok(self.settled(&root, *summary));
            }
            Waiting::Waiter(waiter) => waiter,
        };
        match tokio::time::timeout(budget, waiter).await {
            // The outcome of the end that woke this waiter, not of whatever
            // turn the run is on by the time this task reads it.
            Ok(Ok(summary)) => Ok(self.settled(&root, summary)),
            Ok(Err(_)) => self.settled_summary(&root, &run),
            Err(_) => {
                let state = self
                    .ledger
                    .lock()
                    .runs
                    .get(&run)
                    .map(|entry| entry.state())
                    .ok_or(RunLookupError)?;
                Ok(WaitOutcome::TimedOut { state })
            }
        }
    }

    fn settled_summary(&self, root: &str, run: &RunId) -> Result<WaitOutcome, RunLookupError> {
        let summary = self
            .ledger
            .lock()
            .runs
            .get(run)
            .map(|entry| entry.summary(self.durable.on_disk()))
            .ok_or(RunLookupError)?;
        Ok(self.settled(root, summary))
    }

    fn settled(&self, root: &str, summary: RunSummary) -> WaitOutcome {
        if summary.state.is_terminal() {
            self.outcome_read(root, &summary);
        }
        WaitOutcome::Settled(Box::new(summary))
    }

    /// The caller's runs: every live one plus the settled ones the ledger
    /// still keeps, or just the named ones.
    pub fn status(
        &self,
        caller: CallerRef,
        runs: Option<Vec<RunId>>,
    ) -> Result<Vec<RunSummary>, RunLookupError> {
        let root = self.caller_root(&caller);
        let on_disk = self.durable.on_disk();
        let summaries = {
            let ledger = self.ledger.lock();
            match runs {
                Some(runs) => {
                    let mut summaries = Vec::new();
                    for run in runs {
                        let Some(entry) = ledger.runs.get(&run) else {
                            return Err(RunLookupError);
                        };
                        if entry.parent_session_id != caller.session.0 {
                            return Err(RunLookupError);
                        }
                        summaries.push(entry.summary(on_disk));
                    }
                    summaries
                }
                None => ledger
                    .runs_of_root(&root)
                    .into_iter()
                    .filter(|entry| entry.parent_session_id == caller.session.0)
                    .map(|entry| entry.summary(on_disk))
                    .collect(),
            }
        };
        for summary in &summaries {
            if summary.state.is_terminal() {
                self.outcome_read(&root, summary);
            }
        }
        Ok(summaries)
    }

    /// Stop a run: convergent, so a stop of an ended run answers
    /// `AlreadyEnded`.
    pub async fn stop(
        self: &Arc<Self>,
        caller: CallerRef,
        run: RunId,
    ) -> Result<StopOutcome, StopError> {
        let root = self.caller_root(&caller);
        if !self
            .ledger
            .lock()
            .runs
            .get(&run)
            .is_some_and(|entry| entry.parent_session_id == caller.session.0)
        {
            return Err(StopError::NotFound);
        }
        self.stop_run(&run, &root, StopOrigin::Parent)
            .await
            .unwrap_or(Err(StopError::NotFound))
    }

    pub fn settings_view(&self) -> OrchestratorSettings {
        self.settings.get()
    }

    pub fn set_settings(&self, input: SettingsInput) -> Result<OrchestratorSettings, String> {
        self.settings.set(input)
    }

    /// Apply `edit` to the current settings under the store's writer lock,
    /// so concurrent patches keep each other's changes.
    pub fn update_settings(
        &self,
        edit: impl FnOnce(&mut OrchestratorSettings),
    ) -> Result<OrchestratorSettings, String> {
        self.settings.update(edit)
    }

    /// [`update_settings`](Self::update_settings) with an edit that may
    /// refuse; a refusal leaves the settings unchanged.
    pub fn try_update_settings<E: From<String>>(
        &self,
        edit: impl FnOnce(&mut OrchestratorSettings) -> Result<(), E>,
    ) -> Result<OrchestratorSettings, E> {
        self.settings.try_update(edit)
    }
}

pub(super) struct StartChecks {
    root: String,
    parent_run: Option<RunId>,
    parent_agent: AgentId,
    depth: u8,
    pub(super) work: WorkTurn,
    pub(super) config: AgentConfig,
    /// The start's model, else the profile's.
    model: Option<String>,
    profile: SubagentProfile,
    settings: OrchestratorSettings,
}

impl crate::acp::manager::ParentActivitySource for OrchestratorEngine {
    fn parent_activity(&self, agent_id: &AgentId) -> crate::acp::manager::ParentActivity {
        let ledger = self.ledger.lock();
        crate::acp::manager::ParentActivity {
            busy_runs: ledger.busy_runs_of_agent(agent_id),
            last_active_at: ledger.parent_touched.get(agent_id).copied(),
        }
    }
}

#[cfg(test)]
#[path = "engine_tests.rs"]
pub(super) mod engine_tests;

#[cfg(test)]
pub(crate) use engine_tests::engine_with_installed;

#[cfg(test)]
#[path = "reaper_tests.rs"]
mod reaper_tests;
