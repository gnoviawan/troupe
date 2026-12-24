//! Which calls the host recognises as harmless. A rule from an offer covers
//! only these, and only these are offered one. In work a member began by itself
//! no other rule covers more either. What is not on the lists here asks: a name
//! or an argument nobody thought of costs a question, not a mail that nobody
//! saw.
//!
//! The lists hold what passes. Do not add what must not pass: it is not here.
//! Rules a person made by hand do not look at this in work somebody asked for,
//! and the always-asks guards of [`super::approvals`] never do.

use std::collections::BTreeSet;

use serde_json::Value;

use super::tool_name::{deletes, holds, split, word_parts, CONTROL_SERVERS, GENERIC};

/// A tool the host knows, by what its arguments have to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum KnownTool {
    /// The agent's own tool for one file: see [`FileArguments`].
    File,
    /// A tool of an app: see [`is_plain_argument`].
    App,
}

/// Claude's own tools that work on the one file they name, with the kind its
/// adapter reports. A search may go anywhere and a notebook tool reports no
/// file, so they are not here. No other agent tells the names of its tools.
const FILE_TOOLS: [(&str, &str); 3] = [("Read", "read"), ("Edit", "edit"), ("Write", "edit")];
/// What those tools get besides `file_path`.
const FILE_KEYS: [&str; 8] = [
    "old_string",
    "new_string",
    "replace_all",
    "content",
    "offset",
    "limit",
    "pages",
    "allow_large",
];

const READS: &[&str] = &[
    "get", "list", "read", "view", "show", "count", "find", "search", "browse", "retrieve",
];
const MAKES: &[&str] = &["create", "add", "write", "save"];
const CHANGES: &[&str] = &["update", "edit", "append", "rename", "copy"];
const MARKS: &[&str] = &["label", "tag", "archive", "mark", "move", "close"];
const VERBS: [&[&str]; 4] = [READS, MAKES, CHANGES, MARKS];

/// Things of the user, and the verbs that are harmless on them. Files are not
/// here: an app does not say in which folder it works.
const THINGS: [(&[&str], &[&[&str]]); 4] = [
    (
        &[
            "note", "todo", "reminder", "bookmark", "draft", "document", "label", "tag", "list",
        ],
        &VERBS,
    ),
    (&["task", "ticket", "issue"], &VERBS),
    // A change to an event is mailed to its guests.
    (&["event", "calendar"], &[READS, MAKES]),
    // To make or change one can send it.
    (&["mail", "email", "message", "thread"], &[READS, MARKS]),
];
/// Words that change nothing about what a name says.
const FILLERS: [&str; 14] = [
    "a", "an", "the", "my", "new", "to", "in", "of", "by", "as", "id", "unread", "done", "complete",
];

/// Arguments that hold content, a time, an order, an id or a page of a list.
/// Compared as [`word_parts`] run together: `due_date` is `duedate`.
const PLAIN_KEYS: [&str; 41] = [
    "title",
    "name",
    "subject",
    "description",
    "summary",
    "text",
    "body",
    "content",
    "note",
    "notes",
    "start",
    "end",
    "starttime",
    "endtime",
    "startdate",
    "enddate",
    "datetime",
    "date",
    "time",
    "allday",
    "due",
    "duedate",
    "duration",
    "priority",
    "id",
    "ids",
    "eventid",
    "taskid",
    "issueid",
    "ticketid",
    "noteid",
    "draftid",
    "documentid",
    "messageid",
    "threadid",
    "emailid",
    "listid",
    "limit",
    "offset",
    "page",
    "pagesize",
];
const TIMEZONE_KEYS: [&str; 2] = ["timezone", "tz"];
/// Marks to put on a thing. Some apps delete with one: `TRASH`.
const LABEL_KEYS: [&str; 6] = ["label", "labels", "labelid", "labelids", "tag", "tags"];
/// A state can publish, send or cancel a thing, so its values are listed too.
const STATE_KEYS: [&str; 2] = ["status", "state"];
const STATES: [&str; 14] = [
    "new",
    "open",
    "todo",
    "backlog",
    "pending",
    "blocked",
    "doing",
    "inprogress",
    "done",
    "complete",
    "completed",
    "resolved",
    "closed",
    "draft",
];

/// The tool `name` of the kind `kind`, when the host knows it as harmless.
/// `actions` is what the arguments ask it to do, and each has to be harmless
/// on what the tool's name says: `manage_mail` with `archive` is, with `send`
/// it is not. The kind says when the agent runs a command, loads an address
/// or switches its mode.
pub(super) fn known_tool(
    kind: Option<&str>,
    name: &str,
    actions: &BTreeSet<String>,
) -> Option<KnownTool> {
    let kind = kind?;
    if FILE_TOOLS.contains(&(name, kind)) {
        return actions.is_empty().then_some(KnownTool::File);
    }
    let (server, tool) = split(name);
    let of_app = !server.is_empty() && matches!(kind, "other" | "read" | "search" | "edit");
    // `mcp__shell__write_file` may well run what it writes.
    let controls = word_parts(server)
        .iter()
        .any(|word| CONTROL_SERVERS.contains(&word.as_str()));
    let words = word_parts(tool);
    let known = if actions.is_empty() {
        is_harmless_name(&words)
    } else {
        let is_generic = |word: &String| holds(&GENERIC, word);
        let rest: Vec<String> = words.into_iter().filter(|word| !is_generic(word)).collect();
        actions
            .iter()
            .all(|action| is_harmless_name(&[word_parts(action), rest.clone()].concat()))
    };
    (of_app && !controls && known).then_some(KnownTool::App)
}

/// Whether every word is known, and the verbs are harmless on the things. A
/// name with things of two sorts may use one on the other, as in
/// `add_note_to_ticket`, which comments. Only reads and marks do not.
fn is_harmless_name(words: &[String]) -> bool {
    let is_verb = |word: &str| VERBS.iter().any(|verbs| verbs.contains(&word));
    let sort_of = |word: &str| THINGS.iter().position(|(things, _)| holds(things, word));
    let words = || words.iter().map(String::as_str);
    let all_known =
        words().all(|word| is_verb(word) || sort_of(word).is_some() || FILLERS.contains(&word));
    let sorts: BTreeSet<usize> = words().filter_map(sort_of).collect();
    let only = |allowed: &[&[&str]]| {
        words()
            .filter(|word| is_verb(word))
            .all(|verb| allowed.iter().any(|verbs| verbs.contains(&verb)))
    };
    all_known
        && words().any(is_verb)
        && !sorts.is_empty()
        && sorts.iter().all(|sort| only(THINGS[*sort].1))
        && (sorts.len() == 1 || only(&[READS, MARKS]))
}

/// Whether the host knows the argument `key`, and `value` looks like nothing
/// that says where something goes. Objects are known by their own arguments.
pub(super) fn is_plain_argument(key: &str, value: &Value) -> bool {
    let key = word_parts(key).concat();
    let has = |keys: &[&str]| keys.contains(&key.as_str());
    if has(&STATE_KEYS) {
        let state = value.as_str().map(|state| word_parts(state).concat());
        return state.is_some_and(|state| STATES.contains(&state.as_str()));
    }
    if has(&TIMEZONE_KEYS) {
        // `Asia/Jakarta`, which would be a path anywhere else.
        return value.as_str().is_some_and(|zone| {
            zone.starts_with(|c: char| c.is_ascii_alphanumeric())
                && zone
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '-' | '+' | ':'))
                && !zone.contains("//")
        });
    }
    let is_label = has(&LABEL_KEYS);
    (is_label || has(&PLAIN_KEYS))
        && every_text(value, &|text: &str| {
            is_plain_text(text) && !(is_label && deletes(text))
        })
}

fn every_text(value: &Value, is_fine: &dyn Fn(&str) -> bool) -> bool {
    match value {
        Value::String(text) => is_fine(text),
        Value::Array(values) => values.iter().all(|value| every_text(value, is_fine)),
        _ => true,
    }
}

/// Whether `text` holds no mail address, phone number or web address, and is
/// no path and no packed JSON.
fn is_plain_text(text: &str) -> bool {
    let text = text.trim();
    let is_path = text.starts_with(['/', '~'])
        || text.starts_with("./")
        || text.starts_with("../")
        || (text.contains('/') && !text.contains(char::is_whitespace));
    let is_phone = text.starts_with('+') && text.chars().filter(char::is_ascii_digit).count() >= 7;
    let is_packed = text.starts_with(['{', '[', '"']);
    let holds_address = text.contains(['@', '\\']) || text.contains("//") || text.contains("www.");
    !(is_path || is_phone || is_packed || holds_address)
}

/// What the arguments of a file tool say. The order is how updates of one call
/// add up: something unknown stays, and so does the file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum FileArguments {
    /// No file is named yet.
    #[default]
    NoFile,
    /// One file is named, and all else is known.
    OneFile,
    /// Something the host does not know, so it may be about another file.
    Unknown,
}

impl FileArguments {
    pub(super) fn of(raw: &Value) -> Self {
        let Some(map) = raw.as_object() else {
            return Self::Unknown;
        };
        let known = |key: &String| key == "file_path" || FILE_KEYS.contains(&key.as_str());
        match map.get("file_path").map(Value::as_str) {
            _ if !map.keys().all(known) => Self::Unknown,
            None => Self::NoFile,
            Some(Some(path)) if !path.trim().is_empty() => Self::OneFile,
            Some(_) => Self::Unknown,
        }
    }
}

#[cfg(test)]
#[path = "harmless_tests.rs"]
mod tests;
