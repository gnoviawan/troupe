//! Codex calls a skill `$name` and lists it so among its commands. The
//! clients know an agent's skills as `skill:name` commands, and frame the
//! skills they found on disk under `# Agent Skills`.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use super::super::text;

const COMMAND: &str = "skill:";
const HEADER: &str = "# Agent Skills\n\n";
const SEPARATOR: &str = "\n\n---\n\n";

/// The skills one session's Codex lists. `None` until it listed its commands.
#[derive(Default, Clone)]
pub(super) struct Skills(Option<Vec<String>>);

fn name_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '-' | '_' | ':' | '.')
}

impl Skills {
    /// List the skills of an `available_commands_update` as `skill:` commands.
    pub(super) fn advertise(update: &mut Value) -> Self {
        let mut skills = Vec::new();
        let commands = update
            .get_mut("availableCommands")
            .and_then(Value::as_array_mut);
        for command in commands.into_iter().flatten() {
            let Some(name) = text(command, "name")
                .and_then(|name| name.strip_prefix('$'))
                .filter(|name| !name.is_empty() && !name.contains(char::is_whitespace))
                .map(str::to_string)
            else {
                continue;
            };
            command["name"] = json!(format!("{COMMAND}{name}"));
            skills.push(name);
        }
        Self(Some(skills))
    }

    fn find(&self, name: &str) -> Option<&str> {
        let skills = self.0.as_ref()?;
        skills
            .iter()
            .find(|skill| *skill == name)
            .or_else(|| skills.iter().find(|s| s.eq_ignore_ascii_case(name)))
            .map(String::as_str)
    }

    /// Send the skills of a prompt as Codex's own mentions.
    pub(super) fn send(&self, params: &mut Value, home: Option<&Path>) {
        let blocks = params.get_mut("prompt").and_then(Value::as_array_mut);
        for block in blocks.into_iter().flatten() {
            if text(block, "type") != Some("text") {
                continue;
            }
            let Some(words) = block["text"].as_str() else {
                continue;
            };
            let framed = self.unframe(words, home);
            let body = framed.as_deref().unwrap_or(words);
            if let Some(sent) = self.commands(body).or(framed) {
                block["text"] = json!(sent);
            }
        }
    }

    /// `/skill:name` as `$name`.
    fn commands(&self, words: &str) -> Option<String> {
        let mut out = String::new();
        let mut done = 0;
        for (at, _) in words.match_indices('/') {
            let rest = &words[at + 1..];
            let marked = rest
                .get(..COMMAND.len())
                .is_some_and(|head| head.eq_ignore_ascii_case(COMMAND));
            let starts = words[..at]
                .chars()
                .next_back()
                .is_none_or(|c| c.is_whitespace() || matches!(c, '(' | '[' | '"' | '\''));
            if !marked || !starts {
                continue;
            }
            let rest = &rest[COMMAND.len()..];
            let end = rest.find(|c| !name_char(c)).unwrap_or(rest.len());
            let run = &rest[..end];
            let bare = run.trim_end_matches(['.', ':']);
            let (taken, skill) = match (self.find(run), self.find(bare)) {
                (Some(skill), _) => (run, skill),
                (None, Some(skill)) => (bare, skill),
                // A command picked before this session listed its own.
                _ if self.0.is_none() && !bare.is_empty() => (bare, bare),
                _ => continue,
            };
            out.push_str(&words[done..at]);
            out.push('$');
            out.push_str(skill);
            done = at + 1 + COMMAND.len() + taken.len();
        }
        (done > 0).then(|| out + &words[done..])
    }

    /// The framed skills Codex knows as mentions. The others stay framed.
    fn unframe(&self, words: &str, home: Option<&Path>) -> Option<String> {
        let (lead, body) = match words.strip_prefix('/').and_then(|w| w.split_once(' ')) {
            Some((command, rest))
                if rest.starts_with(HEADER) && !command.contains(char::is_whitespace) =>
            {
                words.split_at(command.len() + 2)
            }
            _ => ("", words),
        };
        let body = body.strip_prefix(HEADER)?;
        let (header, said) = body.split_once(SEPARATOR).unwrap_or((body, ""));
        let mut said = said.trim().to_string();
        let mut kept = Vec::new();
        let mut first = Vec::new();
        let mut count = 0;
        for line in header.split('\n') {
            let (name, path) = line.split_once(": ")?;
            if name.is_empty() || path.is_empty() || !name.chars().all(name_char) {
                return None;
            }
            let Some(skill) = self.find(name).filter(|_| reads(Path::new(path), home)) else {
                kept.push(line);
                continue;
            };
            count += 1;
            let marker = format!("({name})");
            if said.contains(&marker) {
                said = inline(&said, &marker, skill);
            } else {
                first.push(format!("${skill}"));
            }
        }
        if count == 0 {
            return None;
        }
        log::info!("[acp-vendor] codex loads {count} skill(s) natively");
        if !said.is_empty() {
            first.push(said);
        }
        let said = first.join(" ");
        Some(if kept.is_empty() {
            format!("{lead}{said}")
        } else {
            format!("{lead}{HEADER}{}{SEPARATOR}{said}", kept.join("\n"))
        })
    }
}

/// `said` with each `marker` as the mention of `skill`, set apart from the
/// letters around it.
fn inline(said: &str, marker: &str, skill: &str) -> String {
    let mut out = String::new();
    let mut parts = said.split(marker).peekable();
    out.push_str(parts.next().unwrap_or_default());
    for part in parts {
        if out.ends_with(|c: char| c.is_alphanumeric()) {
            out.push(' ');
        }
        out.push('$');
        out.push_str(skill);
        if part.starts_with(|c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | ':')) {
            out.push(' ');
        }
        out.push_str(part);
    }
    out
}

fn in_skill_folder(path: &Path, home: Option<&Path>) -> bool {
    let plain = path.to_string_lossy().replace('\\', "/");
    plain.contains("/.agents/skills/")
        || plain.contains("/.codex/skills/")
        || home.is_some_and(|home| path.starts_with(home.join("skills")))
}

/// Whether Codex reads the skill file at `path`. It names no file, so a skill
/// of the same name from another agent's folder does not count.
fn reads(path: &Path, home: Option<&Path>) -> bool {
    if in_skill_folder(path, home) {
        return true;
    }
    let Ok(real) = std::fs::canonicalize(path) else {
        return false;
    };
    let home: Option<PathBuf> = home.and_then(|home| std::fs::canonicalize(home).ok());
    in_skill_folder(&real, home.as_deref())
}

#[cfg(test)]
#[path = "codex_skills_tests.rs"]
mod tests;
