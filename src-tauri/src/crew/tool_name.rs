//! What a tool's name says it does. Agents report kind `other` for every app
//! (MCP) tool, so the name is the only signal for those.

/// The lowercase words of an identifier: `sendDirectMessage`,
/// `send-direct-message` and `SEND_DIRECT_MESSAGE` all give
/// `send`, `direct`, `message`. Digits are words of their own.
pub(crate) fn word_parts(name: &str) -> Vec<String> {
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

/// Words that delete. Their `-s` and `-ing` forms count too.
const DELETE_VERBS: [&str; 19] = [
    "delete", "remove", "trash", "purge", "destroy", "erase", "wipe", "expunge", "unlink", "unsend",
    "drop", "del", "rm", "clear", "empty", "discard", "prune", "truncate", "cancel",
];
/// What a delete word may be glued to, as in `purgemessages`.
const OBJECTS: [&str; 18] = [
    "email", "mail", "message", "chat", "file", "folder", "thread", "item", "event", "comment", "issue",
    "task", "page", "card", "draft", "calendar", "channel", "document",
];
/// Marks on a thing. Taking one off leaves the thing as it is.
const MARKERS: [&str; 16] = [
    "label", "tag", "reaction", "star", "like", "vote", "upvote", "pin", "bookmark", "flag", "favorite",
    "favourite", "milestone", "assignee", "reviewer", "watcher",
];
/// Marks that are nothing on their own, so "delete" also means "take off".
/// `delete_label` can delete the label everywhere and is not one of these.
const PURE_MARKERS: [&str; 5] = ["reaction", "star", "like", "vote", "upvote"];
/// What `clear` resets without deleting anything of the user's.
const VIEW_STATE: [&str; 11] = [
    "cache", "console", "filter", "selection", "format", "formatting", "input", "screen", "search",
    "status", "notification",
];
/// Things whose link to something else `unlink` takes away.
const LINKED: [&str; 5] = ["issue", "ticket", "task", "card", "record"];
/// Things that are gone when cancelled. An order or a build run is not.
const CANCELLED: [&str; 10] = [
    "event", "meeting", "appointment", "booking", "reservation", "invitation", "invite", "calendar",
    "message", "email",
];
/// Words before `trash` or `deletion` that only look at it or bring back
/// what is in it.
const LOOK_WORDS: [&str; 16] = [
    "list", "get", "search", "view", "show", "find", "read", "count", "fetch", "browse", "query",
    "restore", "recover", "check", "is", "has",
];
/// Words between two operations or two things in a name.
const CONJUNCTIONS: [&str; 3] = ["and", "or", "then"];
/// Words that end the object of a verb.
const PREPOSITIONS: [&str; 11] = ["from", "by", "with", "in", "on", "to", "of", "for", "at", "using", "where"];

/// Whether `words` holds `word` or its singular.
fn holds(words: &[&str], word: &str) -> bool {
    words.contains(&word) || word.strip_suffix('s').is_some_and(|one| words.contains(&one))
}

fn delete_verb(word: &str) -> Option<&'static str> {
    DELETE_VERBS.into_iter().find(|verb| {
        word.strip_prefix(*verb).is_some_and(|rest| matches!(rest, "" | "s" | "es" | "ing"))
            || (verb.ends_with('e') && word.strip_suffix("ing") == verb.strip_suffix('e'))
    })
}

/// A delete word run together with its object or what comes before it:
/// `deletecomment`, `bulkdelete`. Not `undelete` or `deleteditems`.
fn glued_delete(word: &str) -> bool {
    word.strip_prefix("delete").is_some_and(|rest| {
        !matches!(rest, "d" | "r") && !holds(&PURE_MARKERS, rest)
            && !rest.strip_prefix('d').is_some_and(|rest| holds(&OBJECTS, rest))
    })
        || ["delete", "remove", "purge"].iter()
            .any(|verb| word.strip_suffix(*verb).is_some_and(|before| !before.is_empty() && !before.ends_with("un")))
        || ["remove", "trash", "purge", "destroy", "clear", "empty", "discard"].iter()
            .any(|verb| word.strip_prefix(*verb).is_some_and(|rest| holds(&OBJECTS, rest)))
        || word.strip_prefix("cancel").is_some_and(|rest| holds(&CANCELLED, rest))
}

/// What the verb at `at` acts on: the last word before a preposition in
/// `remove_message_label_from_thread`, else the word before the verb, as in
/// `reactions_remove`. `None` when there is none or there are several.
fn object_of<'a>(words: &[&'a str], at: usize) -> Option<&'a str> {
    let phrase = words[at + 1..].split(|word| PREPOSITIONS.contains(word)).next().unwrap_or_default();
    if phrase.iter().any(|word| matches!(*word, "and" | "or")) { return None; }
    phrase.last().or(words[..at].last()).copied()
}

/// Whether the word at `at` says that the tool deletes something.
fn deletes_at(words: &[&str], at: usize) -> bool {
    let before = &words[..at];
    let several = words.iter().any(|word| matches!(*word, "and" | "or" | "then"));
    let looks = !several && before.iter().any(|word| LOOK_WORDS.contains(word));
    let undoes = !several && before.contains(&"undo");
    let from = before.iter().rev().find(|word| !matches!(**word, "the" | "recycle")) == Some(&"from");
    match words[at] {
        // `move_to_deleted_items`, but not `list_deleted`.
        "deleted" => return !from && before.iter().any(|word| matches!(*word, "move" | "moves")),
        "deletion" | "deletions" | "removal" | "removals" => {
            return !looks && !undoes && !before.contains(&"cancel");
        }
        "bin" => return !looks && !from && matches!(before.last(), Some(&("to" | "the" | "recycle"))),
        _ => {}
    }
    let Some(verb) = delete_verb(words[at]) else { return glued_delete(words[at]) && !undoes; };
    if undoes { return false; }
    let object = object_of(words, at);
    let acts_on = |things: &[&str]| object.is_some_and(|object| holds(things, object));
    match verb {
        "trash" => !looks && !from && !matches!(&words[at + 1..], ["restore" | "recover" | "get", ..]),
        "remove" => !acts_on(&MARKERS),
        "clear" => !acts_on(&MARKERS) && !acts_on(&VIEW_STATE),
        "unlink" => !acts_on(&LINKED),
        "drop" => {
            !words.iter().any(|word| matches!(*word, "drag" | "browser" | "mouse"))
                && !matches!(&words[at + 1..], ["pin" | "down" | "off", ..])
        }
        // `empty` can also describe a thing: `create_empty_file`.
        "empty" => !looks && !matches!(before.last(), Some(&("create" | "add" | "new" | "an" | "non" | "not" | "if"))),
        "cancel" => object.is_none_or(|object| holds(&CANCELLED, object)),
        _ => !acts_on(&PURE_MARKERS),
    }
}

/// Whether the tool's name says it deletes something. A name that could mean
/// a delete counts, but taking a mark off a thing, looking into the trash and
/// restoring do not: the user cannot turn this question off. The names in
/// `tool_name_tests.rs` say what is meant.
pub(super) fn deletes(tool_name: &str) -> bool {
    let parts = word_parts(split(tool_name).1);
    let words: Vec<&str> = parts.iter().map(String::as_str).collect();
    (0..words.len()).any(|at| deletes_at(&words, at))
}

/// The delete word that `action` is, when it is nothing else (`remove`).
/// What it acts on is then in the name of the tool: see [`deletes_as`].
pub(super) fn bare_delete_verb(action: &str) -> Option<&'static str> {
    match word_parts(action).as_slice() {
        [word] => delete_verb(word),
        _ => None,
    }
}

/// Whether `tool_name` deletes something when its action is `verb`:
/// `manage_event` with `cancel` does, `manage_label` with `remove` does not.
pub(super) fn deletes_as(verb: &str, tool_name: &str) -> bool {
    deletes(&format!("{verb} {}", split(tool_name).1))
}

/// Words that mean sending wherever they stand in the name.
const SEND_WORDS: [&str; 12] = [
    "send", "reply", "respond", "post", "dm", "tweet", "broadcast", "announce",
    "sendmessage", "sendemail", "sendmail", "postmessage",
];
/// Things that are sent. They count as the first word (`message_user`) or
/// next to a word of [`CREATE_WORDS`] (`add_issue_comment`). `review` comes
/// last: as a first word it does not send.
const MESSAGE_WORDS: [&str; 6] = ["message", "email", "mail", "comment", "sms", "review"];
const CREATE_WORDS: [&str; 8] = ["add", "create", "new", "leave", "submit", "compose", "schedule", "publish"];
/// Words that mean the tool does something else: writes files, runs commands,
/// types into a page, fills a form, calls an API, publishes a site, changes or
/// reads what is already there.
const OTHER_WORDS: [&str; 57] = [
    "write", "file", "files", "upload", "download", "save", "edit", "update", "modify", "move",
    "rename", "copy", "run", "exec", "execute", "shell", "command", "commands", "cmd", "bash",
    "terminal", "script", "eval", "type", "fill", "form", "input", "key", "keys", "press", "paste",
    "click", "browser", "clipboard", "http", "curl", "webhook", "password", "secret", "token",
    "read", "get", "list", "search", "find", "fetch", "query", "mark", "react",
    "api", "json", "sql", "data", "template", "site", "undo", "cancel",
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

/// Words that also bring something to someone. A draft is offered only for
/// what clearly is a message, so [`sends_message`] leaves them out.
const PASS_ON_WORDS: [&str; 6] = ["forward", "notify", "invite", "share", "publish", "submit"];

/// Whether the tool may send something to someone, by its name. Unsure is yes:
/// a member never does this unasked in work it began itself, and is not
/// offered a rule for it.
pub(super) fn may_send(tool_name: &str) -> bool {
    let parts = word_parts(split(tool_name).1);
    let more = any_of(&parts, &CONJUNCTIONS);
    let reads = parts.first().is_some_and(|first| READ_WORDS.contains(&first.as_str()));
    let makes_messages = any_of(&parts, &CREATE_WORDS) && parts.iter().any(|part| holds(&MESSAGE_WORDS, part));
    sends_message(tool_name)
        || ((!reads || more) && (makes_messages || any_of(&parts, &SEND_WORDS) || any_of(&parts, &PASS_ON_WORDS)))
}

/// Whether `tool_name` may send something when its arguments ask for `action`:
/// `manage_messages` with `create` does.
pub(super) fn may_send_as(action: &str, tool_name: &str) -> bool {
    may_send(action) || may_send(&format!("{action} {}", split(tool_name).1))
}

/// Parts of a word that name a shell, as in `BashOutput` or `runcommand`.
const SHELL_PARTS: [&str; 4] = ["shell", "bash", "command", "terminal"];
/// Whole words that name a shell or an interpreter.
const SHELL_WORDS: [&str; 20] = [
    "sh", "zsh", "pwsh", "cmd", "ssh", "tmux", "pty", "iterm", "exec", "subprocess", "script", "scripts",
    "eval", "evaluate", "python", "interpreter", "applescript", "osascript", "docker", "repl",
];

/// Whether the tool may run a command or code, by its name or its app's.
/// Unsure is yes: a command can do anything, so the host cannot tell what it
/// does. `run_tool` runs a tool, and the arguments say which.
pub(super) fn may_run_commands(tool_name: &str) -> bool {
    let parts = word_parts(split(tool_name).1);
    let runs = any_of(&parts, &["run", "execute"]) && !any_of(&parts, &["tool", "tools", "action", "actions"]);
    // `start_process`, but not `process_refund`.
    let process = parts.iter().skip(1).any(|part| part == "process");
    let all = word_parts(tool_name);
    let shell = any_of(&all, &SHELL_WORDS) || all.iter().any(|part| SHELL_PARTS.iter().any(|name| part.contains(name)));
    runs || process || shell
}

/// Words of a tool that works a page or a screen, next to [`CONTROL_SERVERS`].
const CONTROL_WORDS: [&str; 14] = [
    "click", "tap", "press", "type", "fill", "key", "hotkey", "keystroke", "drag", "mouse", "pointer", "navigate",
    "launch", "comu",
];

/// Whether the tool works a page or a screen, by its name or its app's. A click
/// can send, pay or delete, and the call does not say so.
pub(super) fn controls_a_screen(tool_name: &str) -> bool {
    word_parts(tool_name).iter().any(|part| {
        part != "filesystem" && (holds(&CONTROL_SERVERS, part) || holds(&CONTROL_WORDS, part) || part.starts_with("browser"))
    })
}

/// Whether the tool takes a query in a language that can also write, by its
/// name or its app's: `query`, `mcp__mysql__read`. Not `query_notes`.
pub(super) fn takes_a_query(tool_name: &str) -> bool {
    let parts = word_parts(tool_name);
    parts.last().is_some_and(|last| last == "query")
        || parts.iter().any(|part| part.contains("sql") || holds(&["database", "db", "cypher", "mutation"], part))
}

/// More words of a tool whose arguments say what happens, next to [`GENERIC`].
const OPEN_ENDED: [&str; 9] = [
    "invoke", "perform", "dispatch", "proxy", "graphql", "http", "webhook", "function", "operation",
];

/// Whether the arguments decide what the tool does, by its name: `run_tool`,
/// `manage_messages`. One yes then says nothing about the next call.
pub(super) fn is_generic(tool_name: &str) -> bool {
    word_parts(split(tool_name).1).iter().any(|part| holds(&GENERIC, part) || holds(&OPEN_ENDED, part))
}

/// Whether the tool's name, or its app's, says that it works on files.
pub(super) fn names_files(tool_name: &str) -> bool {
    let words = ["file", "filesystem", "folder", "directory", "directories", "document", "path"];
    word_parts(tool_name).iter().any(|part| holds(&words, part))
}

const MAX_PLAIN_NAME_CHARS: usize = 100;

/// The tool's name as a person reads it, without its app:
/// `mcp__mail__create_draft` is "Create draft".
pub(super) fn plain_name(tool_name: &str) -> String {
    let name = split(tool_name).1.replace(['_', '-'], " ");
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = name.chars();
    chars.next().map_or_else(String::new, |first| first.to_uppercase().chain(chars).take(MAX_PLAIN_NAME_CHARS).collect())
}

/// Whether the tool comments on something, so a path in its input says where
/// the comment goes and not which file is written.
pub(super) fn comments(tool_name: &str) -> bool {
    any_of(&word_parts(split(tool_name).1), &["comment", "review"])
}

/// Verbs that make a new post, wherever they stand before the post.
const POST_MAKERS: [&str; 14] = [
    "create", "creation", "add", "new", "make", "submit", "schedule", "compose", "upload", "send", "quote",
    "post", "share", "publish",
];
/// Things that are public by nature.
const POSTS: [&str; 6] = ["post", "tweet", "retweet", "reel", "repost", "toot"];
/// What `post` and `share` publish. After another verb these mean something
/// else: `create_story` makes a ticket.
const SHARED: [&str; 3] = ["update", "status", "story"];
/// Public networks, in a tool's name or as the app's name.
const NETWORKS: [&str; 16] = [
    "twitter", "x", "linkedin", "facebook", "instagram", "threads", "tiktok", "reddit", "bluesky", "mastodon",
    "youtube", "medium", "wordpress", "pinterest", "tumblr", "substack",
];
/// Networks whose name is also an ordinary word: `create_medium_task`. In a
/// tool's name they count as the network only when they lead it.
const ORDINARY_NETWORKS: [&str; 3] = ["x", "threads", "medium"];
/// Apps whose `threads` are mail and chat threads, not the network.
const THREAD_APPS: [&str; 9] = [
    "slack", "discord", "teams", "mattermost", "zulip", "gmail", "outlook", "mail", "email",
];
/// Apps that post to networks. Their names mean something else in a tool's name.
const SCHEDULERS: [&str; 2] = ["buffer", "hootsuite"];
/// What only looks. On a public network a name has to start with one of these.
const READ_WORDS: [&str; 13] = [
    "get", "list", "search", "find", "read", "count", "fetch", "browse", "query", "view", "show", "lookup", "retrieve",
];
/// Words of a tool that leave it to an action to say what happens.
const GENERIC: [&str; 9] = ["manage", "manager", "api", "request", "run", "call", "execute", "tool", "action"];
/// A direct message, and all that its name may say besides.
const DIRECT: [&str; 5] = ["message", "dm", "conversation", "chat", "inbox"];
const DIRECT_WITH: [&str; 10] = ["send", "create", "new", "direct", "private", "to", "user", "a", "and", "or"];
/// Post words run together, as in `createpost`.
const GLUED_POSTS: [&str; 8] = [
    "createpost", "createtweet", "posttweet", "sendtweet", "submitpost", "publishpost", "publishpage", "sharepost",
];
/// Words of a message to someone, a web call, an event bus, or taking a post
/// back. Not even `publish` makes these public.
const NEVER_PUBLIC: [&str; 15] = [
    "comment", "reply", "replies", "message", "dm", "request", "http", "webhook", "event", "diagnostic", "undo", "cancel",
    "stop", "lookup", "unpublish",
];
/// What is about a post or part of one, or not live yet. These can be
/// published; making one is no post. A word after a preposition does not
/// count: `create_post_with_tags` is a post.
const NOT_A_POST: [&str; 15] = [
    "detail", "metric", "analytics", "stat", "insight", "like", "favorite", "bookmark", "collection",
    "draft", "template", "category", "tag", "label", "type",
];

/// Whether the tool's name says it publishes to an audience: a post, a page,
/// a video, a status update. A message to a person, a channel or a thread is
/// not one. On a public network everything counts that is not clearly a read
/// or a direct message. The user cannot turn this question off;
/// `tool_name_tests.rs` says what is meant.
pub(super) fn posts_publicly(tool_name: &str) -> bool {
    let (server, tool) = split(tool_name);
    if on_public_network(tool_name) { posts_as("", tool_name) } else { names_a_post(server, tool) }
}

/// Whether `tool_name` publishes when its arguments ask for `action`. A lone
/// verb acts on what the tool's name says: `manage_posts` with `create`
/// publishes, `manage_drafts` with `create` does not. A longer action is also
/// read as a tool of its own.
pub(super) fn posts_as(action: &str, tool_name: &str) -> bool {
    let (server, tool) = split(tool_name);
    if on_public_network(tool_name) {
        // New names appear all the time, so one that is unclear asks.
        let said = [action, tool].map(|name| is_harmless(server, name));
        return said.contains(&Some(false)) || !said.contains(&Some(true));
    }
    let words = word_parts(action);
    if words.len() == 1 && words[0].starts_with("publish") {
        // It counts whatever it publishes, but for messages to someone.
        let acts_on = |things: &[&str]| word_parts(tool).iter().any(|word| holds(things, word));
        return !acts_on(&["comment", "reply", "replies", "message", "dm"]) || acts_on(&POSTS) || acts_on(&CONJUNCTIONS);
    }
    // `update_post` says what it acts on. Before `manage_posts` its own
    // `post` would read as the verb.
    let acts_on_tool = words.len() < 2 || !words.iter().any(|word| holds(&POSTS, word));
    posts_publicly(action) || (acts_on_tool && names_a_post(server, &format!("{action} {tool}")))
}

/// Whether the tool's name or its app names a public network.
pub(super) fn on_public_network(tool_name: &str) -> bool {
    let (server, tool) = split(tool_name);
    let app = word_parts(server);
    any_of(&app, &SCHEDULERS) || app.iter().any(|word| is_network(&app, word))
        || word_parts(tool).iter().enumerate()
            .any(|(at, word)| is_network(&app, word) && (at == 0 || !ORDINARY_NETWORKS.contains(&word.as_str())))
}

/// Whether a name on a public network says it only reads or only sends a
/// direct message. None when it does not say what happens, as in `manage`,
/// `videos` or an empty action.
fn is_harmless(server: &str, name: &str) -> Option<bool> {
    let (app, parts) = (word_parts(server), word_parts(name));
    let words: Vec<&str> = parts.iter().map(String::as_str).filter(|word| !is_network(&app, word)).collect();
    let is_direct = |word: &&str| holds(&DIRECT, word);
    if words.iter().any(is_direct) && words.iter().all(|word| is_direct(word) || DIRECT_WITH.contains(word)) { return Some(true); }
    // The verb of `videos_list` comes after the things it is about. `status`
    // is not such a word.
    let verb = words.iter().find(|word| (!word.ends_with('s') || word.ends_with("us")) && !GENERIC.contains(word))?;
    // `get_new_posts` reads. `search_and_post` and `get_or_create` do more.
    let more = |word: &&str| CONJUNCTIONS.contains(word)
        || (POST_MAKERS.contains(word) && !matches!(*word, "creation" | "new" | "quote" | "post"));
    Some(READ_WORDS.contains(verb) && !words.iter().any(more))
}

/// Whether `word` names a public network in a tool of the app `app`.
fn is_network(app: &[String], word: &str) -> bool {
    NETWORKS.contains(&word) && (word != "threads" || !any_of(app, &THREAD_APPS))
}

fn names_a_post(server: &str, tool: &str) -> bool {
    let parts = word_parts(tool);
    let words: Vec<&str> = parts.iter().map(String::as_str).collect();
    // A message, a draft or a tag next to a post does not hide the post.
    operation_posts(server, tool) || operations(&words).iter().any(|one| operation_posts(server, one))
}

/// What a name with several operations does, one by one:
/// `create_post_and_send_message` is `create post` and `send message`. One
/// that leaves something out has it from the one next to it. None for a name
/// with a single operation.
fn operations(words: &[&str]) -> Vec<String> {
    let is_maker = |word: &&str| POST_MAKERS.contains(word);
    let names_post = |words: &[&str]| words.iter().any(|word| holds(&POSTS, word));
    let mut parts: Vec<(&str, Vec<&str>)> = vec![("", vec![])];
    for (at, word) in words.iter().enumerate() {
        if CONJUNCTIONS.contains(word) {
            parts.push((*word, vec![]));
            continue;
        }
        // `create_post_send_message`: a second verb, when either is about a post.
        let part: &[&str] = match parts.last() { Some((_, part)) => part, None => &[] };
        let is_next = is_maker(word) && !matches!(*word, "post" | "share" | "quote")
            && part.len() > 1 && part.iter().any(is_maker) && !part.iter().any(|word| PREPOSITIONS.contains(word))
            && (names_post(part) || names_post(&words[at..]));
        if is_next { parts.push(("", vec![])); }
        if let Some((_, part)) = parts.last_mut() { part.push(*word); }
    }
    parts.retain(|(_, part)| !part.is_empty());
    if parts.len() < 2 { return Vec::new(); }
    let mut found = Vec::new();
    for (at, (joined_by, part)) in parts.iter().enumerate() {
        let [word] = part.as_slice() else {
            found.push(part.join(" "));
            continue;
        };
        let before = at.checked_sub(1).map(|at| &parts[at].1).filter(|part| part.len() > 1);
        let after = parts.get(at + 1).filter(|(_, part)| part.len() > 1);
        // `search_and_post`. But in `reply_to_comment_or_post` it is a thing,
        // and in `post_or_update_comment` it is about the comment.
        let shares_object = after.is_some_and(|(joined_by, part)| *joined_by == "or" && !is_maker(&part[0]));
        let is_verb = matches!(*word, "post" | "share" | "publish" | "tweet" | "retweet" | "repost" | "crosspost" | "toot");
        if is_verb && !shares_object && (before.is_none() || *joined_by != "or") { found.push((*word).to_string()); }
        match (before, after) {
            // `create_comment_or_post` creates a post.
            (Some(before), _) if !is_maker(word) || holds(&POSTS, word) => {
                found.push(format!("{} {word}", before[..before.len() - 1].join(" ")));
            }
            // `create_or_update_comment` creates a comment.
            (_, Some((_, after))) if is_maker(word) => found.push(format!("{word} {}", after.join(" "))),
            _ => {}
        }
    }
    found
}

/// [`names_a_post`] for a name read as one operation.
fn operation_posts(server: &str, tool: &str) -> bool {
    let parts = word_parts(tool);
    let words: Vec<&str> = parts.iter().map(String::as_str).collect();
    let has = |words: &[&str], things: &[&str]| words.iter().any(|word| holds(things, word));
    let several = any_of(&parts, &CONJUNCTIONS);
    // `create_post_with_replies` is a post, whatever comes with it.
    let main = words.split(|word| *word == "with").next().unwrap_or_default();
    if has(main, &NEVER_PUBLIC) || (!several && words.iter().any(|word| LOOK_WORDS.contains(word))) { return false; }
    if words.iter().any(|word| matches!(*word, "publish" | "publishes" | "publishing")) { return true; }
    let about = words.split(|word| matches!(*word, "with" | "from" | "in" | "by" | "using" | "for")).next().unwrap_or_default();
    if has(about, &NOT_A_POST) { return false; }
    if words.iter().any(|word| GLUED_POSTS.contains(word)) { return true; }
    let made = |things: &[&str], makers: &[&str]| words.iter().enumerate()
        .any(|(at, word)| holds(things, word) && words[..at].iter().any(|before| makers.contains(before)));
    if made(&POSTS, &POST_MAKERS) || made(&SHARED, &["post", "share"]) { return true; }
    let app = word_parts(server);
    // `tweet_text`, `post_to_x`: the verb leads, after the network's name.
    let first = words.iter().find(|word| !is_network(&app, word));
    matches!(first, Some(&("tweet" | "retweet" | "repost" | "crosspost" | "toot")))
        || (matches!(first, Some(&("post" | "share"))) && words.iter().any(|word| is_network(&app, word)))
}

#[cfg(test)]
#[path = "tool_name_tests.rs"]
mod tests;
