//! What already waits for the user when a rule that covers it is turned on.

use std::sync::Arc;

use super::approvals::allowed_by;
use super::offers::known_apps;
use super::requests::ApprovalRequest;
use super::store::CrewStore;
use crate::acp::{AcpManager, AgentId};
use crate::automation::mcp::McpServerEntry;
use crate::web::WsRelaySink;

impl CrewStore {
    /// The requests that wait and that a rule lets through by every check a new
    /// one passes, each with its answer and the rule.
    fn covered_by_a_rule(&self, apps: &[McpServerEntry]) -> Vec<(ApprovalRequest, String, String)> {
        let crew = self.state();
        let waiting = self.requests.waiting().into_iter();
        let covered = waiting.filter_map(|(mut request, checks)| {
            let member = crew.member(request.member_id.as_deref()?)?;
            // One of an earlier hire asks somebody else's rules.
            if request.created_at < member.created_at {
                return None;
            }
            // Only a rule counts here, not the member's own setting.
            let allowed = allowed_by(&crew.rules, member, &mut request, &checks, apps, true);
            let (option, rule) = allowed?;
            Some((request, option, rule?))
        });
        covered.collect()
    }
}

/// Answers what a rule that was just turned on covers, as the person's own yes
/// would. A chat may have several in line, and each goes on at once.
pub async fn answer_what_waits(acp: Arc<AcpManager>, relay: Arc<WsRelaySink>) {
    let Some(store) = super::installed() else {
        return;
    };
    for (request, option, rule) in store.covered_by_a_rule(&known_apps()) {
        let (agent, id) = (AgentId(request.agent_id), request.request_id);
        let answered = acp.respond_permission(&agent, id.clone(), Some(option));
        if let Err(error) = answered.await {
            // A person was first, or the agent is gone.
            log::debug!("[crew-approvals] request {id} waits no more: {error}");
            continue;
        }
        store.requests.let_through(&id, &rule);
        store.count_rule_use(&rule);
        if let Some(rendezvous) = relay.rendezvous() {
            rendezvous.settle(&id);
        }
        relay.notify_permission_resolved(&agent, &request.session_id, &id, None);
        log::info!("[crew-approvals] rule {rule} let waiting request {id} through");
    }
}
