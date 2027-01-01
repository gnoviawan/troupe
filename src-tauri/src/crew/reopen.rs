//! Where a stopped crew chat reopens. Each chat of a member reopens in the
//! member's home; those of a let-go member reopen in its parked folder under
//! `.let-go/`, recorded when the member was let go. A chat that is being
//! deleted does not reopen, nor does one recorded in the crew folder that is
//! nobody's.
//!
//! The owner of a chat comes from the in-memory index, so a chat that is no
//! crew chat costs no disk read. A crew chat's folder is checked on disk
//! (see [`super::home`]) on a blocking thread, and the answer stays bound to
//! the owner it was worked out for: [`CrewReopen::verify`] refuses once the
//! member was let go, so nothing launches in a folder another owner has.

use std::path::Path;
use std::sync::Arc;

use super::seats::{Holder, Seat, Stand};
use super::store::CrewStore;
use crate::path_validation::strip_verbatim_prefix;

/// The folder a crew chat reopens in, bound to the owner it was worked out
/// for.
pub struct CrewReopen {
    /// The folder's real path.
    pub cwd: String,
    store: Arc<CrewStore>,
    chat: String,
    seat: Seat,
}

impl CrewReopen {
    /// `Ok` while the chat still has the owner `cwd` was worked out for.
    /// Call it right before the chat is launched in `cwd`.
    pub fn verify(&self) -> Result<(), String> {
        if self.store.seat(&self.chat).as_ref() == Some(&self.seat) {
            return Ok(());
        }
        log::warn!("[crew] a chat's crew member changed while the chat reopened");
        Err("this chat's crew member changed while it reopened; send again".into())
    }
}

impl CrewStore {
    /// Where `chat`, recorded in `recorded_cwd`, reopens: `Ok(None)` when it
    /// is no crew chat. `Err` carries a reason safe to show: the chat
    /// belongs to the crew but has no usable folder, or its owner changed
    /// while the folder was checked.
    pub async fn reopen_home(
        self: &Arc<Self>,
        chat: &str,
        recorded_cwd: &str,
    ) -> Result<Option<CrewReopen>, String> {
        let Some(seat) = self.seat(chat) else {
            if self.homes().holds_path(Path::new(recorded_cwd)) {
                log::warn!("[crew] a chat recorded in the crew folder belongs to no member");
                return Err(
                    "this chat's crew home is no longer its own, so it cannot reopen".into(),
                );
            }
            return Ok(None);
        };
        if seat.stand == Stand::Gone {
            return Err("this chat is being deleted, so it cannot reopen".into());
        }
        let store = Arc::clone(self);
        let checking = seat.clone();
        let cwd = tokio::task::spawn_blocking(move || store.folder_of(&checking))
            .await
            .map_err(|error| {
                log::warn!("[crew] the reopen folder check did not finish: {error}");
                "the crew home of this chat could not be checked".to_string()
            })??;
        let reopen = CrewReopen {
            cwd,
            store: Arc::clone(self),
            chat: chat.to_string(),
            seat,
        };
        reopen.verify()?;
        Ok(Some(reopen))
    }

    /// The checked real path of the folder of the member in `seat`. Blocking.
    fn folder_of(&self, seat: &Seat) -> Result<String, String> {
        let id = &seat.member;
        match &seat.holder {
            Holder::Hired { .. } => self
                .homes()
                .checked_home(id)
                .map(|home| path_text(&home))
                .map_err(|error| {
                    log::warn!("[crew] the home of {id} is not usable for a reopen: {error}");
                    format!("the home folder of crew member {id} is not usable")
                }),
            Holder::LetGo { home: None } => Err(format!(
                "crew member {id} was let go with no home folder, so its chat cannot reopen"
            )),
            Holder::LetGo { home: Some(name) } => self
                .homes()
                .checked_parked(name)
                .map(|home| path_text(&home))
                .map_err(|error| {
                    log::warn!("[crew] the parked home of {id} is not usable: {error}");
                    format!("the parked home folder of crew member {id} is not usable")
                }),
        }
    }
}

/// Where a stopped chat recorded in `recorded_cwd` reopens when it is a
/// crew chat; `Ok(None)` for any other chat, or a host without Crew.
pub async fn reopen_home(chat: &str, recorded_cwd: &str) -> Result<Option<CrewReopen>, String> {
    let Some(store) = super::installed() else {
        return Ok(None);
    };
    store.reopen_home(chat, recorded_cwd).await
}

/// [`reopen_home`] for a caller that launches at once: just the folder.
pub async fn reopen_cwd(chat: &str, recorded_cwd: &str) -> Result<Option<String>, String> {
    Ok(reopen_home(chat, recorded_cwd)
        .await?
        .map(|reopen| reopen.cwd))
}

fn path_text(path: &Path) -> String {
    strip_verbatim_prefix(&path.to_string_lossy()).into_owned()
}

#[cfg(test)]
#[path = "reopen_tests.rs"]
mod reopen_tests;
