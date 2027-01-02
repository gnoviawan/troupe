//! What a prompt that starts with `/` asks of OpenCode.

use serde_json::Value;

use super::{list, text, Chat};

/// What OpenCode makes of a prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Slash {
    /// A command. OpenCode answers the prompt before the command's work.
    Command(String),
    Compact,
    /// A skill. The prompt runs as any other.
    Skill(String),
}

impl Chat {
    /// OpenCode lists its commands, then `compact`, then its skills.
    pub(super) fn learn(&mut self, names: Vec<String>) {
        match names.iter().position(|n| n == "compact") {
            Some(at) => {
                self.skills = names[at + 1..].to_vec();
                self.commands = names[..at].to_vec();
            }
            None => {
                self.skills.clear();
                self.commands = names;
            }
        }
    }

    pub(super) fn slash(&self, prompt: &Value) -> Option<Slash> {
        slash_of(&self.commands, &self.skills, &visible(prompt))
    }
}

fn slash_of(commands: &[String], skills: &[String], words: &str) -> Option<Slash> {
    let rest = words.trim().strip_prefix('/')?;
    let name = rest.split(char::is_whitespace).next().filter(|n| !n.is_empty())?;
    if name == "compact" {
        Some(Slash::Compact)
    } else if commands.iter().any(|c| c == name) {
        Some(Slash::Command(name.to_string()))
    } else if skills.iter().any(|c| c == name) {
        Some(Slash::Skill(name.to_string()))
    } else {
        None
    }
}

/// Whether only the model reads this block.
pub(super) fn for_model(block: &Value) -> bool {
    let audience = list(&block["annotations"], "audience");
    audience.len() == 1 && audience[0] == "assistant"
}

/// The text OpenCode reads a command from.
pub(super) fn visible(prompt: &Value) -> String {
    prompt
        .as_array()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .filter(|b| text(b, "type") == Some("text") && !for_model(b))
        .filter_map(|b| b["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n")
}
