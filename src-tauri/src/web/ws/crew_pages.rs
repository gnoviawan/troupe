//! What a person does with the page a routine watches: a first look before it is
//! turned on, and a look now. Troupe fetches the page only for these, for a
//! routine that is turned on, and for one that is.

use futures::future::BoxFuture;
use troupe_protocol::ws::{CrewPageLookPayload, CrewPageTryPayload};

use super::crew_routines::{parse, unavailable, Refusal};
use super::*;
use crate::automation::model::AutomationId;
use crate::automation::service::AutomationService;
use crate::crew::routine_watch::routine_view;
use crate::crew::CrewStore;

/// Boxed, so `route_request` does not hold a request to a site in its own frame.
pub(super) fn handle_crew_pages<'a>(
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
    let answered = if request == "crew_page_try" {
        try_out(payload, &service).await
    } else {
        look(payload, &service, &crew).await
    };
    match answered {
        Ok(payload) => WsReply::ok(id, Some(payload)),
        Err(refusal) => {
            info!("[crew-pages] {request} refused ({})", refusal.code);
            refusal.reply(id)
        }
    }
}

async fn try_out(payload: &Value, service: &AutomationService) -> Result<Value, Refusal> {
    let CrewPageTryPayload { url } = parse(payload)?;
    Ok(json!(service.try_page(&url).await?))
}

async fn look(
    payload: &Value,
    service: &AutomationService,
    crew: &CrewStore,
) -> Result<Value, Refusal> {
    let CrewPageLookPayload { routine_id } = parse(payload)?;
    let routine = service
        .look_at_page(&AutomationId::from(routine_id))
        .await?;
    let view = routine_view(service, &crew.state(), &routine)
        .ok_or_else(|| Refusal::new("not_found", "routine not found"))?;
    Ok(json!({ "routine": view }))
}

#[cfg(test)]
#[path = "crew_pages_tests.rs"]
mod tests;
