//! The projects that everybody in the crew knows, over `/ws`
//! (`crate::crew::projects`). The changed view also reaches the watchers of the
//! crew.
//!
//! The folder of such a project opens with the session of every member, and
//! many agents read there without asking. So a device that may not approve adds
//! none. It may take some away and change their order.

use troupe_protocol::ws::CrewProjectsSetPayload;

use super::dispatch::approve_capability_refusal;
use super::*;
use crate::crew::projects::ProjectsError;
use crate::crew::CrewError;

/// `crew_projects_set` → the projects as they are now.
pub(super) async fn handle_crew_projects_set(
    id: String,
    payload: Value,
    env: &HandlerEnv,
) -> WsReply {
    let Some(store) = crate::crew::installed() else {
        return no_crew(id);
    };
    let refused = approve_capability_refusal(&id, env);
    let may_approve = refused.is_none();
    // The error may quote what was sent, so it goes back and is not logged.
    let asked = serde_json::from_value::<CrewProjectsSetPayload>(payload)
        .map_err(|error| CrewError::Invalid(format!("malformed projects request: {error}")).into());
    let answered: Result<_, ProjectsError> = match asked {
        Ok(asked) => {
            let change = tokio::task::spawn_blocking(move || {
                store.set_projects(asked.projects, may_approve)
            });
            change
                .await
                .unwrap_or_else(|_| Err(CrewError::Io("the request did not finish".into()).into()))
        }
        Err(error) => Err(error),
    };
    match answered {
        Ok(projects) => WsReply::ok(id, Some(json!(projects))),
        Err(error) => {
            info!("[crew] crew_projects_set refused ({})", error.code());
            let refused = refused.filter(|_| error == CrewError::ApproveNotAllowed.into());
            refused.unwrap_or_else(|| WsReply::err_with_code(id, error.code(), error.to_string()))
        }
    }
}

#[cfg(test)]
#[path = "crew_projects_tests.rs"]
mod tests;
