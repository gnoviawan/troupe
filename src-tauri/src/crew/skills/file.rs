//! The copy of each skill that a person can read: `skills/<slug>/SKILL.md` in
//! the home of the member, in the open format for skills. The record counts and
//! not the file, because a member can write in its own home: a mail could talk
//! it into changing a file, and then a skill would change with nobody told.
//!
//! The host writes a file only over what it wrote itself ([`Skill::file_hash`]),
//! so nobody's words are lost. Folders and files that are links are refused, as
//! everywhere in a home.

use std::io;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use troupe_protocol::ws::{CrewNoteBy, CrewSkillFields, CrewSkillText};

use super::book::{checked, written, Book, Skill, MAX_SKILLS};
use crate::acp::atomic_file;
use crate::crew::home::{contained, read_start, CrewHomes};
use crate::crew::model::{validate_slug, MemberId, MAX_ID_CHARS};
use crate::crew::remembered::plain;
use crate::skills::parse_skill_md;

pub(super) const SKILLS_DIR: &str = "skills";
const FILE_NAME: &str = "SKILL.md";
/// More than the host ever writes, so a file that is longer is not ours.
const MAX_FILE_BYTES: usize = 64 * 1024;
const USE_WHEN: &str = "Use when: ";
const STEPS: &str = "Steps";
const LOOK_OUT: &str = "Look out for";

/// What stands where the file of a skill belongs.
pub(super) enum OnDisk {
    Missing,
    Holds(Vec<u8>),
    /// A folder or a link, or something that cannot be read.
    Odd(io::Error),
}

fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn render(slug: &str, text: &CrewSkillText) -> String {
    let CrewSkillText { name, when, .. } = text;
    // Between single quotes only a single quote means something in YAML.
    let description = format!("{name}. {USE_WHEN}{when}").replace('\'', "\u{2019}");
    let mut out = format!(
        "---\nname: {slug}\ndescription: '{description}'\n---\n\n# {name}\n\n{USE_WHEN}{when}\n\n## {STEPS}\n\n"
    );
    for (at, step) in text.steps.iter().enumerate() {
        out.push_str(&format!("{}. {}\n", at + 1, step.text));
    }
    if !text.look_out.is_empty() {
        out.push_str(&format!("\n## {LOOK_OUT}\n\n"));
        for line in &text.look_out {
            out.push_str(&format!("- {}\n", line.text));
        }
    }
    out
}

/// The skill in a file that somebody may have changed by hand. `None` when it
/// holds something that a skill has no place for: nothing is dropped unseen.
fn parse(content: &str) -> Option<CrewSkillFields> {
    let (front, body) = parse_skill_md(content).ok()?;
    let mut name = front.get("name").cloned().unwrap_or_default();
    let mut when = front.get("description").cloned().unwrap_or_default();
    let mut lists: [Vec<String>; 2] = [Vec::new(), Vec::new()];
    let mut list = None;
    for line in body.lines().map(str::trim).filter(|line| !line.is_empty()) {
        if let Some(title) = line.strip_prefix("## ") {
            list = match title.trim() {
                STEPS => Some(0),
                LOOK_OUT => Some(1),
                _ => return None,
            };
        } else if let Some(title) = line.strip_prefix("# ") {
            name = title.trim().to_string();
        } else if let Some(list) = list {
            let items = &mut lists[list];
            if let Some(text) = item(line) {
                items.push(text.to_string());
            } else if let Some(last) = items.last_mut() {
                // An editor broke the line.
                last.push(' ');
                last.push_str(line);
            } else {
                items.push(line.to_string());
            }
        } else {
            when = line.strip_prefix(USE_WHEN)?.trim().to_string();
        }
    }
    let [steps, look_out] = lists;
    Some(CrewSkillFields {
        name,
        when,
        steps,
        look_out,
    })
}

/// The text of a list item: `1. text`, `- text` or `* text`.
fn item(line: &str) -> Option<&str> {
    let bullet = line.strip_prefix("- ").or_else(|| line.strip_prefix("* "));
    bullet.or_else(|| {
        let (number, text) = line.split_once(". ")?;
        let is_number = !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit());
        is_number.then_some(text)
    })
}

/// The skill in what a file holds.
pub(super) fn read(bytes: &[u8]) -> Option<CrewSkillFields> {
    if bytes.len() > MAX_FILE_BYTES {
        return None;
    }
    let content = std::str::from_utf8(bytes).ok()?;
    parse(content)
}

/// A folder name for a skill called `name`. The open format allows only these
/// letters.
fn slug_of(name: &str) -> String {
    let mut slug = String::new();
    // Room for the number of a second one.
    for c in name.to_lowercase().chars().take(MAX_ID_CHARS - 4) {
        if c.is_ascii_alphanumeric() {
            slug.push(c);
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = slug.trim_end_matches('-');
    if slug.is_empty() {
        "skill".to_string()
    } else {
        slug.to_string()
    }
}

/// The folder at `path` below the real folder `parent`; `None` when there is
/// none.
fn folder(path: &Path, parent: &Path) -> io::Result<Option<PathBuf>> {
    match contained(path, parent) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        found => found.map(Some),
    }
}

impl CrewHomes {
    fn skill_folder(&self, id: &MemberId, slug: &str) -> io::Result<Option<PathBuf>> {
        let home = self.removable_home(id)?;
        match folder(&home.join(SKILLS_DIR), &home)? {
            Some(skills) => folder(&skills.join(slug), &skills),
            None => Ok(None),
        }
    }

    pub(super) fn skill_on_disk(&self, id: &MemberId, slug: &str) -> OnDisk {
        let read = self.skill_folder(id, slug).and_then(|folder| match folder {
            Some(folder) => read_start(&folder.join(FILE_NAME), MAX_FILE_BYTES + 1).map(Some),
            None => Ok(None),
        });
        match read {
            Ok(Some(bytes)) => OnDisk::Holds(bytes),
            Ok(None) => OnDisk::Missing,
            Err(error) if error.kind() == io::ErrorKind::NotFound => OnDisk::Missing,
            Err(error) => OnDisk::Odd(error),
        }
    }

    /// What the changed file says, to show it.
    pub(super) fn skill_file_text(&self, id: &MemberId, slug: &str) -> Option<String> {
        match self.skill_on_disk(id, slug) {
            OnDisk::Holds(bytes) if bytes.len() <= MAX_FILE_BYTES => String::from_utf8(bytes).ok(),
            _ => None,
        }
    }

    fn write_skill(&self, id: &MemberId, slug: &str, text: &str) -> io::Result<()> {
        let home = self.removable_home(id)?;
        let skills = made(&home.join(SKILLS_DIR), &home)?;
        let folder = made(&skills.join(slug), &skills)?;
        atomic_file::replace(&folder.join(FILE_NAME), text.as_bytes())
    }

    /// Removes the file of a skill, and its folder when nothing else is in it.
    pub(super) fn remove_skill_file(&self, id: &MemberId, slug: &str) -> io::Result<()> {
        let Some(folder) = self.skill_folder(id, slug)? else {
            return Ok(());
        };
        std::fs::remove_file(folder.join(FILE_NAME))?;
        // It stays when it is not empty.
        let _ = std::fs::remove_dir(folder);
        Ok(())
    }

    /// Finds a folder for each skill that has none yet. One that is there on the
    /// disk is somebody else's.
    pub(super) fn place_skills(&self, id: &MemberId, book: &mut Book) {
        for at in 0..book.skills.len() {
            if !book.skills[at].slug.is_empty() {
                continue;
            }
            let wanted = slug_of(&book.skills[at].text.name);
            let is_taken = |slug: &str| {
                let is_there = match self.skill_folder(id, slug) {
                    Ok(folder) => folder.is_some(),
                    Err(error) => error.kind() != io::ErrorKind::NotFound,
                };
                is_there || book.skills.iter().any(|skill| skill.slug == slug)
            };
            let numbered = (2..).map(|number| format!("{wanted}-{number}"));
            let slug = std::iter::once(wanted.clone())
                .chain(numbered.take(MAX_SKILLS * 2))
                .find(|slug| !is_taken(slug));
            let skill = &mut book.skills[at];
            let slug = slug.unwrap_or_else(|| format!("skill-{}", &skill.id[..8]));
            // The record is saved first, so it says what will be written.
            skill.file_hash = Some(hash(render(&slug, &skill.text).as_bytes()));
            skill.slug = slug;
        }
    }

    /// Makes the files say what `book` says, but leaves alone what somebody else
    /// wrote: that is only marked. `before` is the record until now.
    pub(super) fn settle_skills(&self, id: &MemberId, before: &Book, book: &mut Book) {
        for gone in &before.skills {
            if book.skill(&gone.id).is_ok() {
                continue;
            }
            let OnDisk::Holds(bytes) = self.skill_on_disk(id, &gone.slug) else {
                continue;
            };
            if gone.file_hash.as_deref() != Some(hash(&bytes).as_str()) {
                log::info!("[crew] a skill file of {id} stays: it is not as we wrote it");
            } else if let Err(error) = self.remove_skill_file(id, &gone.slug) {
                log::warn!("[crew] a skill file of {id} stays: {error}");
            }
        }
        for skill in &mut book.skills {
            self.settle(id, skill);
        }
    }

    fn settle(&self, id: &MemberId, skill: &mut Skill) {
        let ours = render(&skill.slug, &skill.text);
        let wanted = hash(ours.as_bytes());
        let is_written = match self.skill_on_disk(id, &skill.slug) {
            OnDisk::Missing => false,
            OnDisk::Holds(bytes) => {
                let found = hash(&bytes);
                let is_ours = |was: &String| found == wanted || found == *was;
                if !skill.file_hash.as_ref().is_some_and(is_ours) {
                    skill.file_changed = true;
                    return;
                }
                found == wanted
            }
            OnDisk::Odd(error) => {
                log::warn!("[crew] a skill file of {id} cannot be read: {error}");
                skill.file_changed = true;
                return;
            }
        };
        skill.file_changed = false;
        if !is_written {
            if let Err(error) = self.write_skill(id, &skill.slug, &ours) {
                // The next look writes it.
                log::warn!("[crew] a skill file of {id} was not written: {error}");
                return;
            }
        }
        skill.file_hash = Some(wanted);
    }

    /// The skills that the files of a member hold, for a member whose record is
    /// lost. They are off and marked as changed until somebody looks at them.
    pub(super) fn skills_from_files(&self, id: &MemberId, hire: u64, now: u64) -> Book {
        let mut book = Book::new(hire);
        for slug in self.skill_slugs(id).unwrap_or_default() {
            let OnDisk::Holds(bytes) = self.skill_on_disk(id, &slug) else {
                continue;
            };
            let fields = read(&bytes);
            let Some(Ok(text)) = fields.map(|fields| checked(written(fields, None))) else {
                log::warn!("[crew] a skill file of {id} holds no skill that can be used");
                continue;
            };
            if book.skills.len() < MAX_SKILLS && book.named(&text.name, None).is_none() {
                let mut skill = Skill::new(text, plain(CrewNoteBy::Unclear, now), None);
                skill.on = false;
                skill.slug = slug;
                book.skills.push(skill);
            }
        }
        book
    }

    fn skill_slugs(&self, id: &MemberId) -> io::Result<Vec<String>> {
        let home = self.removable_home(id)?;
        let Some(skills) = folder(&home.join(SKILLS_DIR), &home)? else {
            return Ok(Vec::new());
        };
        let mut slugs = Vec::new();
        for entry in std::fs::read_dir(skills)? {
            let name = entry?.file_name().into_string();
            slugs.extend(
                name.ok()
                    .filter(|name| validate_slug("skill", name).is_ok()),
            );
        }
        slugs.sort();
        Ok(slugs)
    }

    /// The person looked at the changed file and it may be written over.
    /// Something there that is no file goes at once.
    pub(super) fn give_up_file(&self, id: &MemberId, skill: &mut Skill) -> io::Result<()> {
        match self.skill_on_disk(id, &skill.slug) {
            OnDisk::Missing => Ok(()),
            OnDisk::Holds(bytes) => {
                skill.file_hash = Some(hash(&bytes));
                Ok(())
            }
            OnDisk::Odd(_) => self.remove_skill_file(id, &skill.slug),
        }
    }
}

/// The folder at `path`, made when it is missing.
fn made(path: &Path, parent: &Path) -> io::Result<PathBuf> {
    match std::fs::create_dir(path) {
        Err(error) if error.kind() != io::ErrorKind::AlreadyExists => Err(error),
        _ => contained(path, parent),
    }
}
