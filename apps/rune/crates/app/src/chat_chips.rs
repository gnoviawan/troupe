//! What a sent message's chips read: the skill index of the chat's project
//! (`useSkillFileIndex`: `GET /skills-index`, lowercased name to `SKILL.md`, per project root,
//! read again when a chat is shown after 30 s or after a failed read) and the thread notes'
//! colours (`useNoteColor`).

use std::collections::HashMap;
use std::rc::Rc;

use serde::Deserialize;
use serde_json::Value;
use ui::chat::user_chips::ChipHooks;

use crate::State;
use crate::composer::Host;

/// `INDEX_TTL_MS`: a fresh index is reused; a staler one is read again the next time a chat
/// of its project is shown, so newly installed skills become clickable.
pub(crate) const INDEX_TTL_SECS: f64 = 30.0;

/// One project root's skill index, as `loadSkillFileIndex` caches it.
#[derive(Default)]
pub(crate) struct SkillIndex {
    /// The last good read, None before one lands or after a read failed.
    pub(crate) index: Option<Rc<HashMap<String, String>>>,
    /// When the last read went out, on the frame clock.
    pub(crate) fetched_at: f64,
    pub(crate) loading: bool,
}

impl SkillIndex {
    /// Reused as is: a read is out, or a good one landed under the TTL ago. A failed read is
    /// never fresh, so a later mount retries it.
    fn fresh(&self, now: f64) -> bool {
        self.loading || (self.index.is_some() && now - self.fetched_at < INDEX_TTL_SECS)
    }
}

/// One `SkillFileEntry`.
#[derive(Deserialize)]
struct SkillFileEntry {
    name: String,
    path: String,
}

/// `skillIndexKey`: case-insensitive, like the slash menu.
pub(crate) fn index_key(name: &str) -> String {
    name.trim().to_lowercase()
}

/// The entries as the index keeps them: the first path for each name wins.
pub(crate) fn index_of(value: Value) -> Result<HashMap<String, String>, serde_json::Error> {
    let entries: Vec<SkillFileEntry> = serde_json::from_value(value)?;
    let mut index = HashMap::new();
    for entry in entries {
        let key = index_key(&entry.name);
        if !key.is_empty() {
            index.entry(key).or_insert(entry.path);
        }
    }
    Ok(index)
}

/// The transcript's chip hooks for the chat `session`.
pub(crate) fn hooks(s: &State, session: Option<&str>) -> ChipHooks {
    let index = session.map(|id| s.skills_index_root(id)).and_then(|root| s.session.chat.skill_index.get(&root).and_then(|e| e.index.clone()));
    // Only this conversation's notes can be chipped here, so its map holds only their colours.
    let colors: HashMap<String, model::notes::NoteColor> = session
        .map(|id| s.notes_of(id).iter().map(|note| (note.id.clone(), note.color)).collect())
        .unwrap_or_default();
    let by_folder = session.is_some_and(|id| s.session.chat.acp.is_opencode(id));
    ChipHooks {
        skill_file: Rc::new(move |name: &str| {
            let index = index.as_ref()?;
            index.get(&index_key(name)).cloned().or_else(|| {
                let named = |path: &&String| model::composer::opencode::skill_id(path).as_deref() == Some(name);
                by_folder.then(|| index.values().filter(named).min().cloned()).flatten()
            })
        }),
        note_color: Rc::new(move |id: &str| colors.get(id).copied()),
    }
}

impl State {
    /// The root a chat's skill index reads (`getProjectRootPath(session.projectId)`); empty
    /// for the global roots only.
    pub(crate) fn skills_index_root(&self, session: &str) -> String {
        let host = Host::Chat(session.to_owned());
        let Some(project) = self.project_of(&host) else { return String::new() };
        self.session.projects.store.projects.iter().find(|p| p.id == project).and_then(|p| p.path.clone()).unwrap_or_default()
    }

    /// Each frame: reads the skill index of each drawn chat's project on first sight, and again
    /// when a chat is drawn anew (a mount) and its index is stale or failed. A chat that stays
    /// on screen does not poll.
    pub(crate) fn skill_index_tick(&mut self) {
        if self.session.host.is_none() {
            return;
        }
        let drawn = self.session.chat.drawn.borrow().clone();
        let before = std::mem::replace(&mut self.session.chat.skill_index_shown, drawn.iter().cloned().collect());
        let now = self.now;
        for session in drawn {
            let root = self.skills_index_root(&session);
            let read = match self.session.chat.skill_index.get(&root) {
                None => true,
                Some(entry) => !before.contains(&session) && !entry.fresh(now),
            };
            if read {
                self.read_skill_index(root, now);
            }
        }
    }

    fn read_skill_index(&mut self, root: String, now: f64) {
        let entry = self.session.chat.skill_index.entry(root.clone()).or_default();
        entry.loading = true;
        entry.fetched_at = now;
        let path = if root.is_empty() {
            "/skills-index".to_owned()
        } else {
            format!("/skills-index?projectRoot={}", ui::composer::encode_query(&root))
        };
        log::info!("[chat] indexing skill files");
        if let Some(host) = &mut self.session.host {
            host.fetch(path, crate::host::Fetch::SkillIndex(root));
        }
    }

    /// A new host drops the replies of the reads the old one had out: none is pending any
    /// more, and every drawn chat mounts again on the new host.
    pub(crate) fn skill_index_host_replaced(&mut self) {
        for entry in self.session.chat.skill_index.values_mut() {
            entry.loading = false;
            entry.index = None;
        }
        self.session.chat.skill_index_shown.clear();
    }

    /// The skill index for `root` is in; a failed read leaves every chip static, as React's
    /// empty index does, until a later mount reads it again.
    pub(crate) fn skill_index_read(&mut self, root: String, result: Result<Value, client::http::HttpError>) {
        let index = match result.map(index_of) {
            Ok(Ok(index)) => {
                log::info!("[chat] {} skill files indexed", index.len());
                Some(Rc::new(index))
            }
            Ok(Err(e)) => {
                log::warn!("[chat] unreadable skill file index: {e}");
                None
            }
            Err(e) => {
                log::warn!("[chat] indexing skill files failed: {e}");
                None
            }
        };
        let entry = self.session.chat.skill_index.entry(root).or_default();
        entry.index = index;
        entry.loading = false;
    }
}

#[cfg(test)]
#[path = "chat_chips_tests.rs"]
mod tests;
