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

use super::tool_name::{deletes, holds, split, word_parts, CONTROL_SERVERS};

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
/// What makes or changes a ticket itself. To add or append may be to comment.
const TICKET_WORK: &[&str] = &["create", "add", "update", "edit", "rename", "copy"];

/// Things of one sort, and the verbs that are harmless on them.
struct Sort {
    things: &'static [&'static str],
    verbs: &'static [&'static [&'static str]],
}

/// Things that are the user's alone.
const OWN: Sort = Sort {
    things: &[
        "note", "todo", "reminder", "bookmark", "draft", "document", "label", "tag", "list",
    ],
    verbs: &[READS, MAKES, CHANGES, MARKS],
};
/// Files are not here: an app does not say in which folder it works.
const SORTS: [Sort; 4] = [
    OWN,
    Sort {
        things: &["task", "ticket", "issue"],
        verbs: &[READS, MARKS, TICKET_WORK],
    },
    // A change to an event is mailed to its guests.
    Sort {
        things: &["event", "calendar"],
        verbs: &[READS, MAKES],
    },
    // To make or change one can send it.
    Sort {
        things: &["mail", "email", "message", "thread"],
        verbs: &[READS, MARKS],
    },
];
/// Words that change nothing about what a name says.
const FILLERS: [&str; 14] = [
    "a", "an", "the", "my", "new", "to", "in", "of", "by", "as", "id", "unread", "done", "complete",
];

/// Arguments that hold content, an order, an id or a page of a list.
/// Compared as [`word_parts`] run together: `due_date` is `duedate`.
const PLAIN_KEYS: [&str; 29] = [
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
/// Arguments that hold a time. `start` could also be a flag, so its value has
/// to look like one.
const TIME_KEYS: [&str; 11] = [
    "start",
    "end",
    "starttime",
    "endtime",
    "startdate",
    "enddate",
    "datetime",
    "date",
    "time",
    "due",
    "duedate",
];
const TIMEZONE_KEYS: [&str; 2] = ["timezone", "tz"];
/// Marks to put on a thing.
const LABEL_KEYS: [&str; 6] = ["label", "labels", "labelid", "labelids", "tag", "tags"];
/// Labels that some apps throw a mail away with, next to what [`deletes`].
const THROWS_AWAY: [&str; 6] = ["trash", "spam", "junk", "delete", "remove", "bin"];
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
    let mut words = word_parts(tool);
    // `notion_create_note` of the app `notion`. The rule holds the app's name.
    let app = word_parts(server);
    if words.starts_with(&app) {
        words.drain(..app.len());
    }
    let known = if actions.is_empty() {
        is_harmless_name(&words)
    } else {
        let rest = without_hub_words(&words);
        actions
            .iter()
            .all(|action| is_harmless_name(&[word_parts(action), rest.clone()].concat()))
    };
    (of_app && !controls && known).then_some(KnownTool::App)
}

/// Whether the tool of an app that [`known_tool`] knows changes nothing, by its
/// name and by what its arguments ask it to do.
pub(super) fn only_reads(name: &str, actions: &BTreeSet<String>) -> bool {
    let changes = |word: &String| {
        [MAKES, CHANGES, MARKS]
            .iter()
            .any(|verbs| verbs.contains(&word.as_str()))
    };
    let mut said = std::iter::once(split(name).1).chain(actions.iter().map(String::as_str));
    said.all(|said| !word_parts(said).iter().any(changes))
}

/// `words` of a tool whose arguments say what it does, without those that only
/// say so: `run_tool`, `manage_mail`. But `run_task` runs the task.
fn without_hub_words(words: &[String]) -> Vec<String> {
    let is_hub = |at: Option<usize>| {
        at.and_then(|at| words.get(at))
            .is_some_and(|word| holds(&["tool", "action", "api"], word))
    };
    let says_nothing = |at: usize, word: &str| {
        is_hub(Some(at))
            || holds(&["manage", "manager"], word)
            || (holds(&["run", "execute", "call", "request"], word)
                && (is_hub(at.checked_sub(1)) || is_hub(Some(at + 1))))
    };
    let words = words.iter().enumerate();
    words
        .filter(|(at, word)| !says_nothing(*at, word))
        .map(|(_, word)| word.clone())
        .collect()
}

/// Whether every word is known, the first is a verb and another a thing, and
/// the verbs are harmless on the things. The order counts: `list_mail` reads,
/// and `email_list` may write to everybody on the list.
fn is_harmless_name(words: &[String]) -> bool {
    let is_verb = |word: &str| {
        let verbs = [READS, MAKES, CHANGES, MARKS];
        verbs.iter().any(|verbs| verbs.contains(&word))
    };
    let sort_of = |word: &str| SORTS.iter().position(|sort| holds(sort.things, word));
    let words = || words.iter().map(String::as_str);
    let all_known =
        words().all(|word| is_verb(word) || sort_of(word).is_some() || FILLERS.contains(&word));
    let sorts: BTreeSet<usize> = words().skip(1).filter_map(sort_of).collect();
    let only = |allowed: &[&[&str]]| {
        words()
            .filter(|word| is_verb(word))
            .all(|verb| allowed.iter().any(|verbs| verbs.contains(&verb)))
    };
    // `add_note_to_ticket` and `add_to_ticket` comment. Only on the user's own
    // things is adding to one harmless. Reads and marks always are.
    let own = sorts.iter().all(|sort| SORTS[*sort].things == OWN.things);
    let adds_to = words().any(|word| matches!(word, "to" | "in"));
    all_known
        && words().next().is_some_and(is_verb)
        && !sorts.is_empty()
        && sorts.iter().all(|sort| only(SORTS[*sort].verbs))
        && (own || (sorts.len() == 1 && !adds_to) || only(&[READS, MARKS]))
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
    if has(&TIME_KEYS) {
        return match value {
            Value::String(text) => is_time(text),
            // Seconds or milliseconds since 1970, not a flag.
            Value::Number(at) => at.as_u64().is_some_and(|at| at > 100_000_000),
            Value::Null | Value::Object(_) => true,
            Value::Bool(_) | Value::Array(_) => false,
        };
    }
    if has(&LABEL_KEYS) {
        return match value {
            Value::String(text) => is_plain_label(text),
            Value::Array(labels) => labels
                .iter()
                .all(|label| label.as_str().is_some_and(is_plain_label)),
            _ => false,
        };
    }
    match key.as_str() {
        "allday" => value.is_boolean(),
        key => PLAIN_KEYS.contains(&key) && is_plain(value),
    }
}

/// `2026-12-24T12:00:00+07:00`, `12:30` or `24/12/2026`.
fn is_time(text: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_digit())
        && text.contains(['-', ':', '/'])
        && text.chars().all(|c| {
            c.is_ascii_digit() || matches!(c, '-' | ':' | '/' | '+' | '.' | ' ' | 'T' | 'Z')
        })
}

/// Whether `text` is some words, and none of them throws a thing away.
fn is_plain_label(text: &str) -> bool {
    let words = word_parts(text);
    let glued = words.concat();
    let throws_away = |word: &&str| match *word {
        // Not `cabinet`.
        "bin" => words.iter().any(|word| word == "bin"),
        word => glued.contains(word),
    };
    !words.is_empty()
        && text
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'))
        && !deletes(text)
        && !THROWS_AWAY.iter().any(throws_away)
}

fn is_plain(value: &Value) -> bool {
    match value {
        Value::String(text) => is_plain_text(text),
        Value::Array(values) => values.iter().all(is_plain),
        // A flag, which none of the arguments here is.
        Value::Bool(_) => false,
        Value::Null | Value::Number(_) | Value::Object(_) => true,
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
