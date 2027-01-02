//! The instructions of a teammate's home whose Claude settings are left out.
//!
//! Claude Code loads the settings of a folder together with its `CLAUDE.md` and
//! its skills, or none of them. A home whose settings could run a command
//! therefore opens without all three. What the teammate knows from there must
//! not be lost by that, so the session is told where it stands.

use std::path::Path;

use serde_json::{json, Value};

/// What Claude Code reads from a folder as instructions.
const INSTRUCTIONS: [&str; 4] = [
    "CLAUDE.md",
    ".claude/CLAUDE.md",
    "CLAUDE.local.md",
    "AGENTS.md",
];
/// More skills than these are not named one by one.
const MOST_SKILLS: usize = 40;
const LONGEST_NAME: usize = 64;

/// The skills of `home`. A name with anything but letters, digits and `._-` in
/// it could be a text of its own for the agent, so such a skill is not named.
fn skills(home: &Path) -> Vec<String> {
    let Ok(found) = std::fs::read_dir(home.join(".claude/skills")) else {
        return Vec::new();
    };
    let is_plain = |name: &String| {
        name.len() <= LONGEST_NAME
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    };
    let mut names: Vec<String> = found
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(is_plain)
        .map(|name| format!(".claude/skills/{name}/SKILL.md"))
        .filter(|file| home.join(file).is_file())
        .collect();
    names.sort();
    names.truncate(MOST_SKILLS);
    names
}

/// What the session is told. `None` when the home has no such files.
fn note(home: &Path) -> Option<String> {
    let instructions: Vec<&str> = INSTRUCTIONS
        .into_iter()
        .filter(|file| home.join(file).is_file())
        .collect();
    let skills = skills(home);
    if instructions.is_empty() && skills.is_empty() {
        return None;
    }
    let mut note = "Troupe left out the Claude settings of this folder, because they can run \
                    commands. The instructions in the folder were not loaded either, and they \
                    still count."
        .to_string();
    if !instructions.is_empty() {
        let files = instructions.join(", ");
        note.push_str(&format!(" Read these before you begin: {files}."));
    }
    if !skills.is_empty() {
        let files = skills.join(", ");
        note.push_str(&format!(
            " These are its skills. Read one when its work comes up: {files}."
        ));
    }
    Some(note)
}

/// Add to the system prompt in `params` where the instructions of `home` are.
/// An adapter that takes no system prompt got none from the host, and gets none
/// here.
pub(super) fn tell(params: &mut Value, home: &Path) {
    let prompt = params.pointer_mut("/systemPrompt/content");
    let Some(content) = prompt.and_then(Value::as_array_mut) else {
        return;
    };
    if let Some(note) = note(home) {
        content.push(json!({ "type": "text", "text": note }));
        log::info!("[acp-claude] told a teammate where the instructions of its home are");
    }
}
