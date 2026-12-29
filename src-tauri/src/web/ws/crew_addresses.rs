//! The addresses Troupe knows, over `/ws` (`crate::crew::check`): the list
//! (`crew_addresses`), and one taken out of it or put back
//! (`crew_address_forget`). No address and no search is ever in a log or in an
//! error text, so nothing here repeats what was sent.

use super::*;
use crate::crew::{CrewError, CrewStore};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ListPayload {
    #[serde(default)]
    query: String,
    after: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ForgetPayload {
    address: String,
    /// Put it back.
    #[serde(default)]
    undone: bool,
}

/// The error of `serde` may quote what was sent.
fn parse<T: serde::de::DeserializeOwned>(payload: Value, want: &str) -> Result<T, CrewError> {
    serde_json::from_value(payload)
        .map_err(|_| CrewError::Invalid(format!("malformed payload (want {want})")))
}

pub(super) async fn handle_crew_addresses(id: String, payload: Value) -> WsReply {
    answered(id, "crew_addresses", move |store| {
        let ListPayload { query, after } = parse(payload, "query?, after?")?;
        store.known_addresses(&query, after.as_deref()).map(Some)
    })
    .await
}

pub(super) async fn handle_crew_address_forget(id: String, payload: Value) -> WsReply {
    answered(id, "crew_address_forget", move |store| {
        let ForgetPayload { address, undone } = parse(payload, "address, undone?")?;
        store.forget_address(&address, undone)
    })
    .await
}

/// Runs where waiting is allowed: the list is saved at once.
async fn answered(
    id: String,
    request: &str,
    answer: impl FnOnce(&CrewStore) -> Result<Option<Value>, CrewError> + Send + 'static,
) -> WsReply {
    let Some(store) = crate::crew::installed() else {
        return no_crew(id);
    };
    let answered = tokio::task::spawn_blocking(move || answer(&store)).await;
    match answered.unwrap_or_else(|_| Err(CrewError::Io("the request did not finish".into()))) {
        Ok(Some(payload)) => WsReply::ok(id, Some(payload)),
        Ok(None) => WsReply::err(
            id,
            WsErrorCode::NotFound,
            "this address was taken out too long ago to go back",
        ),
        Err(error) => {
            info!("[crew] {request} refused ({})", error.code());
            WsReply::err_with_code(id, error.code(), error.to_string())
        }
    }
}

#[cfg(test)]
#[path = "crew_addresses_tests.rs"]
mod tests;
