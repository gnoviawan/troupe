//! OpenCode's commands and skills in the composer. OpenCode lists its commands, then
//! `compact`, then its skills. The host sends a skill OpenCode knows as `/<skill-id>`
//! (`acp::vendor::opencode` of the host).

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::doc::{Doc, Part, Pill, is_js_space};

/// The path a skill only OpenCode knows is framed with.
pub const NATIVE: &str = "opencode-skill:";
/// Folders OpenCode reads skills from.
const FOLDERS: [&str; 5] = ["/.agents/skills/", "/.claude/skills/", "/.opencode/skills/", "/.opencode/skill/", "/opencode/skills/"];

/// The app setting that makes Enter steer into a running turn. Absent means off.
pub const ENTER_STEERS: &str = "enterSteers";

fn name(command: &Value) -> &str {
    command.get("name").and_then(Value::as_str).unwrap_or_default()
}

/// The commands (with `compact`) and the skills of OpenCode's list.
#[must_use]
pub fn split(list: &[Value]) -> (&[Value], &[Value]) {
    match list.iter().position(|c| name(c) == "compact") {
        Some(at) => list.split_at(at + 1),
        None => (list, &[]),
    }
}

/// The id OpenCode gives the skill in `path`: its folder's name.
#[must_use]
pub fn skill_id(path: &str) -> Option<String> {
    if let Some(id) = path.strip_prefix(NATIVE) {
        return Some(id.to_owned()).filter(|id| !id.is_empty());
    }
    let path = path.replace('\\', "/");
    if !FOLDERS.iter().any(|folder| path.contains(folder)) {
        return None;
    }
    let mut parts = path.rsplit('/');
    let file = parts.next()?;
    let id = if file == "SKILL.md" { parts.next()? } else { file.strip_suffix(".md")? };
    Some(id.to_owned()).filter(|id| !id.is_empty())
}

/// Whether a skill of this name reads back from the skills framing.
fn framable(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

/// One skill the composer offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offered {
    pub name: String,
    pub description: String,
    pub path: String,
    /// The index in the installed skills, when it is one of them.
    pub installed: Option<usize>,
}

/// What the composer's menus list for OpenCode.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Menus {
    pub commands: Vec<Value>,
    pub skills: Vec<Offered>,
}

/// Join the installed skills (name, description, path) with OpenCode's list. An installed
/// skill OpenCode knows by its folder id shows once. One whose name is that of a real command
/// gives way to the command.
#[must_use]
pub fn menus(list: &[Value], installed: &[(String, String, String)]) -> Menus {
    let (commands, skills) = split(list);
    let known = |id: &str| skills.iter().any(|s| name(s) == id);
    let mut out = Menus { commands: commands.to_vec(), skills: Vec::new() };
    let mut taken: Vec<String> = Vec::new();
    for (at, (skill, description, path)) in installed.iter().enumerate() {
        let id = skill_id(path).filter(|id| known(id));
        let clashes = commands.iter().any(|c| name(c).eq_ignore_ascii_case(skill));
        if clashes && id.is_none() {
            continue;
        }
        taken.extend(id);
        out.skills.push(Offered { name: skill.clone(), description: description.clone(), path: path.clone(), installed: Some(at) });
    }
    for skill in skills {
        let id = name(skill);
        if taken.iter().any(|t| t == id) {
            continue;
        }
        if !framable(id) || out.skills.iter().any(|s| s.name.eq_ignore_ascii_case(id)) {
            out.commands.push(skill.clone());
            continue;
        }
        let description = skill.get("description").and_then(Value::as_str).unwrap_or_default().to_owned();
        out.skills.push(Offered { name: id.to_owned(), description, path: format!("{NATIVE}{id}"), installed: None });
    }
    out
}

/// Whether sending `text` runs a command, which needs a turn of its own.
#[must_use]
pub fn runs_command(list: &[Value], text: &str) -> bool {
    let mut text = text.trim();
    if let Some(body) = text.strip_prefix("# Agent Skills\n\n") {
        text = body.split_once("\n\n---\n\n").map_or("", |(_, rest)| rest.trim());
    }
    let Some(rest) = text.strip_prefix('/') else { return false };
    let word = rest.split(char::is_whitespace).next().unwrap_or_default();
    word == "compact" || (!word.is_empty() && split(list).0.iter().any(|c| name(c) == word))
}

/// Move the command pill of `doc` to its start, the only place OpenCode runs one. Whether
/// it moved.
pub fn command_first(doc: &mut Doc) -> bool {
    let Some(at) = doc.parts.iter().position(|p| matches!(p, Part::Pill(Pill::Command { .. }))) else { return false };
    if doc.parts[..at].iter().all(|p| matches!(p, Part::Text(t) if t.chars().all(is_js_space))) {
        return false;
    }
    let mut after = doc.parts.split_off(at);
    let command = after.remove(0);
    let mut rest = std::mem::take(&mut doc.parts);
    let mut gap = String::new();
    if let Some(Part::Text(t)) = rest.last_mut() {
        let kept = t.trim_end_matches(is_js_space).len();
        gap = t.split_off(kept);
    }
    if let Some(Part::Text(t)) = after.first_mut() {
        let kept = t.len() - t.trim_start_matches(is_js_space).len();
        gap.push_str(&t[..kept]);
        t.drain(..kept);
    }
    rest.retain(|p| !matches!(p, Part::Text(t) if t.is_empty()));
    after.retain(|p| !matches!(p, Part::Text(t) if t.is_empty()));
    doc.parts.push(command);
    let joint = if gap.contains('\n') { "\n" } else { " " };
    let joint = (!rest.is_empty() && !after.is_empty()).then(|| Part::Text(joint.into()));
    for part in [Part::Text(" ".into())].into_iter().chain(rest).chain(joint).chain(after) {
        match (doc.parts.last_mut(), part) {
            (Some(Part::Text(last)), Part::Text(more)) => last.push_str(&more),
            (_, part) => doc.parts.push(part),
        }
    }
    true
}

/// The command lists OpenCode gave last, per agent config and folder, newest last.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Cache {
    #[serde(default)]
    lists: Vec<Cached>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Cached {
    config: String,
    cwd: String,
    commands: Vec<(String, String)>,
}

const MAX_LISTS: usize = 12;
const MAX_COMMANDS: usize = 200;
const MAX_DESCRIPTION: usize = 160;

impl Cache {
    #[must_use]
    pub fn parse(stored: Option<&str>) -> Self {
        stored.and_then(|s| serde_json::from_str(s).ok()).unwrap_or_default()
    }

    #[must_use]
    pub fn stored(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// Keep `list`. Whether anything changed.
    pub fn keep(&mut self, config: &str, cwd: &str, list: &[Value]) -> bool {
        let commands: Vec<(String, String)> = list
            .iter()
            .filter(|c| !name(c).is_empty())
            .take(MAX_COMMANDS)
            .map(|c| {
                let about = c.get("description").and_then(Value::as_str).unwrap_or_default();
                (name(c).to_owned(), about.chars().take(MAX_DESCRIPTION).collect())
            })
            .collect();
        // A cut list must keep `compact`, which parts commands from skills.
        if !commands.iter().any(|(n, _)| n == "compact") {
            return false;
        }
        let entry = Cached { config: config.to_owned(), cwd: cwd.to_owned(), commands };
        if self.lists.last() == Some(&entry) {
            return false;
        }
        let same = self.lists.contains(&entry);
        self.lists.retain(|l| !(l.config == config && l.cwd == cwd));
        self.lists.push(entry);
        let over = self.lists.len().saturating_sub(MAX_LISTS);
        self.lists.drain(..over);
        !same
    }

    /// The list for `config` in `cwd`, else its newest one in another folder.
    #[must_use]
    pub fn get(&self, config: &str, cwd: &str) -> Option<Vec<Value>> {
        let mine = || self.lists.iter().rev().filter(|l| l.config == config);
        let found = mine().find(|l| l.cwd == cwd).or_else(|| mine().next())?;
        Some(found.commands.iter().map(|(n, d)| json!({ "name": n, "description": d })).collect())
    }
}

#[cfg(test)]
#[path = "opencode_tests.rs"]
mod tests;
