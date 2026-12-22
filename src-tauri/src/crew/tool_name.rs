//! What a tool's name says it does. Agents report kind `other` for every app
//! (MCP) tool, so the name is the only signal for those.

/// The lowercase words of an identifier: `sendDirectMessage`,
/// `send-direct-message` and `SEND_DIRECT_MESSAGE` all give
/// `send`, `direct`, `message`. Digits are words of their own.
pub(super) fn word_parts(name: &str) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    let mut part = String::new();
    let mut previous: Option<char> = None;
    let mut chars = name.chars().peekable();
    while let Some(c) = chars.next() {
        let starts_word = previous.is_some_and(|before| {
            (c.is_uppercase()
                && (before.is_lowercase()
                    || (before.is_uppercase() && chars.peek().is_some_and(|next| next.is_lowercase()))))
                || c.is_numeric() != before.is_numeric()
        });
        if (starts_word || !c.is_alphanumeric()) && !part.is_empty() {
            parts.push(std::mem::take(&mut part));
        }
        if c.is_alphanumeric() {
            part.extend(c.to_lowercase());
            previous = Some(c);
        } else {
            previous = None;
        }
    }
    if !part.is_empty() { parts.push(part); }
    parts
}

/// `mcp__server__tool` as (`server`, `tool`); any other name is all tool.
fn split(name: &str) -> (&str, &str) {
    name.strip_prefix("mcp__").and_then(|rest| rest.split_once("__")).unwrap_or(("", name))
}

fn any_of(parts: &[String], words: &[&str]) -> bool {
    parts.iter().any(|part| words.contains(&part.as_str()))
}

const DELETE_WORDS: [&str; 15] = [
    "delete", "remove", "trash", "purge", "destroy", "erase", "wipe", "expunge", "unlink", "unsend",
    "drop", "del", "rm", "deletion", "removal",
];

/// What a delete word may be glued to, as in `deletemessage`.
const DELETE_OBJECTS: [&str; 14] = [
    "email", "emails", "mail", "message", "messages", "chat", "chats", "file", "files", "folder",
    "thread", "item", "items", "event",
];

/// Whether the tool's name says it deletes something. Whole words only, so
/// `undelete` and `removed_items_list` do not count. A false positive only
/// costs one extra ask.
pub(super) fn deletes(tool_name: &str) -> bool {
    let parts = word_parts(split(tool_name).1);
    any_of(&parts, &DELETE_WORDS) || parts.iter().any(|part| {
        ["delete", "remove", "trash", "purge", "destroy"].iter()
            .any(|word| part.strip_prefix(*word).is_some_and(|rest| DELETE_OBJECTS.contains(&rest)))
    })
}

/// Words that mean sending wherever they stand in the name.
const SEND_WORDS: [&str; 13] = [
    "send", "reply", "respond", "post", "dm", "tweet", "broadcast", "announce", "publish",
    "sendmessage", "sendemail", "sendmail", "postmessage",
];
/// Things that are sent. They count as the first word (`message_user`) or
/// next to a word of [`CREATE_WORDS`] (`add_issue_comment`). `review` comes
/// last: as a first word it does not send.
const MESSAGE_WORDS: [&str; 6] = ["message", "email", "mail", "comment", "sms", "review"];
const CREATE_WORDS: [&str; 7] = ["add", "create", "new", "leave", "submit", "compose", "schedule"];
/// Words that mean the tool does something else: writes files, runs commands,
/// types into a page, fills a form, changes or reads what is already there.
const OTHER_WORDS: [&str; 49] = [
    "write", "file", "files", "upload", "download", "save", "edit", "update", "modify", "move",
    "rename", "copy", "run", "exec", "execute", "shell", "command", "commands", "cmd", "bash",
    "terminal", "script", "eval", "type", "fill", "form", "input", "key", "keys", "press", "paste",
    "click", "browser", "clipboard", "http", "curl", "webhook", "password", "secret", "token",
    "read", "get", "list", "search", "find", "fetch", "query", "mark", "react",
];
/// Apps whose `send_text` types into a page or a terminal.
const CONTROL_SERVERS: [&str; 18] = [
    "shell", "terminal", "tmux", "bash", "zsh", "ssh", "pty", "iterm", "exec", "browser", "chrome",
    "playwright", "puppeteer", "selenium", "computer", "desktop", "keyboard", "filesystem",
];

/// Whether the tool's name says it sends a message to someone. Unsure is no.
pub(super) fn sends_message(tool_name: &str) -> bool {
    let (server, tool) = split(tool_name);
    let parts = word_parts(tool);
    if deletes(tool_name) || any_of(&parts, &OTHER_WORDS) || any_of(&word_parts(server), &CONTROL_SERVERS) {
        return false;
    }
    // `post_request` is a web call; a pull request is something to comment on.
    if any_of(&parts, &["request"]) && !any_of(&parts, &["pull"]) { return false; }
    any_of(&parts, &SEND_WORDS)
        || parts.first().is_some_and(|first| MESSAGE_WORDS[..5].contains(&first.as_str()))
        || (any_of(&parts, &MESSAGE_WORDS) && any_of(&parts, &CREATE_WORDS))
}

/// Whether the tool comments on something, so a path in its input says where
/// the comment goes and not which file is written.
pub(super) fn comments(tool_name: &str) -> bool {
    any_of(&word_parts(split(tool_name).1), &["comment", "review"])
}

#[cfg(test)]
#[path = "tool_name_tests.rs"]
mod tests;
