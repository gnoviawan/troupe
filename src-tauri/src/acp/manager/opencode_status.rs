//! OpenCode status in the driver: the chat's goal and usage that a
//! compaction made stale.
//!
//! Goals arrive as signals of the adapter, so the protected-title gate in
//! `driver.rs` never sees them. They leave as a `session_info_update` with a
//! `goal` and no title.

use serde_json::json;

use super::*;
use crate::acp::opencode_status::{fan_out_goal, Goal, GOAL, PER_TURN, STALE};
use crate::acp::session_payload::SessionProgress;

/// OpenCode's own words for a goal an earlier process left active.
const RESTARTED: &str = "The server restarted while the goal was active";
const NOT_ACTIVE: &str = "The goal is not active";

/// Take a signal of this area.
pub(super) async fn deliver(
    state: &Mutex<DriverState>,
    persistence: Option<&Arc<SessionPersistence>>,
    sinks: &[Arc<dyn EventSink>],
    agent_id: &AgentId,
    session: &str,
    body: &Value,
) -> Result<bool, agent_client_protocol::Error> {
    {
        let state = state.lock();
        if state.subagent_route(session).is_some()
            || state.is_ephemeral(session)
            || state.is_import_window(session)
        {
            return Ok(true);
        }
    }
    let chat = Chat {
        persistence,
        sinks,
        agent_id,
        session,
    };
    let first = || {
        state
            .lock()
            .opencode_mut()
            .status
            .goals_seen
            .insert(session.to_string())
    };
    match body.get("kind").and_then(Value::as_str).unwrap_or_default() {
        "status.goal" => {
            first();
            chat.goal(body.get(GOAL).and_then(Goal::of).as_ref());
        }
        "status.reopened" => {
            // Each `opencode acp` runs a server of its own, which pauses the
            // goals an earlier one left active before the chat is attached.
            if first() {
                if let Some(goal) = chat.saved_goal().await.filter(Goal::is_active) {
                    chat.goal(Some(&goal.paused(RESTARTED)));
                }
            }
        }
        "status.goalRefused" => {
            let refusal = body.get("refusal").and_then(Value::as_str);
            if let Some(goal) = chat.saved_goal().await {
                match refusal {
                    Some("none") => chat.goal(None),
                    Some("inactive") if goal.is_active() => {
                        chat.goal(Some(&goal.paused(NOT_ACTIVE)));
                    }
                    // A goal that is neither paused nor active here is gone
                    // or done, and nothing says which.
                    Some("unpaused") if goal.status == "paused" => chat.goal(None),
                    _ => {}
                }
            }
        }
        "status.compacted" => chat.mark_stale().await,
        other => log::warn!("[acp-opencode] unknown signal {other:?}"),
    }
    Ok(true)
}

struct Chat<'a> {
    persistence: Option<&'a Arc<SessionPersistence>>,
    sinks: &'a [Arc<dyn EventSink>],
    agent_id: &'a AgentId,
    session: &'a str,
}

impl Chat<'_> {
    fn id(&self) -> String {
        crate::logging::redact_session_id(self.session)
    }

    fn goal(&self, goal: Option<&Goal>) {
        log::info!(
            "[acp-opencode] session {} goal {}",
            self.id(),
            goal.map_or("cleared", |goal| goal.status.as_str())
        );
        fan_out_goal(self.sinks, self.agent_id, self.session, goal);
    }

    async fn saved(&self) -> Option<SessionProgress> {
        let store = self.persistence?;
        let read = async {
            store.flush_session(self.session).await?;
            store.last_progress_async(self.session).await
        };
        match read.await {
            Ok(progress) => Some(progress),
            Err(error) => {
                log::warn!(
                    "[acp-opencode] session {}: saved status unreadable: {error}",
                    self.id()
                );
                None
            }
        }
    }

    async fn saved_goal(&self) -> Option<Goal> {
        self.saved().await?.goal?.goal
    }

    /// Report the last count again, marked as from before the compaction.
    async fn mark_stale(&self) {
        let Some(usage) = self.saved().await.and_then(|saved| saved.usage) else {
            return;
        };
        if usage.marks.stale {
            return;
        }
        let mut event = json!({
            "agentId": self.agent_id,
            "sessionId": self.session,
            "used": usage.used,
            "size": usage.size,
            PER_TURN: true,
            STALE: true,
        });
        if let Some(cost) = usage.cost {
            event["cost"] = cost;
        }
        log::info!("[acp-opencode] session {} usage is stale", self.id());
        events::fan_out(
            self.sinks,
            Some(self.session),
            events::EVENT_USAGE_UPDATE,
            &event,
        );
    }
}

#[cfg(test)]
#[path = "opencode_status_tests.rs"]
mod tests;
