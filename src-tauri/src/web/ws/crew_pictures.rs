//! A member's own picture over `/ws` (`crate::crew::pictures`): one is stored
//! first, and then `crew_member_upsert` gives its mark to the member.

use base64::Engine;
use troupe_protocol::ws::{
    CrewPicture, CrewPictureAddPayload, CrewPictureAdded, CrewPictureGetPayload,
};

use super::*;
use crate::crew::{CrewError, CrewStore};

/// `crew_picture_add` → the mark of the stored picture.
pub(super) async fn handle_crew_picture_add(id: String, payload: Value) -> WsReply {
    answer(id, "crew_picture_add", move |store| {
        let asked: CrewPictureAddPayload = parse(payload)?;
        let picture = store.add_picture(&asked.data)?;
        Ok(json!(CrewPictureAdded { picture }))
    })
    .await
}

/// `crew_picture_get` → the picture itself.
pub(super) async fn handle_crew_picture_get(id: String, payload: Value) -> WsReply {
    answer(id, "crew_picture_get", move |store| {
        let CrewPictureGetPayload { picture } = parse(payload)?;
        let bytes = store.picture(&picture)?;
        let data = base64::engine::general_purpose::STANDARD.encode(bytes);
        Ok(json!(CrewPicture { picture, data }))
    })
    .await
}

fn parse<T: serde::de::DeserializeOwned>(payload: Value) -> Result<T, CrewError> {
    serde_json::from_value(payload)
        .map_err(|error| CrewError::Invalid(format!("malformed picture request: {error}")))
}

async fn answer(
    id: String,
    request: &str,
    run: impl FnOnce(&CrewStore) -> Result<Value, CrewError> + Send + 'static,
) -> WsReply {
    let Some(store) = crate::crew::installed() else {
        return no_crew(id);
    };
    let ran = tokio::task::spawn_blocking(move || run(&store)).await;
    match ran.unwrap_or_else(|_| Err(CrewError::Io("the request did not finish".into()))) {
        Ok(value) => WsReply::ok(id, Some(value)),
        Err(error) => {
            // The error may quote what was sent, so it goes back and is not logged.
            info!("[crew] {request} refused ({})", error.code());
            WsReply::err_with_code(id, error.code(), error.to_string())
        }
    }
}

#[cfg(test)]
#[path = "crew_pictures_tests.rs"]
mod tests;
