//! What an app sends in a person's name: they pressed a button, and wrote none of it. The app takes
//! the words from here, and so does the host, for which they prove nothing: an AI that quotes them
//! doesn't quote the person.
//!
//! "Do it like this from now on." is not among them. Its button says just that, and whoever presses it
//! wants the teammate to learn from it.

/// What "Go on" sends to a teammate whom the host stopped, because they went in circles.
pub const ANOTHER_WAY: &str = "Go on, but try another way.";
/// What the first message to a new teammate begins with, before their job.
pub const HIRED: &str = "Hired · ";

const MOVED: &str = "You moved this chat from ";
const MOVED_ON: &str = " limit. Continue the task you were working on. Subagents and background commands that were \
                        running before the switch were stopped; restart the ones that are still needed.";

/// What goes on in a chat after a person moved it off an account that reached its `window` limit.
#[must_use]
pub fn moved(provider: &str, from: &str, to: &str, window: &str) -> String {
    format!("{MOVED}{provider} account {from} to {to} because {from} reached its {window}{MOVED_ON}")
}

/// Whether `text` is one of these messages, and all of it.
#[must_use]
pub fn is_sent_by_app(text: &str) -> bool {
    let text = text.trim();
    text == ANOTHER_WAY
        || text.starts_with(HIRED) && !text.contains('\n')
        || text.starts_with(MOVED) && text.ends_with(MOVED_ON)
}

#[cfg(test)]
#[path = "sent_by_app_tests.rs"]
mod tests;
