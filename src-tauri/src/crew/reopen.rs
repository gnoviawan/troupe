//! Where a stopped crew chat reopens. A member's home chat reopens in the
//! member's home; a let-go member's chat reopens in its parked folder under
//! `.let-go/`, recorded when the member was let go. Both are checked on disk
//! (see [`super::home`]) on every reopen, on a blocking thread. A chat
//! recorded in the crew folder that is neither does not reopen.

use std::path::Path;

use super::store::CrewStore;
use crate::path_validation::strip_verbatim_prefix;

/// Where a stopped chat reopens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChatHome {
    /// Not a crew chat: it reopens where it was recorded.
    NotCrew,
    /// A crew chat: it reopens in this folder.
    At(String),
}

impl CrewStore {
    /// Where `chat`, recorded in `recorded_cwd`, reopens. `Err` carries a
    /// reason safe to show: the chat belongs to the crew but has no usable
    /// folder.
    pub fn home_of_chat(&self, chat: &str, recorded_cwd: &str) -> Result<ChatHome, String> {
        let member = self.chat_index().member(chat);
        if let Some(member) = member {
            return self
                .homes()
                .checked_home(&member)
                .map(|home| ChatHome::At(path_text(&home)))
                .map_err(|error| {
                    log::warn!("[crew] the home of {member} is not usable for a reopen: {error}");
                    format!("the home folder of crew member {member} is not usable")
                });
        }
        let retained = self.chat_index().retained(chat);
        if let Some((member, home)) = retained {
            let Some(name) = home else {
                return Err(format!(
                    "crew member {member} was let go with no home folder, so its chat cannot reopen"
                ));
            };
            return self
                .homes()
                .checked_parked(&name)
                .map(|home| ChatHome::At(path_text(&home)))
                .map_err(|error| {
                    log::warn!("[crew] the parked home of {member} is not usable: {error}");
                    format!("the parked home folder of crew member {member} is not usable")
                });
        }
        if self.in_crew_folder(recorded_cwd) {
            log::warn!("[crew] a chat recorded in the crew folder belongs to no member");
            return Err("this chat's crew home is no longer its own, so it cannot reopen".into());
        }
        Ok(ChatHome::NotCrew)
    }

    fn in_crew_folder(&self, cwd: &str) -> bool {
        let cwd = Path::new(cwd);
        let root = self.homes().root();
        cwd.starts_with(root)
            || std::fs::canonicalize(root)
                .is_ok_and(|real| cwd.starts_with(path_text(&real).as_str()))
    }
}

/// The folder a stopped chat recorded in `recorded_cwd` reopens in when it
/// is a crew chat; `Ok(None)` for any other chat, or a host without Crew.
/// The folder checks run on a blocking thread.
pub async fn reopen_cwd(chat: &str, recorded_cwd: &str) -> Result<Option<String>, String> {
    let Some(store) = super::installed() else {
        return Ok(None);
    };
    let (chat, recorded_cwd) = (chat.to_string(), recorded_cwd.to_string());
    let home = tokio::task::spawn_blocking(move || store.home_of_chat(&chat, &recorded_cwd))
        .await
        .map_err(|error| {
            log::warn!("[crew] the reopen folder check did not finish: {error}");
            "the crew home of this chat could not be checked".to_string()
        })??;
    match home {
        ChatHome::NotCrew => Ok(None),
        ChatHome::At(cwd) => Ok(Some(cwd)),
    }
}

fn path_text(path: &Path) -> String {
    strip_verbatim_prefix(&path.to_string_lossy()).into_owned()
}

#[cfg(test)]
#[path = "reopen_tests.rs"]
mod reopen_tests;
