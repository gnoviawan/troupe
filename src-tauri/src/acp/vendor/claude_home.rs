//! The instructions of a teammate's home whose Claude settings are left out.
//!
//! Claude Code loads the settings of a folder together with its `CLAUDE.md` and
//! its skills, commands and agents, or none of them. A home whose settings could
//! run a command therefore opens without all of these. What the teammate knows
//! from there must not be lost by that, so the session is told where it stands.

use std::path::Path;

use serde_json::{json, Value};

use crate::acp::host_mcp::contract::as_note;

/// What Claude Code reads from a folder as instructions.
const INSTRUCTIONS: [&str; 4] = [
    "CLAUDE.md",
    ".claude/CLAUDE.md",
    "CLAUDE.local.md",
    "AGENTS.md",
];
/// Of each kind no more than these are named one by one.
const MOST: usize = 40;
const LONGEST_NAME: usize = 64;

/// The files `.claude/{folder}/{name}{end}` of `home`. A name with anything but
/// letters, digits and `._-` in it could be a text of its own for the agent, so
/// such a file is not named.
fn files(home: &Path, folder: &str, end: &str) -> Vec<String> {
    let folder = format!(".claude/{folder}");
    let Ok(found) = std::fs::read_dir(home.join(&folder)) else {
        return Vec::new();
    };
    let is_plain = |name: &String| {
        name.len() <= LONGEST_NAME
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    };
    let mut files: Vec<String> = found
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(is_plain)
        .map(|name| format!("{folder}/{name}{end}"))
        .filter(|file| file.ends_with(".md") && home.join(file).is_file())
        .collect();
    files.sort();
    files.truncate(MOST);
    files
}

/// What the session is told. `None` when the home has no such files.
fn note(home: &Path) -> Option<String> {
    let instructions: Vec<&str> = INSTRUCTIONS
        .into_iter()
        .filter(|file| home.join(file).is_file())
        .collect();
    let of_its_work = [
        ("skills", files(home, "skills", "/SKILL.md")),
        ("commands", files(home, "commands", "")),
        ("sub-agents", files(home, "agents", "")),
    ];
    if instructions.is_empty() && of_its_work.iter().all(|(_, files)| files.is_empty()) {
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
    for (kind, files) in of_its_work {
        if !files.is_empty() {
            let files = files.join(", ");
            note.push_str(&format!(
                " These are its {kind}. Read one when its work comes up: {files}."
            ));
        }
    }
    Some(note)
}

/// Add to the system prompt in `params` where the instructions of `home` are.
/// Returned is what has to go with a prompt instead: the adapter takes no system
/// prompt, or the host gave this session none.
pub(super) fn tell(params: &mut Value, home: &Path) -> Option<String> {
    let note = note(home)?;
    let prompt = params.pointer_mut("/systemPrompt/content");
    let Some(content) = prompt.and_then(Value::as_array_mut) else {
        return Some(as_note(&note));
    };
    content.push(json!({ "type": "text", "text": note }));
    log::info!("[acp-claude] told a teammate where the instructions of its home are");
    None
}
