//! Which texts an agent takes as one of its own slash commands.
//!
//! A command such as the one that adds a plugin runs without the question the
//! agent has to ask before it uses a tool. So only the person's own text may be
//! one. Whatever another AI wrote goes through [`no_command`] before it becomes
//! a prompt.

/// Stands before a text of another AI that would be a command.
const FROM_A_CHAT: &str = "Another chat sent this:";

/// White space the agents skip before a command. Those written in JavaScript
/// also skip U+FEFF, which Rust does not count as white space, and those in
/// Python the separators U+001C to U+001F.
fn is_space(c: char) -> bool {
    c.is_whitespace() || matches!(c, '\u{feff}' | '\u{1c}'..='\u{1f}')
}

/// `text` without the white space an agent skips before a command.
pub(crate) fn trim_start(text: &str) -> &str {
    text.trim_start_matches(is_space)
}

/// The words of `text`, as the agents tell them apart.
pub(crate) fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(is_space).filter(|word| !word.is_empty())
}

/// Whether an agent may take `text` as one of its own commands.
pub(crate) fn is_command(text: &str) -> bool {
    trim_start(text).starts_with('/')
}

/// The name of the command `text` starts with.
pub(crate) fn command_name(text: &str) -> Option<&str> {
    let name = trim_start(text).strip_prefix('/')?.split(is_space).next()?;
    (!name.is_empty()).then_some(name)
}

/// `text` of another AI, as a prompt no agent takes as a command.
pub(crate) fn no_command(text: String) -> String {
    if is_command(&text) {
        format!("{FROM_A_CHAT}\n{text}")
    } else {
        text
    }
}

#[cfg(test)]
#[path = "slash_tests.rs"]
mod tests;
