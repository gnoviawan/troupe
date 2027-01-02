//! Per-request execution with per-entity order (AD-19).
//!
//! The read loop never awaits a handler: it hands each validated request to a
//! [`KeyedExecutor`]. Requests that name the same entity (one session, agent,
//! terminal, project, browser tab, store key or Claude sign-in) run one at a
//! time in arrival order through that entity's serial queue; requests on
//! different entities, and requests that name none, run concurrently. So
//! `send_prompt` then `cancel_prompt` on one session cannot reorder, while a
//! slow install on another entity cannot block a prompt.
//!
//! The executor owns its tasks: dropping it aborts every running handler, and
//! [`KeyedExecutor::shutdown`] additionally waits for them to unwind (the
//! connection's cleanup runs only after that).

use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::panic::AssertUnwindSafe;
use std::pin::Pin;
use std::sync::Arc;

use futures::FutureExt;
use serde_json::Value;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use tracing::error;

use super::WsRequest;

/// Requests queued or running on one connection before new ones are refused
/// with `unsupported` (NOT `rate_limited`: the client reads that code as "a
/// prompt turn is already in progress" and silently queues the prompt). A
/// well-behaved client has a handful in flight; the cap only bounds a flooding
/// peer (the read loop used to be the throttle).
pub(in crate::web::ws) const MAX_INFLIGHT_REQUESTS: usize = 256;

type Job = Pin<Box<dyn Future<Output = ()> + Send>>;

/// The entity a request names, namespaced by kind so ids of different kinds
/// never share a queue.
pub(super) type EntityKey = String;

/// The serial-queue key for `request`: the first entity it names, in the order
/// session, terminal, agent, project, store key, or the Claude sign-in of an
/// Account. The sub-agent settings are one entity. A browser tab request keys
/// by its tab, with pointer input on a second queue of that tab. `None` for
/// requests that name no entity (they run concurrently with everything).
///
/// Ticket answers (`respond_permission`, `answer_question`,
/// `respond_elicitation`) are keyless on purpose: they carry only the ticket
/// (the agent id is optional and informational), first-wins is enforced by the
/// rendezvous, and the turn that raised the ticket is usually waiting on them,
/// so they must never queue behind a long handler on the same agent.
/// `acp_deliver_auth_redirect` and a `kill_agent` with `cancelSignIn` are
/// keyless too: they finish or end the `authenticate_agent` of their agent.
///
/// Ordering is per key, not global: `close_session{agentId, sessionId}` and
/// `kill_agent{agentId}` run on different queues (session vs agent), and
/// project mutations on different `projectId`s run concurrently.
pub(super) fn entity_key(request: &WsRequest) -> Option<EntityKey> {
    if matches!(
        request.type_.as_str(),
        "respond_permission"
            | "answer_question"
            | "respond_elicitation"
            | "answer_mcp_install"
    ) {
        return None;
    }
    // These end the `authenticate_agent` that holds the agent's queue.
    if matches!(
        request.type_.as_str(),
        "cancel_agent_auth" | "acp_deliver_auth_redirect"
    ) {
        return None;
    }
    let payload = &request.payload;
    let text = |field: &str| payload.get(field).and_then(Value::as_str).filter(|v| !v.is_empty());
    // Cancelling a sign-in stops the agent whose `authenticate_agent` waits.
    if request.type_ == "kill_agent"
        && payload.get("cancelSignIn").and_then(Value::as_bool) == Some(true)
    {
        return None;
    }
    if let Some(key) = matches!(
        request.type_.as_str(),
        "store_read" | "store_write" | "store_delete"
    )
    .then(|| text("key"))
    .flatten()
    {
        return Some(format!("store:{key}"));
    }
    if request.type_ == "store_migrate_legacy_device" {
        return Some("store-migrate".to_string());
    }
    // `watch`/`unwatch` of one (watch, scope) run in arrival order, so an
    // `unwatch` never overtakes the `watch` it follows.
    if matches!(request.type_.as_str(), "watch" | "unwatch") {
        if let Some(name) = text("watch") {
            let scope = text("scope").unwrap_or("");
            return Some(format!("watch:{name}:{scope}"));
        }
    }
    // A cancel queues behind the link sign-in start it follows. Run first, it
    // would find no sign-in yet and leave the CLI waiting for a code.
    if matches!(
        request.type_.as_str(),
        "start_claude_link_login" | "cancel_claude_login"
    ) {
        if let Some(account) = text("accountId") {
            return Some(format!("claude_login:{account}"));
        }
    }
    // The settings page sends whole profiles, each built on the reply to
    // the one before; run out of order, an older one would undo a newer.
    if matches!(
        request.type_.as_str(),
        "subagent_settings_get" | "subagent_settings_set"
    ) {
        return Some("subagent_settings".to_string());
    }
    // These wait for an app, a page or a busy chat, a minute or two; a pause must not
    // wait behind them. Trying one out changes no Crew state; a revision or
    // the idea's state orders the others.
    if matches!(
        request.type_.as_str(),
        "crew_app_checks"
            | "crew_app_sample"
            | "crew_page_try"
            | "crew_page_look"
            | "crew_member_memory_tidy"
            | "crew_look_save"
            | "crew_idea_start"
    ) {
        return None;
    }
    // Asking the messenger may take a minute; a pause must not wait behind it.
    if request.type_.starts_with("crew_messenger_") {
        return Some("crew_messenger".to_string());
    }
    // The system may ask the person first, or a disk hang, and a pause must not
    // wait behind that. Each builds on the record as it is.
    if request.type_.starts_with("crew_folder_") {
        return Some("crew_folders".to_string());
    }
    // Crew changes build on the view the one before answered; run out of
    // order, an older edit would undo a newer one.
    if request.type_.starts_with("crew_") {
        return Some("crew".to_string());
    }
    // `add_project` carries the new project's id as `id`.
    if request.type_ == "add_project" {
        if let Some(id) = text("id") {
            return Some(format!("project:{id}"));
        }
    }
    // An SSH session id is not an ACP session id: its own key kind keeps the
    // two from queueing behind each other when they happen to match.
    if crate::web::ws::SSH_WS_REQUESTS.contains(&request.type_.as_str()) {
        return text("sessionId").map(|id| format!("ssh-session:{id}"));
    }
    // A browser tab is its own entity, not its chat's, and what acts on its
    // focus, selection or scroll has a second queue: a click must not wait
    // behind the pane's 120 ms annotation polls, a navigation or a chat
    // request, and a paste must not overtake the keys typed around it.
    // Dialog and file chooser answers stay off it: they unblock the click
    // that opened them. Annotation commands stay off it: the overlay hide
    // must land before the screenshot the pane pipelines after it.
    if request.type_.starts_with("browser_tab_") {
        if let Some(tab) = text("tabId") {
            return Some(match request.type_.as_str() {
                "browser_tab_input" | "browser_tab_clipboard" | "browser_tab_find" => {
                    format!("browser-input:{tab}")
                }
                _ => format!("browser-tab:{tab}"),
            });
        }
    }
    [
        ("sessionId", "session"),
        ("terminalId", "terminal"),
        ("agentId", "agent"),
        ("projectId", "project"),
    ]
    .into_iter()
    .find_map(|(field, kind)| text(field).map(|id| format!("{kind}:{id}")))
}

/// State the running tasks share. It must not own the tasks: they hold it, so
/// owning them from here would be a cycle and dropping the executor would not
/// abort anything.
struct Queues {
    /// Pending jobs per key. A key is present exactly while one drain task
    /// owns it, so a submit to a present key only appends.
    by_key: HashMap<EntityKey, VecDeque<Job>>,
    /// Jobs queued or running.
    inflight: usize,
}

/// Runs request jobs concurrently across entities and serially within one.
pub(in crate::web::ws) struct KeyedExecutor {
    queues: Arc<parking_lot::Mutex<Queues>>,
    /// Owned here so dropping the executor aborts every running job.
    tasks: parking_lot::Mutex<JoinSet<()>>,
    /// Raised when a job panics: the connection can no longer be trusted to
    /// answer every request, so it is closed.
    fault: CancellationToken,
}

/// Why a job was not accepted.
#[derive(Debug, PartialEq, Eq)]
pub(in crate::web::ws) struct Saturated;

impl KeyedExecutor {
    pub(in crate::web::ws) fn new(fault: CancellationToken) -> Self {
        Self {
            queues: Arc::new(parking_lot::Mutex::new(Queues {
                by_key: HashMap::new(),
                inflight: 0,
            })),
            tasks: parking_lot::Mutex::new(JoinSet::new()),
            fault,
        }
    }

    /// Queue `job` behind earlier jobs with the same `key` (or start it at
    /// once for `None`). Never blocks and never awaits the job.
    pub(in crate::web::ws) fn submit(
        &self,
        key: Option<EntityKey>,
        job: impl Future<Output = ()> + Send + 'static,
    ) -> Result<(), Saturated> {
        let job: Job = Box::pin(job);
        let mut queues = self.queues.lock();
        let mut tasks = self.tasks.lock();
        // Reap finished tasks so the set does not grow with the connection.
        while tasks.try_join_next().is_some() {}
        if queues.inflight >= MAX_INFLIGHT_REQUESTS {
            return Err(Saturated);
        }
        queues.inflight += 1;
        let Some(key) = key else {
            let shared = Arc::clone(&self.queues);
            let fault = self.fault.clone();
            tasks.spawn(async move {
                run_job(job, &fault).await;
                shared.lock().inflight -= 1;
            });
            return Ok(());
        };
        if let Some(queue) = queues.by_key.get_mut(&key) {
            queue.push_back(job);
            return Ok(());
        }
        queues.by_key.insert(key.clone(), VecDeque::new());
        let shared = Arc::clone(&self.queues);
        let fault = self.fault.clone();
        tasks.spawn(async move {
            let mut job = job;
            loop {
                run_job(job, &fault).await;
                let mut queues = shared.lock();
                queues.inflight -= 1;
                match queues.by_key.get_mut(&key).and_then(VecDeque::pop_front) {
                    Some(next) => job = next,
                    None => {
                        queues.by_key.remove(&key);
                        return;
                    }
                }
            }
        });
        Ok(())
    }

    /// Abort every running job and wait until each has unwound, so none can
    /// touch connection state (the subscriptions) once this returns.
    pub(in crate::web::ws) async fn shutdown(&self) {
        let mut tasks = std::mem::take(&mut *self.tasks.lock());
        tasks.shutdown().await;
    }

    /// Jobs queued or running.
    #[cfg(test)]
    pub(in crate::web::ws) fn inflight(&self) -> usize {
        self.queues.lock().inflight
    }
}

/// Run one job, containing a panic: the queue keeps draining and the
/// connection is closed (a request whose handler panicked has no reply).
async fn run_job(job: Job, fault: &CancellationToken) {
    if AssertUnwindSafe(job).catch_unwind().await.is_err() {
        error!(
            target: "termul::web::ws",
            "request handler panicked; closing the connection"
        );
        fault.cancel();
    }
}

#[cfg(test)]
mod tests;
