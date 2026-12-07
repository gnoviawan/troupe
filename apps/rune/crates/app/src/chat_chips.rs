//! What a sent message's chips read: the skill index of the chat's project
//! (`SkillFilesProvider`: `GET /skills-index`, lowercased name to `SKILL.md`, read once per
//! project root) and the thread notes' colours (`useNoteColor`).

use std::collections::HashMap;
use std::rc::Rc;

use serde::Deserialize;
use serde_json::Value;
use ui::chat::user_chips::ChipHooks;

use crate::State;
use crate::composer::Host;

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
    let index = session.map(|id| s.skills_index_root(id)).and_then(|root| s.chat.skill_index.get(&root).cloned().flatten());
    let colors: HashMap<String, model::notes::NoteColor> =
        s.chat.notes.by_chat.values().flatten().map(|note| (note.id.clone(), note.color)).collect();
    ChipHooks {
        skill_file: Rc::new(move |name: &str| index.as_ref().and_then(|index| index.get(&index_key(name)).cloned())),
        note_color: Rc::new(move |id: &str| colors.get(id).copied()),
    }
}

impl State {
    /// The root a chat's skill index reads (`getProjectRootPath(session.projectId)`); empty
    /// for the global roots only.
    pub(crate) fn skills_index_root(&self, session: &str) -> String {
        let host = Host::Chat(session.to_owned());
        let Some(project) = self.project_of(&host) else { return String::new() };
        self.projects.store.projects.iter().find(|p| p.id == project).and_then(|p| p.path.clone()).unwrap_or_default()
    }

    /// Each frame: reads the skill index of the shown chat's project once.
    pub(crate) fn skill_index_tick(&mut self) {
        let Some(session) = crate::view::active_chat_session(self) else { return };
        let root = self.skills_index_root(&session);
        if self.chat.skill_index.contains_key(&root) || self.host.is_none() {
            return;
        }
        self.chat.skill_index.insert(root.clone(), None);
        let path = if root.is_empty() {
            "/skills-index".to_owned()
        } else {
            format!("/skills-index?projectRoot={}", ui::composer::encode_query(&root))
        };
        log::info!("[chat] indexing skill files");
        if let Some(host) = &mut self.host {
            host.fetch(path, crate::host::Fetch::SkillIndex(root));
        }
    }

    /// The skill index for `root` is in; a failed read leaves every chip static, as React's
    /// empty index does.
    pub(crate) fn skill_index_read(&mut self, root: String, result: Result<Value, client::http::HttpError>) {
        match result.map(index_of) {
            Ok(Ok(index)) => {
                log::info!("[chat] {} skill files indexed", index.len());
                self.chat.skill_index.insert(root, Some(Rc::new(index)));
            }
            Ok(Err(e)) => log::warn!("[chat] unreadable skill file index: {e}"),
            Err(e) => log::warn!("[chat] indexing skill files failed: {e}"),
        }
    }
}

#[cfg(test)]
#[path = "chat_chips_tests.rs"]
mod tests;
