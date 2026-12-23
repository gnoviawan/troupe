//! What the routine calls need to know about an event routine's app: whether
//! its tool may be checked, and what Crew shows of it.

use chrono_tz::Tz;

use super::events::{day_start, summary, AppItems};
use super::mcp::{Listing, McpFailure};
use super::model::{Automation, Issue, IssueCode};
use super::policy::trigger_summary;
use super::routines::CrewRoutine;
use super::scope::Scope;
use super::service::{argument_issues, AutomationService, ServiceError, ServiceResult};
use super::suggest::host_timezone;
use crate::crew::model::MemberId;

impl AutomationService {
    /// Asks the app now whether `source` can be checked: it is one of the
    /// member's, it answers, and the tool is there, takes these arguments and
    /// says that it only reads. A person turns on no routine without this.
    pub async fn check_app(&self, member: &MemberId, source: &AppItems) -> ServiceResult<()> {
        let scope = Scope::member_key(member);
        let refuse = |code, message: String| {
            Err(ServiceError::HasIssues(vec![Issue {
                node_id: None,
                code,
                message,
            }]))
        };
        let mcp = self.engine().mcp();
        let Some(server) = mcp.server(&scope, &source.server_id) else {
            return refuse(
                IssueCode::UnknownMcpServer,
                format!("{:?} is not one of this member's apps", source.server_id),
            );
        };
        let app = &server.name;
        let tools = match mcp.list(&scope, &server).await {
            Listing::Ready { tools, .. } => tools,
            Listing::Failed {
                failure: McpFailure::AuthRequired,
                ..
            } => {
                return refuse(
                    IssueCode::McpServerUnavailable,
                    format!("{app} needs a sign-in; sign in to it in the MCP settings"),
                )
            }
            Listing::Failed { .. } | Listing::Pending => {
                return refuse(
                    IssueCode::McpServerUnavailable,
                    format!("{app} did not answer; try again when it works"),
                )
            }
        };
        let Some(tool) = tools.iter().find(|tool| tool.name == source.tool) else {
            return refuse(
                IssueCode::UnknownMcpTool,
                format!("{app} has no tool {:?}", source.tool),
            );
        };
        if !tool.read_only {
            return refuse(
                IssueCode::McpToolNotReadOnly,
                format!(
                    "{app} does not mark {:?} as read-only, so a routine cannot check with it",
                    source.tool
                ),
            );
        }
        let problems = argument_issues(tool, &source.arguments);
        if problems.is_empty() {
            Ok(())
        } else {
            refuse(IssueCode::InvalidMcpArguments, problems.join("; "))
        }
    }

    /// Members know their apps by name: a `server_id` that is the name of
    /// exactly one of the member's apps becomes its id.
    pub fn name_to_app(&self, member: &MemberId, source: &mut AppItems) {
        let servers = self.engine().mcp().servers(&Scope::member_key(member));
        if super::mcp::find_server(&servers, &source.server_id).is_some() {
            return;
        }
        let mut named = servers
            .iter()
            .filter(|server| server.name.eq_ignore_ascii_case(source.server_id.trim()));
        if let (Some(server), None) = (named.next(), named.next()) {
            source.server_id = server.server_id.clone();
        }
    }

    /// When `routine` runs, in words, with its app's name.
    pub fn when_label(&self, routine: &Automation) -> String {
        match routine.event() {
            Some(source) => {
                let server = self
                    .engine()
                    .mcp()
                    .server(&routine.project_id, &source.server_id);
                summary(source, server.as_ref().map(|server| server.name.as_str()))
            }
            None => trigger_summary(&routine.trigger),
        }
    }

    /// `view` of `routine` with what only an event routine has; any other
    /// stays as it is.
    pub fn with_events(&self, mut view: CrewRoutine, routine: &Automation) -> CrewRoutine {
        let Some(source) = routine.event() else {
            return view;
        };
        view.when_label = self.when_label(routine);
        let tz = source
            .active_hours
            .as_ref()
            .and_then(|hours| hours.timezone.parse::<Tz>().ok())
            .unwrap_or_else(host_timezone);
        let store = self.engine().store();
        let today = day_start(tz, self.engine().now_ms());
        let facts = store
            .event_runs_since(&routine.id, today)
            .and_then(|runs| Ok((runs, store.event_state(&routine.id)?.failing)));
        match facts {
            Ok((runs, failing)) => {
                view.events_today = Some(runs);
                // A routine that is off checks nothing.
                view.failing = Some(failing && routine.armed());
            }
            Err(error) => {
                log::warn!("[Automation] events of {} unreadable: {error}", routine.id);
            }
        }
        view
    }
}
