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
use troupe_protocol::ws::{CrewNoteBy, CrewNoteFrom, CrewPlace, CrewSkillFields, CrewSkillText};

use super::book::{checked, written, Book, Skill, MAX_SKILLS};
use crate::acp::atomic_file;
use crate::crew::home::{contained, read_start, CrewHomes};
use crate::crew::model::{validate_slug, MemberId, MAX_ID_CHARS};
use crate::crew::remembered::plain;
use crate::path_validation::is_windows_device_name;
use crate::skills::parse_skill_md;

pub(super) const SKILLS_DIR: &str = "skills";
const FILE_NAME: &str = "SKILL.md";
/// More than the host ever writes, so a file that is longer is not ours.
const MAX_FILE_BYTES: usize = 64 * 1024;
const USE_WHEN: &str = "Use when: ";
const STEPS: &str = "Steps";
const LOOK_OUT: &str = "Look out for";
/// Says of a skill that a group keeps to itself which group that is, for when
/// the record is lost.
const ONLY_IN: &str = "troupe-only-in";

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

fn render(slug: &str, skill: &Skill) -> String {
    let text = &skill.text;
    let CrewSkillText { name, when, .. } = text;
    // Between single quotes only a single quote means something in YAML.
    let description = format!("{name}. {USE_WHEN}{when}").replace('\'', "\u{2019}");
    let only_in = skill.only_in.as_ref().map_or_else(String::new, |group| {
        format!("metadata:\n  {ONLY_IN}: {group}\n")
    });
    let mut out = format!(
        "---\nname: {slug}\ndescription: '{description}'\n{only_in}---\n\n# {name}\n\n{USE_WHEN}{when}\n\n## {STEPS}\n\n"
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
    let (_, body) = parse_skill_md(content).ok()?;
    let (mut name, mut when) = (String::new(), String::new());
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

impl OnDisk {
    /// Which bytes it holds, if it is a file.
    pub(super) fn hash(&self) -> Option<String> {
        match self {
            Self::Holds(bytes) => Some(hash(bytes)),
            Self::Missing | Self::Odd(_) => None,
        }
    }

    /// What the file says, to show it.
    pub(super) fn text(self) -> Option<String> {
        match self {
            Self::Holds(bytes) if bytes.len() <= MAX_FILE_BYTES => String::from_utf8(bytes).ok(),
            _ => None,
        }
    }
}

/// The skill in what a file holds.
pub(super) fn read(bytes: &[u8]) -> Option<CrewSkillFields> {
    if bytes.len() > MAX_FILE_BYTES {
        return None;
    }
    let content = std::str::from_utf8(bytes).ok()?;
    parse(content)
}

/// The group that the skill in what a file holds was kept to.
fn kept_to(bytes: &[u8]) -> Option<CrewPlace> {
    let content = std::str::from_utf8(bytes).ok()?;
    let (mut said, _) = parse_skill_md(content).ok()?;
    let id = said.remove(ONLY_IN)?;
    let is_group = validate_slug("group", &id).is_ok();
    is_group.then_some(CrewPlace::Group { id })
}

/// A folder name for a skill called `name`. The open format allows only these
/// letters.
fn slug_of(name: &str) -> String {
    let mut slug = String::new();
    // Room for a dash and the start of an id.
    for c in name.to_lowercase().chars().take(MAX_ID_CHARS - 9) {
        if c.is_ascii_alphanumeric() {
            slug.push(c);
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    match slug.trim_end_matches('-') {
        "" => "skill".to_string(),
        // Windows has no folder with such a name.
        slug if is_windows_device_name(slug) => format!("{slug}-skill"),
        slug => slug.to_string(),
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

    fn write_skill(&self, id: &MemberId, slug: &str, text: &str) -> io::Result<()> {
        let home = self.removable_home(id)?;
        let skills = made(&home.join(SKILLS_DIR), &home)?;
        let folder = made(&skills.join(slug), &skills)?;
        atomic_file::replace(&folder.join(FILE_NAME), text.as_bytes())
    }

    /// Removes the file of a skill, and its folder when nothing else is in it.
    fn remove_skill_file(&self, id: &MemberId, slug: &str) -> io::Result<()> {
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
            let is_taken = is_taken(&wanted);
            let skill = &mut book.skills[at];
            let slug = if is_taken {
                format!("{wanted}-{}", &skill.id[..8])
            } else {
                wanted
            };
            // The record is saved first, so it says what will be written.
            skill.file_hash = Some(hash(render(&slug, skill).as_bytes()));
            skill.slug = slug;
        }
    }

    /// Makes the files say what `book` says, but leaves alone what somebody else
    /// wrote: that is only marked. A deleted skill keeps the name of its folder
    /// until its file is gone or is somebody else's, so a host that stopped
    /// before that goes on with it.
    pub(super) fn settle_skills(&self, id: &MemberId, book: &mut Book) {
        let words = book.changes.iter_mut().flat_map(|change| &mut change.words);
        for gone in words.flat_map(|words| &mut words.aside) {
            let has_folder = |skill: &Skill| skill.slug == gone.slug;
            if gone.slug.is_empty()
                || book.skills.iter().any(has_folder)
                || self.clear_away(id, gone)
            {
                gone.slug.clear();
            }
        }
        for skill in &mut book.skills {
            self.settle(id, skill);
        }
    }

    /// Removes the file of a deleted skill if the host wrote it. Answers whether
    /// there is nothing left to do.
    fn clear_away(&self, id: &MemberId, gone: &Skill) -> bool {
        let OnDisk::Holds(bytes) = self.skill_on_disk(id, &gone.slug) else {
            return true;
        };
        let found = hash(&bytes);
        // The host may have stopped before it saved what it wrote last.
        let last = hash(render(&gone.slug, gone).as_bytes());
        if !gone
            .file_hash
            .as_ref()
            .is_some_and(|was| found == *was || found == last)
        {
            log::info!("[crew] a skill file of {id} stays: it is not as we wrote it");
            return true;
        }
        let removed = self.remove_skill_file(id, &gone.slug);
        // Only the kind: the path has the name of the skill.
        if let Err(error) = &removed {
            log::warn!("[crew] a skill file of {id} stays: {}", error.kind());
        }
        removed.is_ok()
    }

    fn settle(&self, id: &MemberId, skill: &mut Skill) {
        let ours = render(&skill.slug, skill);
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
                log::warn!(
                    "[crew] a skill file of {id} cannot be read: {}",
                    error.kind()
                );
                skill.file_changed = true;
                return;
            }
        };
        skill.file_changed = false;
        if !is_written {
            if let Err(error) = self.write_skill(id, &skill.slug, &ours) {
                // The next look writes it.
                log::warn!(
                    "[crew] a skill file of {id} was not written: {}",
                    error.kind()
                );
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
                let from = CrewNoteFrom {
                    place: kept_to(&bytes),
                    ..plain(CrewNoteBy::Unclear, now)
                };
                let mut skill = Skill::new(text, from, None);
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
}

/// The folder at `path`, made when it is missing.
fn made(path: &Path, parent: &Path) -> io::Result<PathBuf> {
    match std::fs::create_dir(path) {
        Err(error) if error.kind() != io::ErrorKind::AlreadyExists => Err(error),
        _ => contained(path, parent),
    }
}
