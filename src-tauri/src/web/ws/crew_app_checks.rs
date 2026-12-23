//! What the event routine editor offers: the tools of a member's apps that a
//! routine can check, and what one of them answers now. Both change nothing
//! here but start the app, so they need write access.

use futures::future::BoxFuture;

use super::crew_routines::{on_crew, parse, unavailable, Refusal};
use super::*;
use crate::automation::app_sample::SampleRequest;
use crate::automation::model::{NamedTemplate, Template};
use crate::automation::service::AutomationService;
use crate::crew::CrewStore;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ChecksPayload {
    member_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SamplePayload {
    member_id: String,
    server_id: String,
    tool: String,
    arguments: Vec<ArgumentPayload>,
    items: Option<Template>,
    key: Option<Template>,
    time: Option<Template>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ArgumentPayload {
    name: String,
    value: Template,
}

/// Boxed, so `route_request` does not hold a call to an app in its own frame.
pub(super) fn handle_crew_app_checks<'a>(
    id: String,
    request: &'a str,
    payload: &'a Value,
) -> BoxFuture<'a, WsReply> {
    Box::pin(reply_to(id, request, payload))
}

async fn reply_to(id: String, request: &str, payload: &Value) -> WsReply {
    let Some(service) = crate::automation::service::installed() else {
        return unavailable(id);
    };
    let Some(crew) = crate::crew::installed() else {
        return WsReply::err(
            id,
            WsErrorCode::Unsupported,
            "Crew is not available on this host",
        );
    };
    let answered = if request == "crew_app_sample" {
        sample(payload, &service, &crew).await
    } else {
        checks(payload, &service, &crew).await
    };
    match answered {
        Ok(payload) => WsReply::ok(id, Some(payload)),
        Err(refusal) => {
            info!("[crew-apps] {request} refused ({})", refusal.code);
            refusal.reply(id)
        }
    }
}

async fn checks(
    payload: &Value,
    service: &AutomationService,
    crew: &CrewStore,
) -> Result<Value, Refusal> {
    let asked: ChecksPayload = parse(payload)?;
    let member = on_crew(crew, &asked.member_id)?;
    Ok(json!({ "apps": service.app_checks(&member).await }))
}

async fn sample(
    payload: &Value,
    service: &AutomationService,
    crew: &CrewStore,
) -> Result<Value, Refusal> {
    let asked: SamplePayload = parse(payload)?;
    let member = on_crew(crew, &asked.member_id)?;
    let request = SampleRequest {
        server_id: asked.server_id,
        tool: asked.tool,
        arguments: asked
            .arguments
            .into_iter()
            .map(|argument| NamedTemplate {
                name: argument.name,
                value: argument.value,
            })
            .collect(),
        items: asked.items,
        key: asked.key,
        time: asked.time,
    };
    let sampled = service.app_sample(&member, request).await?;
    Ok(json!(sampled))
}

#[cfg(test)]
#[path = "crew_app_checks_tests.rs"]
mod tests;
