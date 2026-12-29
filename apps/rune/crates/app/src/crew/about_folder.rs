//! What is in a member's own folder, for the Job and Memory tabs of About: read when a tab opens,
//! without the two files that are the job and the memory themselves.

use client::http::HttpError;
use serde_json::Value;

use super::about_state::AboutTab;
use super::local_time;
use crate::State;

/// The files Troupe keeps in every member's folder. About shows what they hold.
const OWN: [&str; 2] = ["ROLE.md", "MEMORY.md"];

/// Something a member keeps in their folder.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Entry {
    pub name: String,
    pub path: String,
    pub dir: bool,
    /// When it last changed, in milliseconds. Zero when the computer could not tell.
    pub changed: f64,
}

/// A member's folder as it was last read.
#[derive(Debug, Default)]
pub(crate) struct Folder {
    /// The folder the entries are of.
    path: Option<String>,
    asked: bool,
    /// None until it was read, and when it could not be: the page then says nothing of it.
    entries: Option<Vec<Entry>>,
}

impl Folder {
    /// The entries of `home`, newest first.
    pub(super) fn of(&self, home: &str) -> Option<&[Entry]> {
        self.entries.as_deref().filter(|_| self.path.as_deref() == Some(home))
    }

    /// Read it again when it is next on screen.
    pub(super) fn stale(&mut self) {
        self.asked = false;
    }
}

fn entries(listing: &Value) -> Option<Vec<Entry>> {
    let mut out: Vec<Entry> = listing
        .as_array()?
        .iter()
        .filter_map(|row| {
            Some(Entry {
                name: row.get("name")?.as_str()?.to_owned(),
                path: row.get("path")?.as_str()?.to_owned(),
                dir: row.get("type")?.as_str()? == "directory",
                changed: row.get("modifiedAt").and_then(Value::as_f64).unwrap_or(0.0),
            })
        })
        .filter(|entry| !entry.name.starts_with('.') && !OWN.contains(&entry.name.as_str()))
        .collect();
    out.sort_by(|a, b| b.changed.total_cmp(&a.changed).then_with(|| a.name.cmp(&b.name)));
    Some(out)
}

/// "changed today", or nothing when nobody knows.
pub(super) fn changed_words(changed: f64, now: f64) -> Option<String> {
    if changed <= 0.0 {
        return None;
    }
    let days = crate::ids::days(now);
    Some(if changed >= days.today {
        "changed today".to_owned()
    } else if changed >= days.yesterday {
        "changed yesterday".to_owned()
    } else {
        format!("changed {}", local_time::ended(changed as i64, now as i64))
    })
}

/// "3 files, 1 folder · changed today".
pub(super) fn summary(entries: &[Entry], now: f64) -> String {
    let of = |n: usize, one: &str| match n {
        0 => None,
        1 => Some(format!("1 {one}")),
        n => Some(format!("{n} {one}s")),
    };
    let dirs = entries.iter().filter(|entry| entry.dir).count();
    let counts: Vec<String> = of(entries.len() - dirs, "file").into_iter().chain(of(dirs, "folder")).collect();
    if counts.is_empty() {
        return "No files yet".to_owned();
    }
    let changed = entries.iter().map(|entry| entry.changed).fold(0.0, f64::max);
    [Some(counts.join(", ")), changed_words(changed, now)].into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

impl State {
    /// Reads the folder of the member on screen once each time a tab that shows it opens.
    pub(super) fn about_folder_tick(&mut self, id: &str) {
        if !matches!(self.crew_ui.about_tab, AboutTab::Job | AboutTab::Memory) {
            return;
        }
        let Some(member) = self.crew.members.iter().find(|m| m.id == id) else { return };
        let Some(home) = super::about::member_home_path(self, member) else { return };
        let folder = &mut self.crew_ui.folder;
        if folder.path.as_deref() != Some(home.as_str()) {
            *folder = Folder { path: Some(home.clone()), ..Folder::default() };
        }
        if folder.asked {
            return;
        }
        let Some(link) = &mut self.session.host else { return };
        folder.asked = true;
        log::info!("[crew.about] reading what is in a member's folder");
        link.fetch(
            format!("/fs/ls?path={}", ui::composer::encode_query(&home)),
            crate::host::Fetch::CrewFolder(home),
        );
    }

    /// An answer for a folder that is no longer on screen is dropped.
    pub(crate) fn crew_folder_read(&mut self, path: &str, result: Result<Value, HttpError>) {
        let folder = &mut self.crew_ui.folder;
        if folder.path.as_deref() != Some(path) {
            return;
        }
        match result {
            Ok(listing) => folder.entries = entries(&listing),
            Err(_) => {
                log::warn!("[crew.about] a member's folder could not be read");
                folder.entries = None;
            }
        }
    }

    /// A folder with `listing` in it, for a scene.
    pub(super) fn show_folder(&mut self, home: &str, listing: &Value) {
        self.crew_ui.folder = Folder { path: Some(home.to_owned()), asked: true, entries: entries(listing) };
    }
}

#[cfg(test)]
#[path = "about_folder_tests.rs"]
mod tests;
