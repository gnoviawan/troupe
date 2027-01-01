//! `Automation` frames: the `automation_*` tools, answered by the host
//! automation service for the calling session's project. An automation of
//! another project is `not_found`. Logs carry the tool, the automation id and
//! counts, never op payloads. `crew_routine_propose` is answered here too, for
//! a crew member's chat instead of a project.

use std::sync::Arc;
use std::time::Instant;

use parking_lot::Mutex;
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Value};

use super::HostPlanServer;
use crate::acp::host_mcp::automation_tools::{
    self, AutomationApplyOpsInput, AutomationCreateInput, AutomationRefInput, AutomationTool,
    PROPOSAL_SAVED_WITHIN,
};
use crate::acp::host_mcp::FrameReply;
use crate::acp::session_persistence::UNASSIGNED_PROJECT_ID;
use crate::automation::events::EventTrigger;
use crate::automation::mcp::ServerTools;
use crate::automation::model::{AutomationId, Op, Trigger};
use crate::automation::routines::{RoutineDraft, RoutineWhen};
use crate::automation::scope::{Missed, Owner};
use crate::automation::service::{AutomationDetail, AutomationService, ServiceError};
use crate::crew::model::{CrewGroup, MemberId};
use crate::crew::CrewStore;
use troupe_protocol::ws::CrewNoteFrom;

/// One proposal is saved at a time, so a second try finds the first.
static PROPOSING: Mutex<()> = Mutex::new(());

/// The calling session as the tools see it.
struct Caller {
    project_id: String,
    /// The config id of the session's agent, when it was launched from a
    /// saved config: the id an agent node names.
    agent_id: Option<String>,
    /// Redacted, for logs.
    session: String,
}

/// A refused call: the wire code and the agent-facing body
/// `{code, message, ...}`, which carries what the agent needs to recover.
struct Refusal {
    code: &'static str,
    body: Value,
}

impl Refusal {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            body: json!({ "code": code, "message": message.into() }),
        }
    }

    fn with(mut self, key: &str, value: Value) -> Self {
        self.body[key] = value;
        self
    }

    fn reply(self) -> FrameReply {
        let message = self.body["message"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        FrameReply {
            result: Some(self.body),
            ..FrameReply::err_code(self.code, message)
        }
    }
}

impl From<ServiceError> for Refusal {
    fn from(error: ServiceError) -> Self {
        let refusal = Self::new(error.code(), error.to_string());
        match error {
            ServiceError::RevisionConflict { current } => {
                refusal.with("current_revision", json!(current))
            }
            ServiceError::HasIssues(issues) => refusal.with("issues", json!(issues)),
            _ => refusal,
        }
    }
}

/// `crew_routine_propose`'s input with its `when` read.
#[derive(serde::Deserialize)]
struct ProposedRoutine {
    name: String,
    message: String,
    when: RoutineWhen,
    #[serde(default)]
    missed: Option<Missed>,
    #[serde(default)]
    for_group: Option<bool>,
}

/// A routine as it is saved, and whose it is.
#[derive(Clone)]
struct Proposal {
    owner: Owner,
    draft: RoutineDraft,
}

/// One line per automation in `automation_list`.
#[derive(Serialize)]
struct Listed<'a> {
    id: &'a AutomationId,
    name: &'a str,
    revision: u64,
    approved_revision: Option<u64>,
    enabled: bool,
    trigger: &'a Trigger,
    nodes: usize,
}

impl HostPlanServer {
    pub(super) async fn automation_call(
        &self,
        session_id: &str,
        tool: Option<AutomationTool>,
        input: Option<Value>,
    ) -> FrameReply {
        let Some(tool) = tool else {
            return FrameReply::err("an automation frame needs a tool");
        };
        let session = crate::logging::redact_session_id(session_id);
        let Some(service) = self.automation_service() else {
            log::warn!(
                "[host-mcp] {} refused for session {session}: no automation service",
                tool.name()
            );
            return Refusal::new("unavailable", "automations are not available on this host")
                .reply();
        };
        if tool == AutomationTool::ProposeRoutine {
            return propose_routine(service, session_id, input).await;
        }
        let Some(caller) = self.caller(session_id) else {
            log::warn!(
                "[host-mcp] {} refused for session {session}: no project",
                tool.name()
            );
            return Refusal::new(
                "no_project",
                "this chat belongs to no project; automations live in a project",
            )
            .reply();
        };
        let input = input.unwrap_or(Value::Null);
        // Listing servers is network I/O, so it happens here and not on the
        // blocking answer.
        let mcp_servers = match tool {
            AutomationTool::Capabilities => {
                service.engine().mcp().refresh(&caller.project_id).await
            }
            _ => Vec::new(),
        };
        let answered = tokio::task::spawn_blocking(move || {
            answer(&service, &caller, tool, input, mcp_servers)
        })
        .await;
        match answered {
            Ok(Ok(result)) => FrameReply::ok_with(result),
            Ok(Err(refusal)) => {
                log::warn!(
                    "[host-mcp] {} refused for session {session}: {}",
                    tool.name(),
                    refusal.code
                );
                refusal.reply()
            }
            Err(error) => {
                log::error!(
                    "[host-mcp] {} stopped for session {session}: {error}",
                    tool.name()
                );
                Refusal::new("internal", "the automation call stopped").reply()
            }
        }
    }

    fn automation_service(&self) -> Option<Arc<AutomationService>> {
        self.automation
            .get()
            .cloned()
            .or_else(crate::automation::service::installed)
    }

    /// Test seam: answer automation frames from `service` instead of the
    /// installed one.
    #[cfg(test)]
    pub(crate) fn use_automation_service(&self, service: Arc<AutomationService>) {
        let _ = self.automation.set(service);
    }

    fn caller(&self, session_id: &str) -> Option<Caller> {
        let metadata = self.persistence.as_ref()?.metadata(session_id).ok()?;
        let project_id = metadata
            .project_id
            .filter(|project| !project.is_empty() && project != UNASSIGNED_PROJECT_ID)?;
        let agent_id = metadata
            .stable_agent_namespace
            .as_deref()
            .and_then(|namespace| namespace.strip_prefix("config:"))
            .map(str::to_string);
        Some(Caller {
            project_id,
            agent_id,
            session: crate::logging::redact_session_id(session_id),
        })
    }
}

/// `mcp_servers` is the fresh listing for `automation_capabilities`, empty
/// for every other tool.
fn answer(
    service: &AutomationService,
    caller: &Caller,
    tool: AutomationTool,
    input: Value,
    mcp_servers: Vec<ServerTools>,
) -> Result<Value, Refusal> {
    let project = caller.project_id.as_str();
    let session = caller.session.as_str();
    match tool {
        AutomationTool::Guide => {
            log::info!("[host-mcp] automation_guide for session {session}");
            Ok(Value::String(automation_tools::GUIDE.to_string()))
        }
        AutomationTool::Capabilities => {
            let agents = service.list_agents();
            let calling_agent_id = caller
                .agent_id
                .as_ref()
                .filter(|id| agents.iter().any(|agent| &agent.agent_id == *id));
            let secret_names = service.list_secret_names(project)?;
            log::info!(
                "[host-mcp] automation_capabilities for session {session}: {} agent(s), {} secret name(s), {} MCP server(s)",
                agents.len(),
                secret_names.len(),
                mcp_servers.len()
            );
            Ok(json!({
                "agents": agents,
                "secret_names": secret_names,
                "calling_agent_id": calling_agent_id,
                "mcp_servers": mcp_servers,
            }))
        }
        AutomationTool::List => {
            let automations = service.list(project)?;
            log::info!(
                "[host-mcp] automation_list for session {session}: {} automation(s)",
                automations.len()
            );
            let listed: Vec<Listed<'_>> = automations
                .iter()
                .map(|a| Listed {
                    id: &a.id,
                    name: &a.name,
                    revision: a.revision,
                    approved_revision: a.approved_revision,
                    enabled: a.enabled,
                    trigger: &a.trigger,
                    nodes: a.graph.nodes.len(),
                })
                .collect();
            Ok(json!({ "automations": listed }))
        }
        AutomationTool::Get => {
            let AutomationRefInput { id } = parse(input)?;
            let detail = owned(service, project, id)?;
            log::info!(
                "[host-mcp] automation_get {} for session {session}: {} issue(s)",
                detail.automation.id,
                detail.issues.len()
            );
            to_json(&detail)
        }
        AutomationTool::Create => {
            let AutomationCreateInput { name } = parse(input)?;
            let created = service.create(project, &name)?;
            log::info!(
                "[host-mcp] automation_create {} for session {session}",
                created.id
            );
            to_json(&created)
        }
        AutomationTool::ApplyOps => {
            let input: AutomationApplyOpsInput = parse(input)?;
            let ops = parse_ops(input.ops)?;
            let id = owned(service, project, input.id)?.automation.id;
            let applied = service.apply_ops(&id, input.base_revision, &ops)?;
            log::info!(
                "[host-mcp] automation_apply_ops {id} for session {session}: {} op(s), revision {}, {} issue(s)",
                ops.len(),
                applied.automation.revision,
                applied.issues.len()
            );
            to_json(&applied)
        }
        AutomationTool::Propose => {
            let AutomationRefInput { id } = parse(input)?;
            let id = owned(service, project, id)?.automation.id;
            let by = caller.agent_id.as_ref().and_then(|agent_id| {
                service
                    .list_agents()
                    .into_iter()
                    .find(|agent| &agent.agent_id == agent_id)
                    .map(|agent| agent.name)
            });
            let proposed = service.propose(&id, by)?;
            log::info!(
                "[host-mcp] automation_propose {id} for session {session}: revision {}",
                proposed.revision
            );
            Ok(Value::String(automation_tools::proposed_text(
                &proposed.name,
                proposed.revision,
                proposed.enabled,
            )))
        }
        // Answered before a project is looked up.
        AutomationTool::ProposeRoutine => Err(not_a_member_chat()),
    }
}

fn not_a_member_chat() -> Refusal {
    Refusal::new(
        "not_a_member_chat",
        "only a Troupe Crew member can propose a routine; use the automation tools here",
    )
}

/// `for_group` where there is no group to suggest one for. The one a person picked is
/// forgotten when the host restarts, so the member hears what to tell them.
fn no_group() -> Refusal {
    Refusal::new(
        "no_group",
        "for_group works in a group you are in, or after the user picked a group and asked you \
         for its routine. If they did, Troupe no longer knows which group: tell them plainly \
         to pick the group and ask you again. Leave for_group out for a routine of your own",
    )
}

/// `crew_routine_propose`: a routine of the member whose chat is
/// `session_id`, or of the group it may suggest one for, waiting for a person's
/// approval.
async fn propose_routine(
    service: Arc<AutomationService>,
    session_id: &str,
    input: Option<Value>,
) -> FrameReply {
    let asked = Instant::now();
    let session = crate::logging::redact_session_id(session_id);
    let member = crate::crew::installed().and_then(|crew| {
        let member = crew.member_working_in(session_id)?;
        let id = MemberId::parse(&member.id).ok()?;
        // Read now: the turn can end while an app is asked.
        let from = crew.works_from(session_id);
        let group = crew.may_suggest_for(session_id);
        Some((crew, id, member.name, from, group))
    });
    let Some((crew, member, name, from, group)) = member else {
        log::warn!("[host-mcp] crew_routine_propose refused for session {session}: not_a_member_chat");
        return not_a_member_chat().reply();
    };
    let proposal = match read_proposal(&service, &member, group, input).await {
        Ok(proposal) => proposal,
        Err(refusal) => {
            log::warn!(
                "[host-mcp] crew_routine_propose refused for session {session}: {}",
                refusal.code
            );
            return refusal.reply();
        }
    };
    let answered = tokio::task::spawn_blocking(move || {
        save_proposal(&service, &crew, &member, name, proposal, from, asked)
    })
    .await;
    match answered {
        Ok(Ok(result)) => {
            log::info!("[host-mcp] crew_routine_propose for session {session}: proposed");
            FrameReply::ok_with(result)
        }
        Ok(Err(refusal)) => {
            log::warn!(
                "[host-mcp] crew_routine_propose refused for session {session}: {}",
                refusal.code
            );
            refusal.reply()
        }
        Err(error) => {
            log::error!("[host-mcp] crew_routine_propose stopped for session {session}: {error}");
            Refusal::new("internal", "the routine call stopped").reply()
        }
    }
}

/// Saves what the member called `name` proposed at `asked` in the answer
/// `from`, and tells the user.
fn save_proposal(
    service: &AutomationService,
    crew: &CrewStore,
    member: &MemberId,
    name: String,
    proposal: Proposal,
    from: Option<CrewNoteFrom>,
    asked: Instant,
) -> Result<Value, Refusal> {
    let Proposal { owner, draft } = proposal;
    let next_runs = match &draft.when {
        RoutineWhen::Schedule(schedule) => service.preview(schedule)?,
        RoutineWhen::Event(_) => Vec::new(),
    };
    let one_at_a_time = PROPOSING.lock();
    // Asking the app takes time: the caller may be gone, or trying again.
    if matches!(draft.when, RoutineWhen::Event(_)) && asked.elapsed() > PROPOSAL_SAVED_WITHIN {
        return Err(Refusal::new(
            "unavailable",
            "the app took too long to answer; nothing was proposed, so try again",
        ));
    }
    let waiting = service.waiting_routine(owner.clone(), &draft)?;
    let is_new = waiting.is_none();
    let proposed = match waiting {
        Some(waiting) => waiting,
        None => service.create_routine(owner.clone(), draft)?,
    };
    drop(one_at_a_time);
    // Let go since the check above: that cleanup may have missed this one.
    if crew.state().member(member.as_str()).is_none() {
        service.delete_routine(&proposed.id, None)?;
        return Err(not_a_member_chat());
    }
    if matches!(&owner, Owner::Group(id) if crew.state().group(id).is_none()) {
        service.delete_routine(&proposed.id, None)?;
        return Err(no_group());
    }
    if let Some(from) = from {
        // The routine is saved: without the link it waits in Schedule alone.
        if let Err(error) = service.suggested_in(&proposed.id, &from) {
            log::warn!(
                "[host-mcp] no link to where routine {} was proposed: {error}",
                proposed.id
            );
        }
        if let Some(chat) = &from.chat_id {
            crate::crew::rooms::left_something_in(chat);
        }
    }
    if is_new {
        service.announce_proposal(&proposed, name);
    }
    Ok(json!({
        "routineId": proposed.id,
        "revision": proposed.revision,
        "whenLabel": service.when_label(&proposed),
        "nextRuns": next_runs,
    }))
}

/// The proposed routine. The app of an event routine may be named by its
/// name, and has to answer now: the member can still correct what is wrong.
async fn read_proposal(
    service: &AutomationService,
    member: &MemberId,
    group: Option<CrewGroup>,
    input: Option<Value>,
) -> Result<Proposal, Refusal> {
    let mut draft: ProposedRoutine = parse(input.unwrap_or(Value::Null))?;
    let group = if draft.for_group == Some(true) {
        Some(group.ok_or_else(no_group)?)
    } else {
        None
    };
    if group.is_some() && matches!(draft.when, RoutineWhen::Event(_)) {
        return Err(Refusal::new(
            "invalid_input",
            "a routine of a group runs at set times; to watch an app or a page, leave for_group out",
        ));
    }
    match &mut draft.when {
        RoutineWhen::Event(EventTrigger::AppItems(source)) => {
            service.name_to_app(member, source);
            service.check_app(member, source).await?;
        }
        // Its address is checked when it is saved. The page is not fetched before
        // a person turns the routine on: a member may have read the address in a
        // text from outside.
        RoutineWhen::Event(EventTrigger::Page(_)) | RoutineWhen::Schedule(_) => {}
    }
    // Who suggests it would do it. The one who leads answers without being picked,
    // so that goes on with whoever leads after it.
    let answers = group
        .as_ref()
        .filter(|group| group.lead.as_deref() != Some(member.as_str()))
        .map(|_| member.to_string());
    let owner = match group {
        Some(group) => Owner::Group(group.id),
        None => Owner::Member(member.clone()),
    };
    Ok(Proposal {
        owner,
        draft: RoutineDraft {
            name: draft.name,
            message: draft.message,
            when: draft.when,
            missed: draft.missed.unwrap_or_default(),
            answers,
        },
    })
}

/// `id` when it belongs to `project`; any other automation is not found.
fn owned(
    service: &AutomationService,
    project: &str,
    id: String,
) -> Result<AutomationDetail, Refusal> {
    let id = AutomationId::from(id);
    match service.get(&id) {
        Ok(detail) if detail.automation.project_id == project => Ok(detail),
        Ok(_) => Err(ServiceError::NotFound(id.to_string()).into()),
        Err(error) => Err(error.into()),
    }
}

fn parse<T: DeserializeOwned>(input: Value) -> Result<T, Refusal> {
    serde_json::from_value(input).map_err(|error| Refusal::new("invalid_input", error.to_string()))
}

fn parse_ops(ops: Vec<Value>) -> Result<Vec<Op>, Refusal> {
    ops.into_iter()
        .enumerate()
        .map(|(index, op)| {
            serde_json::from_value(op)
                .map_err(|error| Refusal::new("invalid_ops", format!("op {index}: {error}")))
        })
        .collect()
}

fn to_json(value: &impl Serialize) -> Result<Value, Refusal> {
    serde_json::to_value(value)
        .map_err(|error| Refusal::new("internal", format!("unencodable result: {error}")))
}

#[cfg(test)]
#[path = "automation_tests.rs"]
mod automation_tests;
