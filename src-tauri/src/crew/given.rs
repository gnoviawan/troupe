//! What each chat of a member was last given of what a person chose for the
//! member, on disk. [`super::picks`] compares it with the record before a turn
//! and gives the chat only what is different, so what someone picked in the
//! chat itself stays until the member's own choice for that option changes.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use parking_lot::Mutex;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};

use super::model::{CrewMember, CrewState};
use crate::acp::approval_reach::is_mode_id;
use crate::acp::atomic_file;
use crate::acp::worker_chats::Provider;

/// The file, in the data dir.
pub(super) const FILE_NAME: &str = "crew-given.json";

/// What one chat was given. The mode is not in it: [`super::asking`] decides
/// that one before every turn.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct Given {
    pub(super) model: Option<String>,
    pub(super) options: BTreeMap<String, String>,
    /// The model the chat had while none was chosen for the member.
    pub(super) usual_model: Option<String>,
    /// The number of the last [`SignIn`] the chat has.
    pub(super) sign_in: u64,
}

impl Given {
    /// What a chat that has everything of `member` was given.
    pub(super) fn all_of(member: &CrewMember) -> Self {
        let brain = &member.brain;
        let options = brain.config_options.iter();
        let options = options.filter(|(id, _)| !is_mode_id(id));
        Self {
            model: brain.model.clone().filter(|model| !model.is_empty()),
            options: options
                .map(|(id, value)| (id.clone(), value.clone()))
                .collect(),
            ..Self::default()
        }
    }
}

/// The sign-in a person picked for a member in its personal chat.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SignIn {
    /// Counts up over all picks, from one.
    pub(super) number: u64,
    /// The hire it is for.
    hire: u64,
    pub(super) provider: Provider,
    /// `None` follows the default one again.
    pub(super) account: Option<String>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct File {
    #[serde(deserialize_with = "known_entries")]
    chats: BTreeMap<String, Given>,
    /// The last one of each member, by its id.
    #[serde(deserialize_with = "known_entries")]
    sign_ins: BTreeMap<String, SignIn>,
}

/// The entries this version can read. A newer one may have saved others, such as
/// a sign-in with a provider this one does not know.
fn known_entries<'de, T, D>(from: D) -> Result<BTreeMap<String, T>, D::Error>
where
    T: DeserializeOwned,
    D: Deserializer<'de>,
{
    let all = BTreeMap::<String, serde_json::Value>::deserialize(from)?;
    let count = all.len();
    let known: BTreeMap<String, T> = all
        .into_iter()
        .filter_map(|(id, entry)| Some((id, serde_json::from_value(entry).ok()?)))
        .collect();
    if known.len() < count {
        log::warn!(
            "[crew-picks] {} entries of what the chats were given could not be read",
            count - known.len()
        );
    }
    Ok(known)
}

/// [`Given`] by chat id. A file that cannot be read costs what was changed for
/// a member while the host was down, so that is only logged.
pub(super) struct GivenChats {
    path: PathBuf,
    file: Mutex<File>,
}

impl GivenChats {
    /// The entries of the chats and members in `state`.
    pub(super) fn open(data_dir: &Path, state: &CrewState) -> Self {
        let path = data_dir.join(FILE_NAME);
        let read = std::fs::read(&path).and_then(|bytes| Ok(serde_json::from_slice(&bytes)?));
        let mut file: File = read.unwrap_or_else(|error| {
            if error.kind() != std::io::ErrorKind::NotFound {
                log::warn!("[crew-picks] what the chats were given could not be read: {error}");
            }
            File::default()
        });
        let personal = state.members.iter().filter_map(|m| m.chat_id.as_deref());
        let placed = state.place_chats.iter().map(|chat| chat.chat_id.as_str());
        let chats: HashSet<&str> = personal.chain(placed).collect();
        file.chats.retain(|chat, _| chats.contains(chat.as_str()));
        file.sign_ins
            .retain(|member, _| state.member(member).is_some());
        Self {
            path,
            file: Mutex::new(file),
        }
    }

    pub(super) fn get(&self, chat: &str) -> Option<Given> {
        self.file.lock().chats.get(chat).cloned()
    }

    pub(super) fn put(&self, chat: &str, given: Given) {
        self.change(|file| {
            file.chats.insert(chat.to_string(), given);
        });
    }

    /// The last sign-in a person picked for `member`.
    pub(super) fn sign_in(&self, member: &CrewMember) -> Option<SignIn> {
        let file = self.file.lock();
        let sign_in = file.sign_ins.get(&member.id);
        sign_in
            .filter(|sign_in| sign_in.hire == member.created_at)
            .cloned()
    }

    /// Someone picked `account` for `member` in `chat`, which runs on it.
    pub(super) fn put_sign_in(
        &self,
        member: &CrewMember,
        chat: &str,
        provider: Provider,
        account: Option<String>,
    ) {
        self.change(|file| {
            let picked = file.sign_ins.values().map(|sign_in| sign_in.number);
            // A chat can have one whose entry was not read.
            let given = file.chats.values().map(|given| given.sign_in);
            let last = picked.chain(given).max();
            let number = last.unwrap_or(0) + 1;
            let sign_in = SignIn {
                number,
                hire: member.created_at,
                provider,
                account,
            };
            file.sign_ins.insert(member.id.clone(), sign_in);
            let given = file.chats.entry(chat.to_string());
            let given = given.or_insert_with(|| Given::all_of(member));
            given.sign_in = number;
        });
    }

    /// `chat` was deleted.
    pub(super) fn forget(&self, chat: &str) {
        self.change(|file| {
            file.chats.remove(chat);
        });
    }

    /// Writes when `change` changed something.
    fn change(&self, change: impl FnOnce(&mut File)) {
        let mut file = self.file.lock();
        let mut next = file.clone();
        change(&mut next);
        if next.chats == file.chats && next.sign_ins == file.sign_ins {
            return;
        }
        *file = next;
        let written = serde_json::to_vec_pretty(&*file)
            .map_err(std::io::Error::from)
            .and_then(|bytes| atomic_file::replace_private(&self.path, &bytes));
        if let Err(error) = written {
            log::warn!("[crew-picks] what a chat was given could not be saved: {error}");
        }
    }
}

#[cfg(test)]
#[path = "given_tests.rs"]
mod given_tests;
