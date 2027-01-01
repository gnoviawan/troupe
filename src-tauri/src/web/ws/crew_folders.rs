//! The folders a person gives a member to work in, over `/ws`
//! (`crate::crew::folders`). The changed view also reaches the watchers of the
//! crew.
//!
//! Many agents read in a folder they were opened with without asking. So a
//! device that may not approve gives a member none, and puts none back. It may
//! take one away.

use troupe_protocol::ws::{CrewFolderAddPayload, CrewFolderRemovePayload, CrewFolders};

use super::dispatch::approve_capability_refusal;
use super::*;
use crate::crew::folders::FolderError;
use crate::crew::CrewError;

fn parse<T: serde::de::DeserializeOwned>(payload: Value) -> Result<T, FolderError> {
    // The error may quote what was sent, so it goes back and is not logged.
    serde_json::from_value(payload)
        .map_err(|error| CrewError::Invalid(format!("malformed folder request: {error}")).into())
}

fn reply(id: String, request: &str, answered: Result<CrewFolders, FolderError>) -> WsReply {
    match answered {
        Ok(folders) => WsReply::ok(id, Some(json!(folders))),
        Err(error) => {
            info!("[crew] {request} refused ({})", error.code());
            WsReply::err_with_code(id, error.code(), error.to_string())
        }
    }
}

/// `crew_folder_add` → the member's folders. It opens the folder, so it takes as
/// long as the disk does, or a person who is asked by the system.
pub(super) async fn handle_crew_folder_add(
    id: String,
    payload: Value,
    env: &HandlerEnv,
) -> WsReply {
    if let Some(refused) = approve_capability_refusal(&id, env) {
        return refused;
    }
    let Some(store) = crate::crew::installed() else {
        return no_crew(id);
    };
    let answered = match parse::<CrewFolderAddPayload>(payload) {
        Ok(asked) => store.add_folder(asked).await,
        Err(error) => Err(error),
    };
    reply(id, "crew_folder_add", answered)
}

/// `crew_folder_remove` → the member's folders.
pub(super) async fn handle_crew_folder_remove(
    id: String,
    payload: Value,
    env: &HandlerEnv,
) -> WsReply {
    let Some(store) = crate::crew::installed() else {
        return no_crew(id);
    };
    let answered = match parse::<CrewFolderRemovePayload>(payload) {
        Ok(asked) => {
            let refused = asked.undone.then(|| approve_capability_refusal(&id, env));
            if let Some(refused) = refused.flatten() {
                return refused;
            }
            let change = tokio::task::spawn_blocking(move || store.remove_folder(&asked));
            change
                .await
                .unwrap_or_else(|_| Err(CrewError::Io("the request did not finish".into()).into()))
        }
        Err(error) => Err(error),
    };
    reply(id, "crew_folder_remove", answered)
}

#[cfg(test)]
#[path = "crew_folders_tests.rs"]
mod tests;
