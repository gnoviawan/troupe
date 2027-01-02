//! Routing for the shared `troupe` server of an OpenCode process
//! (`host_mcp::opencode`).

use std::collections::HashSet;
use std::sync::{Arc, LazyLock, Weak};

use parking_lot::Mutex;
use uuid::Uuid;

use super::{describe_reply, CanvasErrorCode, FrameKind, FrameReply, FrameRequest, HostPlanServer};
use crate::acp::host_mcp::opencode::{self, Seen, Shared};
use crate::acp::vendor::opencode::live;
use crate::logging::redact_session_id;

/// The running parents, for the adapter that has no handle on one.
static PARENTS: LazyLock<Mutex<Vec<Weak<HostPlanServer>>>> = LazyLock::new(Mutex::default);

pub(super) fn remember(server: &Arc<HostPlanServer>) {
    let mut parents = PARENTS.lock();
    parents.retain(|parent| parent.strong_count() > 0);
    parents.push(Arc::downgrade(server));
}

fn issuer(agent_id: &str, token: &str, provisional: &str) -> Option<Arc<HostPlanServer>> {
    let parents: Vec<Arc<HostPlanServer>> = PARENTS.lock().iter().filter_map(Weak::upgrade).collect();
    parents.into_iter().find(|parent| {
        parent
            .sessions
            .lock()
            .get(token)
            .is_some_and(|auth| auth.agent_id == agent_id && auth.provisional_sid == provisional)
    })
}

/// Whether a parent issued `token` to a session of `agent_id`.
pub(crate) fn issued(agent_id: &str, token: &str, provisional: &str) -> bool {
    issuer(agent_id, token, provisional).is_some()
}

/// Credentials of a shared server for `agent_id`, in exchange for those of
/// one of its sessions. `None` when no parent issued `token` to that agent.
pub(crate) fn share(agent_id: &str, token: &str, provisional: &str, seen: &Arc<Seen>) -> Option<(String, String)> {
    let parent = issuer(agent_id, token, provisional)?;
    let (token, id) = (Uuid::new_v4().to_string(), opencode::new_id());
    opencode::insert(
        token.clone(),
        Shared { id: id.clone(), agent_id: agent_id.to_string(), port: parent.port(), seen: Arc::clone(seen) },
    );
    log::info!("[acp-opencode] agent {agent_id} shares one troupe server in a folder");
    Some((token, id))
}

/// What a call through a shared server comes to.
pub(super) enum Routed {
    /// Not a shared server's call.
    Plain,
    /// The frame now carries the credentials of the calling session.
    Session(Option<Watch>),
    Answered(FrameReply),
}

fn refused(code: CanvasErrorCode, why: &str) -> Routed {
    Routed::Answered(FrameReply::err_code(code.as_str(), why))
}

/// A call whose result the transcript row shows.
pub(super) struct Watch {
    seen: Arc<Seen>,
    caller: String,
    tool: &'static str,
    about: String,
}

impl Watch {
    fn of(req: &FrameRequest, seen: &Arc<Seen>, caller: &str) -> Option<Self> {
        use crate::acp::host_mcp::subagent_tools::SubagentTool;
        let (tool, about) = match req.kind {
            FrameKind::AskUser => ("ask_user", req.ask.as_ref()?.question.clone()),
            FrameKind::Subagent if req.subagent_tool == Some(SubagentTool::Start) => ("subagent_start", String::new()),
            _ => return None,
        };
        Some(Self { seen: Arc::clone(seen), caller: caller.to_string(), tool, about })
    }

    pub(super) fn done(self, reply: &FrameReply) {
        let Some(result) = reply.result.as_ref().filter(|r| reply.ok && r.is_object()) else {
            return;
        };
        let kept = match self.tool {
            "subagent_start" => serde_json::json!({ "subagentId": result["subagentId"] }),
            _ => result.clone(),
        };
        self.seen.returned(&self.caller, self.tool, &self.about, kept);
    }
}

impl HostPlanServer {
    pub(super) fn route_shared(&self, req: &mut FrameRequest) -> Routed {
        if !opencode::is_shared(&req.session_id) {
            return Routed::Plain;
        }
        let (id, caller) = opencode::split(&req.session_id);
        let Some(shared) = opencode::find(&req.token).filter(|s| s.id == id && s.port == self.port()) else {
            log::warn!("[acp-opencode] shared troupe server: auth rejected");
            return Routed::Answered(FrameReply::err("auth rejected"));
        };
        let agent = shared.agent_id.as_str();
        let sessions = self.sessions.lock();
        let own = || sessions.iter().filter(|(_, auth)| auth.agent_id == agent);
        if own().next().is_none() {
            log::warn!("[acp-opencode] agent {agent} has no session left for its troupe tools");
            return Routed::Answered(FrameReply::err("auth rejected"));
        }
        match req.kind {
            FrameKind::Describe => return Routed::Answered(describe_reply()),
            FrameKind::DescribeComu => return Routed::Answered(super::comu::describe_comu_reply()),
            _ => {}
        }
        let held: HashSet<&str> = own().filter_map(|(_, auth)| auth.real_session_id.as_deref()).collect();
        let known = caller.and_then(|caller| {
            live(agent)
                .and_then(|live| live.root(caller))
                .or_else(|| shared.seen.root(caller))
                .or_else(|| held.contains(caller).then(|| caller.to_string()))
        });
        let target = match known {
            Some(root) => root,
            None if caller.is_some_and(|caller| shared.seen.was_closed(caller)) => {
                log::warn!("[acp-opencode] refused a tool call of a closed session (agent {agent})");
                return refused(CanvasErrorCode::NoActiveTurn, "this chat is closed");
            }
            None => {
                let mut open: HashSet<String> = held.iter().map(|s| s.to_string()).collect();
                open.extend(shared.seen.open());
                let mut open = open.into_iter();
                match (open.next(), open.next()) {
                    (Some(only), None) => {
                        log::info!(
                            "[acp-opencode] tool call of an unknown session goes to the only chat {} (agent {agent})",
                            redact_session_id(&only)
                        );
                        only
                    }
                    (None, _) => return Routed::Answered(FrameReply::err("session not ready")),
                    _ => {
                        log::warn!("[acp-opencode] refused a tool call of an unknown session (agent {agent})");
                        return refused(
                            CanvasErrorCode::AmbiguousSession,
                            "Troupe cannot tell which chat made this call",
                        );
                    }
                }
            }
        };
        if !held.contains(target.as_str()) {
            if own().any(|(_, auth)| auth.real_session_id.is_none()) {
                return Routed::Answered(FrameReply::err("session not ready"));
            }
            log::warn!(
                "[acp-opencode] refused a tool call of session {}, which has no troupe tools (agent {agent})",
                redact_session_id(&target)
            );
            return refused(CanvasErrorCode::NoActiveTurn, "Troupe tools are off in this session");
        }
        let found = own().find(|(_, auth)| {
            !auth.reopen_pending && auth.real_session_id.as_deref() == Some(target.as_str())
        });
        let Some((token, auth)) = found else {
            return refused(CanvasErrorCode::NoActiveTurn, "no active turn");
        };
        let (token, provisional) = (token.clone(), auth.provisional_sid.clone());
        let watch = Watch::of(req, &shared.seen, &target);
        req.token = token;
        req.session_id = provisional;
        Routed::Session(watch)
    }
}

#[cfg(test)]
#[path = "opencode_tests.rs"]
mod tests;
