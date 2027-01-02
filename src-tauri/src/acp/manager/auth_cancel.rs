//! Cancelling an `authenticate` that waits for the user.
//!
//! Each `authenticate` in flight is listed here under its agent, so
//! [`AcpManager::cancel_authenticate`] reaches it without going through the
//! agent's command queue. A cancel sends `$/cancel_request` and gives the agent
//! a short time to answer; an agent that ignores it does not hold the caller.

use std::sync::atomic::AtomicU64;

use agent_client_protocol::RequestCancellationHandle;
use tokio_util::sync::CancellationToken;

use super::*;

/// What a cancelled `authenticate` fails with. The `/ws` handler answers it
/// with the code `AUTHENTICATE_CANCELLED`.
pub(crate) const AUTH_CANCELLED: &str = "Sign-in was cancelled.";
const AUTH_TIMED_OUT: &str = "Sign-in timed out. Try again.";

/// How long an agent may take to answer a cancelled `authenticate`.
const CANCEL_GRACE: Duration = Duration::from_secs(5);
/// How long a Codex sign-in may wait. Its browser login has no limit of its
/// own and its device code lasts 15 minutes. While it waits, later requests
/// for the same agent wait behind it.
const CODEX_AUTH_LIMIT: Duration = Duration::from_secs(20 * 60);

struct Pending {
    id: u64,
    agent_id: AgentId,
    handle: RequestCancellationHandle,
    cancelled: CancellationToken,
}

/// Agent ids are unique in the process.
static PENDING: LazyLock<Mutex<Vec<Pending>>> = LazyLock::new(Mutex::default);
static NEXT_ID: AtomicU64 = AtomicU64::new(0);

/// One `authenticate` in flight. Dropping it takes it off the list.
pub(super) struct PendingAuth {
    id: u64,
    agent_id: AgentId,
    cancelled: CancellationToken,
    limit: Option<Duration>,
    answer:
        std::pin::Pin<Box<dyn Future<Output = Result<(), agent_client_protocol::Error>> + Send>>,
}

impl Drop for PendingAuth {
    fn drop(&mut self) {
        PENDING.lock().retain(|pending| pending.id != self.id);
    }
}

/// Send `request` now, so a cancel that follows finds it.
pub(super) fn send(
    cx: &ConnectionTo<Agent>,
    agent_id: &AgentId,
    request: AuthenticateRequest,
    codex: bool,
) -> PendingAuth {
    let sent = cx.send_request(request);
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let cancelled = CancellationToken::new();
    PENDING.lock().push(Pending {
        id,
        agent_id: agent_id.clone(),
        handle: sent.cancellation_handle(),
        cancelled: cancelled.clone(),
    });
    let answer = sent.block_task();
    PendingAuth {
        id,
        agent_id: agent_id.clone(),
        cancelled,
        limit: codex.then_some(CODEX_AUTH_LIMIT),
        answer: Box::pin(async move { answer.await.map(|_| ()) }),
    }
}

impl PendingAuth {
    /// The agent's answer, or why the host stopped waiting for it.
    pub(super) async fn outcome(
        mut self,
        credential: Option<&AuthCredential>,
    ) -> Result<(), String> {
        let limit = async {
            match self.limit {
                Some(limit) => tokio::time::sleep(limit).await,
                None => std::future::pending().await,
            }
        };
        let stopped = tokio::select! {
            biased;
            answer = &mut self.answer => {
                return match answer {
                    Ok(()) => Ok(()),
                    Err(_) if self.cancelled.is_cancelled() => Err(AUTH_CANCELLED.to_string()),
                    Err(error) => Err(match credential {
                        Some(credential) => credential.redact(error.to_string()),
                        None => error.to_string(),
                    }),
                };
            }
            () = self.cancelled.cancelled() => AUTH_CANCELLED,
            () = limit => {
                log::warn!("[acp] agent {} authenticate timed out", self.agent_id);
                for pending in PENDING.lock().iter().filter(|p| p.id == self.id) {
                    stop(pending);
                }
                AUTH_TIMED_OUT
            }
        };
        match tokio::time::timeout(CANCEL_GRACE, &mut self.answer).await {
            // The sign-in finished before the cancel reached it.
            Ok(Ok(())) => Ok(()),
            Ok(Err(_)) => Err(stopped.to_string()),
            Err(_) => {
                log::warn!(
                    "[acp] agent {} did not answer a cancelled authenticate",
                    self.agent_id
                );
                Err(stopped.to_string())
            }
        }
    }
}

fn stop(pending: &Pending) {
    if let Err(error) = pending.handle.cancel() {
        log::warn!(
            "[acp] agent {}: $/cancel_request for authenticate failed: {:?}",
            pending.agent_id,
            error.code
        );
    }
    pending.cancelled.cancel();
}

impl AcpManager {
    /// Cancel every `authenticate` that waits on `agent_id`. `false` when none
    /// waits, also for an agent that is gone.
    pub(crate) fn cancel_authenticate(&self, agent_id: &AgentId) -> bool {
        if !self.agents.lock().contains_key(agent_id) {
            return false;
        }
        let pending = PENDING.lock();
        let mut found = false;
        for pending in pending.iter().filter(|p| p.agent_id == *agent_id) {
            stop(pending);
            found = true;
        }
        log::info!("[acp] agent {agent_id} authenticate cancel requested (pending={found})");
        found
    }

    /// End a waiting Codex sign-in of an agent that is about to be stopped.
    pub(crate) fn cancel_authenticate_before_kill(&self, agent_id: &AgentId) {
        if super::codex_gateway::is_codex(agent_id)
            && PENDING.lock().iter().any(|p| p.agent_id == *agent_id)
        {
            self.cancel_authenticate(agent_id);
        }
    }
}

#[cfg(test)]
#[path = "auth_cancel_tests.rs"]
pub(crate) mod tests;
