//! `crew_member_memory_tidy`: a person asks a member to tidy its notes
//! ([`crate::crew::tidy`]).

use futures::future::BoxFuture;

use super::crew_routines::{on_crew, parse, Refusal};
use super::*;
use crate::crew::post::host_agent;
use crate::crew::{tidy, CrewStore};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TidyPayload {
    member_id: String,
}

/// Boxed: it may open a chat, and every dispatch arm would otherwise hold that
/// whole future in the frame of `route_request`.
pub(super) fn handle_crew_member_memory_tidy<'a>(
    id: String,
    payload: &'a Value,
    env: &'a HandlerEnv,
) -> BoxFuture<'a, WsReply> {
    Box::pin(async move {
        let Some(crew) = crate::crew::installed() else {
            return WsReply::err(
                id,
                WsErrorCode::Unsupported,
                "Crew is not available on this host",
            );
        };
        match ask(payload, env, &crew).await {
            Ok(payload) => WsReply::ok(id, Some(payload)),
            Err(refusal) => {
                info!("[crew] a member was not asked to tidy ({})", refusal.code);
                refusal.reply(id)
            }
        }
    })
}

async fn ask(payload: &Value, env: &HandlerEnv, crew: &Arc<CrewStore>) -> Result<Value, Refusal> {
    let asked: TidyPayload = parse(payload)?;
    let member = on_crew(crew, &asked.member_id)?;
    let sent = tidy::ask(&env.acp, &env.relay, crew, &member, &host_agent).await;
    let chat = sent.map_err(|error| Refusal::not_started(&error, &asked.member_id))?;
    Ok(json!({ "chatId": chat }))
}

#[cfg(test)]
#[path = "crew_tidy_tests.rs"]
mod tests;
