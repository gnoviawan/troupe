//! Teams that members suggest, over `/ws` (`crate::crew::teams`): the `teams`
//! scope of the `crew` watch, and what a person says to one.

use troupe_protocol::ws::CrewTeamAnswerPayload;

use super::crew::no_crew;
use super::*;
use crate::crew::post::host_agent;
use crate::crew::teams::{go_on, TeamError, TEAMS_SCOPE};
use crate::crew::{CrewError, CrewStore};
use crate::web::watch::WatchKind;

/// Subscribes to the proposals. From then on the host knows that a person sees
/// the card and can press it.
pub(super) fn watch_teams(id: String, crew: &CrewStore, env: &HandlerEnv) -> WsReply {
    let kind = WatchKind::Crew;
    let hub = env.relay.watches();
    let subscribed = hub.subscribe(kind, TEAMS_SCOPE, &env.out_tx, || crew.teams.value());
    let principal = env.browser_principal.get();
    if subscribed.is_ok() && principal.is_none_or(|name| name != "remote-read-only") {
        crew.teams.are_shown();
    }
    super::watch::watch_reply(id, kind, TEAMS_SCOPE, subscribed)
}

/// `crew_team_answer` → the proposal as it is then. After a yes who suggested it
/// goes on by itself.
pub(super) async fn handle_crew_team_answer(
    id: String,
    payload: Value,
    env: &HandlerEnv,
) -> WsReply {
    let Some(store) = crate::crew::installed() else {
        return no_crew(id);
    };
    let crew = Arc::clone(&store);
    // It writes files and waits for whoever changes the crew.
    let answered = tokio::task::spawn_blocking(move || {
        let said: CrewTeamAnswerPayload = serde_json::from_value(payload).map_err(|error| {
            // The error may quote what was sent, so it goes back and is not logged.
            CrewError::Invalid(format!("malformed answer to a team: {error}"))
        })?;
        crew.answer_team(&said)
    })
    .await
    .unwrap_or_else(|_| Err(CrewError::Io("the request did not finish".into()).into()));
    match answered {
        Ok(answered) => {
            if answered.is_new {
                let (acp, relay) = (Arc::clone(&env.acp), Arc::clone(&env.relay));
                let proposal = answered.proposal.clone();
                tokio::spawn(go_on(acp, relay, store, &host_agent, proposal));
            }
            WsReply::ok(id, Some(json!(answered.proposal)))
        }
        Err(error) => {
            info!("[crew] crew_team_answer refused ({})", error.code());
            let mut reply = WsReply::err_with_code(id, error.code(), error.to_string());
            if let (TeamError::Refused(refused), Some(err)) = (error, &mut reply.err) {
                err.details = Some(json!(refused));
            }
            reply
        }
    }
}
