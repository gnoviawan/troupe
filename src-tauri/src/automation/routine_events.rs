//! What the routine calls need to know about an event routine's app: whether
//! its tool may be checked, and what Crew shows of it.

use chrono_tz::Tz;
use troupe_protocol::ASK_FOR_FEWER;

use super::engine::poll::{
    APP_NOT_CONNECTED, APP_SIGN_IN_NEEDED, APP_TOOL_MISSING, APP_TOOL_NOT_READ_ONLY,
    APP_UNAVAILABLE,
};
use super::events::{day_start, summary, AppItems, ITEMS_INVALID, MAX_LISTED, TOO_MANY_ITEMS};
use super::mcp::{Listing, McpFailure};
use super::model::{Automation, Issue, IssueCode};
use super::policy::trigger_summary;
use super::routines::CrewRoutine;
use super::scope::Scope;
use super::service::{argument_issues, AutomationService, ServiceError, ServiceResult};
use super::suggest::host_timezone;
use crate::crew::model::MemberId;

pub(super) fn one_issue(code: IssueCode, message: String) -> ServiceError {
    ServiceError::HasIssues(vec![Issue {
        node_id: None,
        code,
        message,
    }])
}

/// Why `tool` of `app` cannot be checked, for a person. `reason` is the stop
/// reason a check would fail with. Never what the app said.
pub(super) fn refusal(reason: &str, app: &str, tool: &str) -> ServiceError {
    let (code, message) = match reason {
        APP_NOT_CONNECTED => (
            IssueCode::UnknownMcpServer,
            format!("{app:?} is not one of this member's apps"),
        ),
        APP_SIGN_IN_NEEDED => (
            IssueCode::McpServerUnavailable,
            format!("{app} needs a sign-in; sign in to it in the MCP settings"),
        ),
        APP_UNAVAILABLE => (
            IssueCode::McpServerUnavailable,
            format!("{app} did not answer; try again when it works"),
        ),
        APP_TOOL_MISSING => (
            IssueCode::UnknownMcpTool,
            format!("{app} has no tool {tool:?}"),
        ),
        APP_TOOL_NOT_READ_ONLY => (
            IssueCode::McpToolNotReadOnly,
            format!("{app} does not mark {tool:?} as read-only, so a routine cannot check with it"),
        ),
        ITEMS_INVALID => (
            IssueCode::AppItemsInvalid,
            format!("{app} answered, but not with items that these fields fit"),
        ),
        TOO_MANY_ITEMS => (
            IssueCode::AppItemsInvalid,
            format!("{app} answered more than {MAX_LISTED} items; {ASK_FOR_FEWER}"),
        ),
        _ => (
            IssueCode::AppCheckFailed,
            format!(
                "{app} gave no answer that can be read; the arguments may be wrong, or the answer too long"
            ),
        ),
    };
    one_issue(code, message)
}

impl AutomationService {
    /// Asks the app now whether `source` can be checked: it is one of the
    /// member's, it answers, and the tool is there, takes these arguments and
    /// says that it only reads. A person turns on no routine without this.
    pub async fn check_app(&self, member: &MemberId, source: &AppItems) -> ServiceResult<()> {
        let scope = Scope::member_key(member);
        let mcp = self.engine().mcp();
        let Some(server) = mcp.server(&scope, &source.server_id) else {
            return Err(refusal(APP_NOT_CONNECTED, &source.server_id, &source.tool));
        };
        let refuse = |reason| Err(refusal(reason, &server.name, &source.tool));
        let tools = match mcp.list(&scope, &server).await {
            Listing::Ready { tools, .. } => tools,
            Listing::Failed {
                failure: McpFailure::AuthRequired,
                ..
            } => return refuse(APP_SIGN_IN_NEEDED),
            Listing::Failed { .. } | Listing::Pending => return refuse(APP_UNAVAILABLE),
        };
        let Some(tool) = tools.iter().find(|tool| tool.name == source.tool) else {
            return refuse(APP_TOOL_MISSING);
        };
        if !tool.read_only {
            return refuse(APP_TOOL_NOT_READ_ONLY);
        }
        let problems = argument_issues(tool, &source.arguments);
        if problems.is_empty() {
            Ok(())
        } else {
            Err(one_issue(
                IssueCode::InvalidMcpArguments,
                problems.join("; "),
            ))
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
