//! Where a stopped crew chat reopens. A member's home chat reopens in the
//! member's home; a let-go member's chat reopens in its parked folder under
//! `.let-go/`, recorded when the member was let go. A chat recorded in the
//! crew folder that is neither does not reopen.
//!
//! The owner of a chat comes from the in-memory index, so a chat that is no
//! crew chat costs no disk read. A crew chat's folder is checked on disk
//! (see [`super::home`]) on a blocking thread, and the answer stays bound to
//! the owner it was worked out for: [`CrewReopen::verify`] refuses once the
//! member was let go, so nothing launches in a folder another owner has.

use std::path::Path;
use std::sync::Arc;

use super::model::MemberId;
use super::store::CrewStore;
use crate::path_validation::strip_verbatim_prefix;

/// Who a crew chat belongs to, as the index answers it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ChatOwner {
    /// The home chat of the member `id`, hired at `hire` (its `createdAt`).
    Member { id: MemberId, hire: u64 },
    /// The chat of a let-go member, kept with its parked folder name.
    LetGo { id: MemberId, home: Option<String> },
}

/// The folder a crew chat reopens in, bound to the owner it was worked out
/// for.
pub struct CrewReopen {
    /// The folder's real path.
    pub cwd: String,
    store: Arc<CrewStore>,
    chat: String,
    owner: ChatOwner,
}

impl CrewReopen {
    /// `Ok` while the chat still has the owner `cwd` was worked out for.
    /// Call it right before the chat is launched in `cwd`.
    pub fn verify(&self) -> Result<(), String> {
        if self.store.chat_owner(&self.chat).as_ref() == Some(&self.owner) {
            return Ok(());
        }
        log::warn!("[crew] a chat's crew member changed while the chat reopened");
        Err("this chat's crew member changed while it reopened; send again".into())
    }
}

impl CrewStore {
    pub(super) fn chat_owner(&self, chat: &str) -> Option<ChatOwner> {
        let index = self.chat_index();
        if let Some((id, hire)) = index.member_hire(chat) {
            return Some(ChatOwner::Member { id, hire });
        }
        index
            .retained(chat)
            .map(|(id, home)| ChatOwner::LetGo { id, home })
    }

    /// Where `chat`, recorded in `recorded_cwd`, reopens: `Ok(None)` when it
    /// is no crew chat. `Err` carries a reason safe to show: the chat
    /// belongs to the crew but has no usable folder, or its owner changed
    /// while the folder was checked.
    pub async fn reopen_home(
        self: &Arc<Self>,
        chat: &str,
        recorded_cwd: &str,
    ) -> Result<Option<CrewReopen>, String> {
        let Some(owner) = self.chat_owner(chat) else {
            if self.homes().holds_path(Path::new(recorded_cwd)) {
                log::warn!("[crew] a chat recorded in the crew folder belongs to no member");
                return Err(
                    "this chat's crew home is no longer its own, so it cannot reopen".into(),
                );
            }
            return Ok(None);
        };
        let store = Arc::clone(self);
        let checking = owner.clone();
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
            owner,
        };
        reopen.verify()?;
        Ok(Some(reopen))
    }

    /// The checked real path of `owner`'s folder. Blocking.
    fn folder_of(&self, owner: &ChatOwner) -> Result<String, String> {
        match owner {
            ChatOwner::Member { id, .. } => self
                .homes()
                .checked_home(id)
                .map(|home| path_text(&home))
                .map_err(|error| {
                    log::warn!("[crew] the home of {id} is not usable for a reopen: {error}");
                    format!("the home folder of crew member {id} is not usable")
                }),
            ChatOwner::LetGo { id, home: None } => Err(format!(
                "crew member {id} was let go with no home folder, so its chat cannot reopen"
            )),
            ChatOwner::LetGo {
                id,
                home: Some(name),
            } => self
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
