//! The subagent orchestrator: lets a chat's agent start other installed ACP
//! agents as subagents, each on a private ephemeral session routed under
//! the chat.
//!
//! - [`run`] holds the run types, the state machine and the ledger
//!   (pure transitions).
//! - [`engine`] owns the ledger and every side effect: spawn, announce,
//!   supervise, settle, stop.
//! - [`cascade`] stops the runs below a stopped run.
//! - [`settings`] is the host-side truth for the feature gates and the
//!   sub-agent profiles; [`profiles`] resolves and applies the profiles,
//!   and [`agents`] lists the launchable agents.
//! - [`sinks`] holds the child's filter and watcher sinks.
//! - [`wake`] holds the per-chat wake mailbox and delivers settled sub-agent
//!   results to idle root chats.
//! - [`worktree`] snapshots the parent's state and manages the per-run
//!   worktree.
//! - [`ledger`] is the durable run ledger (`subagent-runs.json`), and
//!   [`durable`] restores it at boot and resumes the runs a restart
//!   interrupted.
//!
//! The engine is reached through the process-wide [`installed`] handle
//! (the automation-service pattern), installed at startup by BOTH binaries
//! where the `AcpManager` is built.

mod agents;
mod aliases;
mod cascade;
mod durable;
mod engine;
mod launch_env;
mod ledger;
mod lifecycle;
mod opencode;
mod outcomes;
mod profiles;
mod run;
mod send;
mod settings;
mod sinks;
mod stop_work;
mod stored_agents;
mod task_engine;
mod tasks;
mod wake;
mod worktree;

#[cfg(test)]
mod native_subagents_tests;
#[cfg(test)]
pub(crate) mod work_turn_tests;

#[cfg(test)]
pub(crate) use engine::engine_with_installed;
pub use engine::OrchestratorEngine;
pub(crate) use launch_env::stored_agent_configs;
#[cfg(test)]
pub(crate) use opencode::hold as hold_opencode;
pub(crate) use profiles::apply_to_session;
#[allow(unused_imports)]
pub use profiles::{Launchable, ResolvedProfile, SubagentApprovals, SubagentProfile};
#[allow(unused_imports)]
pub use run::{
    AgentListing, CallerRef, MessageParentError, RunId, RunLookupError, RunState, RunSummary,
    SendError, SendOutcome, SendRequest, StartError, StartRequest, StopError, StopOutcome,
    WaitOutcome,
};
#[allow(unused_imports)]
pub use settings::{OrchestratorSettings, SettingsInput};
#[allow(unused_imports)]
pub use task_engine::TaskCreateError;
#[allow(unused_imports)]
pub use tasks::{TaskGraphError, TaskId, TaskSnapshot, TaskSpec, TaskState};
pub use wake::WakeSink;
pub(crate) use wake::WAKE_TURN_PREFIX;

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use tokio::runtime::Handle;

use crate::acp::install::AcpInstallService;
use crate::acp::manager::AcpManager;
use crate::web::WsRelaySink;

static INSTALLED: OnceLock<Arc<OrchestratorEngine>> = OnceLock::new();

/// Build the host event sink that wakes parent chats when their sub-agents
/// settle. Add it to `AcpManager`'s sinks before calling [`install`].
#[must_use]
pub fn wake_sink() -> Arc<WakeSink> {
    WakeSink::new()
}

/// Build and install the host's engine, and return it. The first call
/// wins.
///
/// `data_dir` holds the settings file, the known-agents registry and the
/// durable run ledger; runs the last host left running are resumed.
/// `installed_agents` feeds the launch listing and resolution for agents
/// the host installed from the catalog. `handle` spawns the engine's tasks
/// from contexts that hold no runtime (driver threads, `Drop`).
/// `project_roots` scopes the startup sweep of abandoned subagent
/// worktrees.
#[allow(clippy::too_many_arguments)]
pub fn install(
    manager: Arc<AcpManager>,
    relay: Arc<WsRelaySink>,
    wake_sink: Arc<WakeSink>,
    data_dir: PathBuf,
    installed_agents: Option<Arc<AcpInstallService>>,
    store: Option<Arc<crate::web::store::WebStore>>,
    project_roots: Vec<PathBuf>,
    handle: Handle,
) -> Arc<OrchestratorEngine> {
    let host_plan_server = manager.host_plan_server();
    if let Some(installs) = &installed_agents {
        crate::acp::opencode_launch::attach(Arc::clone(installs));
    }
    let mut engine =
        OrchestratorEngine::new(manager, data_dir, installed_agents, handle).with_relay(relay);
    engine.store = store;
    let engine = Arc::new(engine);
    engine.attach_activity_source();
    wake_sink.attach(&engine);
    host_plan_server.set_orchestrator(Arc::clone(&engine));
    // Restore first: the sweep must spare the worktrees of runs it resumes.
    let interrupted = engine.restore_runs();
    worktree::sweep(&engine.handle, project_roots, engine.resumable_worktrees());
    engine.resume_after_boot(interrupted);
    engine.resend_owed_wakes();
    if INSTALLED.set(engine.clone()).is_err() {
        log::warn!("[orchestrator] an engine was already installed");
    }
    engine
}

/// The host's engine, when the binary installed one.
pub fn installed() -> Option<Arc<OrchestratorEngine>> {
    INSTALLED.get().cloned()
}
