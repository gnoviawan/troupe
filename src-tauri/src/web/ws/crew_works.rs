//! Work until it is done over `/ws` (`crate::crew::rooms::works`): the `works`
//! scope of the `crew` watch, and a press on the card of a job.

use troupe_protocol::ws::{CrewWorkAnswerPayload, CrewWorkReply};

use super::*;
use crate::crew::rooms::model::RoomError;
use crate::crew::rooms::works::{works_value, Press, Work, WorkError, WORKS_SCOPE};
use crate::crew::rooms::RoomsEngine;
use crate::web::watch::{SubscribeError, WatchKind};

/// Subscribes to every job that is not over and the newest that are. From then
/// on the host knows that a person sees the card and can press it.
pub(super) fn watch_works(id: String, env: &HandlerEnv) -> WsReply {
    let Some(rooms) = crate::crew::rooms::installed() else {
        return super::crew_rooms::unavailable(id);
    };
    let kind = WatchKind::Crew;
    let hub = env.relay.watches();
    let subscribed = hub.try_subscribe(kind, WORKS_SCOPE, &env.out_tx, || {
        works_value(rooms.store())
            .inspect_err(|error| log::warn!("[crew-rooms] the works could not be read: {error}"))
            .ok()
    });
    match subscribed {
        Err(SubscribeError::StateUnread) => return super::crew_rooms::unavailable(id),
        Err(_) => {}
        Ok(_) => {
            let principal = env.browser_principal.get();
            if principal.is_none_or(|name| name != "remote-read-only") {
                rooms.works_are_shown();
            }
        }
    }
    super::watch::watch_reply(id, kind, WORKS_SCOPE, subscribed)
}

pub(super) fn handle_crew_work_answer(id: String, request: &WsRequest) -> WsReply {
    let Some(rooms) = crate::crew::rooms::installed() else {
        return super::crew_rooms::unavailable(id);
    };
    let command = request.command_id.as_deref();
    match answer(&rooms, &request.payload, command) {
        Ok(work) => WsReply::ok(id, Some(reply(&work))),
        Err(error) => {
            info!("[crew-rooms] crew_work_answer refused: {}", error.code());
            if let WorkError::Room(RoomError::Store(cause)) = &error {
                log::warn!("[crew-rooms] the store failed: {cause}");
            }
            let mut refused = WsReply::err_with_code(id, error.code(), error.to_string());
            if let (WorkError::Changed(work) | WorkError::OtherRuns(work), Some(shown)) =
                (&error, refused.err.as_mut())
            {
                shown.details = Some(reply(work));
            }
            refused
        }
    }
}

fn answer(rooms: &RoomsEngine, payload: &Value, command: Option<&str>) -> Result<Work, WorkError> {
    let parsed = CrewWorkAnswerPayload::deserialize(payload)
        .map_err(|error| RoomError::Invalid(format!("malformed payload: {error}")))?;
    rooms.answer_work(&Press {
        work: &parsed.work_id,
        rev: parsed.rev,
        answer: parsed.answer,
        rounds: parsed.rounds,
        command,
    })
}

/// The reply of a press that ran before, when nothing was pressed since.
pub(super) fn stored_answer(rooms: &RoomsEngine, work: &str, command: &str) -> Option<Value> {
    let work = rooms.store().work(work).ok()??;
    (work.command_id.as_deref() == Some(command)).then(|| reply(&work))
}

fn reply(work: &Work) -> Value {
    json!(CrewWorkReply { work: work.card() })
}
