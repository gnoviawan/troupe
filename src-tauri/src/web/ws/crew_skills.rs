//! What a member knows how to do, over `/ws`: the seven `crew_skill_*`
//! requests (`crate::crew::skills`). Each change also reaches the watchers of
//! the `skills` scope.

use super::*;
use crate::crew::skills::SkillError;
use crate::crew::{CrewError, CrewStore};

fn parse<T: serde::de::DeserializeOwned>(payload: Value) -> Result<T, SkillError> {
    // The error may quote what was sent, so it goes back and is not logged.
    serde_json::from_value(payload)
        .map_err(|error| CrewError::Invalid(format!("malformed skill request: {error}")).into())
}

/// They read and write files and wait for whoever changes the crew, so they run
/// where waiting is allowed.
pub(super) async fn handle_crew_skills(id: String, request: &str, payload: Value) -> WsReply {
    let Some(store) = crate::crew::installed() else {
        return WsReply::err(
            id,
            WsErrorCode::Unsupported,
            "Crew is not available on this host",
        );
    };
    let name = request.to_string();
    let answered = tokio::task::spawn_blocking(move || answer(&store, &name, payload)).await;
    let answered = answered
        .unwrap_or_else(|_| Err(CrewError::Io("the request did not finish".into()).into()));
    match answered {
        Ok(payload) => WsReply::ok(id, Some(payload)),
        Err(error) => {
            info!("[crew] {request} refused ({})", error.code());
            let mut reply = WsReply::err_with_code(id, error.code(), error.to_string());
            if let (SkillError::Refused(refused), Some(err)) = (error, &mut reply.err) {
                err.details = Some(json!(refused));
            }
            reply
        }
    }
}

fn answer(store: &CrewStore, request: &str, payload: Value) -> Result<Value, SkillError> {
    Ok(match request {
        "crew_skill_get" => json!(store.skill(&parse(payload)?)?),
        "crew_skill_write" => json!(store.write_skill(parse(payload)?)?),
        "crew_skill_set" => json!(store.set_skill(&parse(payload)?)?),
        "crew_skill_answer" => json!(store.answer_skill_offer(parse(payload)?)?),
        "crew_skill_undo" => json!(store.undo_skill(&parse(payload)?)?),
        "crew_skill_file" => json!(store.answer_skill_file(&parse(payload)?)?),
        "crew_skill_delete" => json!(store.delete_skill(&parse(payload)?)?),
        other => {
            return Err(CrewError::Invalid(format!("unknown skill request {other}")).into());
        }
    })
}

#[cfg(test)]
#[path = "crew_skills_tests.rs"]
mod tests;
