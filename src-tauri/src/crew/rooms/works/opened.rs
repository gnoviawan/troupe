//! Which web addresses the tools of a member really took or gave: the proof of
//! a link that the member names for a part of a job.
//!
//! The host opens no address itself. It reads the tool calls of the members'
//! chats as they pass, whole, and keeps a number for each address of a call
//! that worked. Only in memory: after a restart a link is "not checked", which
//! is what every link is that no tool was seen with. AIs tell of their tools
//! unevenly, so that never means that a link is wrong.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};

use parking_lot::Mutex;
use serde_json::Value;

use crate::acp::events;
use crate::crew::store::now_ms;
use crate::web::sink::AcpEvent;

/// Addresses kept of one chat. The older half goes when there are more.
const MAX_ADDRESSES: usize = 5_000;
/// Tool calls followed in one turn.
const MAX_CALLS: usize = 500;
/// Bytes read of what one event of a tool says.
const MAX_READ: usize = 4 * 1024 * 1024;

#[derive(Default)]
pub struct Opened {
    chats: Mutex<HashMap<String, Chat>>,
}

#[derive(Default)]
struct Chat {
    /// The calls of the running turn, by their id.
    calls: HashMap<String, Call>,
    /// When a tool last took or gave the address with this number.
    addresses: HashMap<u64, u64>,
}

#[derive(Default)]
struct Call {
    kind: String,
    /// An app's tool. Some agents say of those too that they run a command.
    is_app: bool,
    /// A tool of the host's own server that repeats what an AI wrote.
    repeats: bool,
    is_completed: bool,
    took: HashSet<u64>,
    gave: HashSet<u64>,
}

impl Opened {
    /// Hears `event` of `chat`. Asks `is_members` only about a tool's.
    pub fn hears(&self, chat: &str, event: &AcpEvent, is_members: impl FnOnce() -> bool) {
        let (tool, begins) = match event.type_ {
            events::EVENT_TOOL_CALL => (&event.payload["toolCall"], true),
            events::EVENT_TOOL_CALL_UPDATE => (&event.payload["update"], false),
            events::EVENT_PROMPT_COMPLETE | events::EVENT_SESSION_CLOSED => {
                if let Some(chat) = self.chats.lock().get_mut(chat) {
                    chat.calls.clear();
                }
                return;
            }
            _ => return,
        };
        if is_members() {
            self.hears_tool(chat, tool, begins, now_ms());
        }
    }

    /// Whether a tool of `chat` took or gave `address` ([`addresses`]) at
    /// `since` or later.
    pub fn has(&self, chat: &str, address: &str, since: u64) -> bool {
        let chats = self.chats.lock();
        let addresses = chats.get(chat).map(|chat| &chat.addresses);
        addresses
            .and_then(|addresses| addresses.get(&number(address)))
            .is_some_and(|at| *at >= since)
    }

    pub(super) fn hears_tool(&self, chat: &str, tool: &Value, begins: bool, now: u64) {
        let Some(id) = tool["toolCallId"].as_str() else {
            return;
        };
        // Read before the lock: an answer can be a whole page.
        let (took, gave) = (taken(&tool["rawInput"]), given(tool));
        let mut chats = self.chats.lock();
        let chat = chats.entry(chat.to_string()).or_default();
        if !chat.calls.contains_key(id) && chat.calls.len() >= MAX_CALLS {
            chat.calls.retain(|_, call| !call.is_completed);
        }
        let call = chat.calls.entry(id.to_string()).or_default();
        match tool["kind"].as_str() {
            Some(kind) => call.kind = kind.to_string(),
            // A call says no kind when it is none of the known ones. An update
            // says none when that did not change.
            None if begins => call.kind = "other".to_string(),
            None => {}
        }
        call.is_app |= tool["rawInput"]["server"].is_string();
        call.repeats |= repeats(tool, &call.kind);
        if tool["rawInput"].is_object() {
            call.took = took;
        }
        call.gave.extend(gave);
        match tool["status"].as_str() {
            Some("completed") => call.is_completed = true,
            Some("failed") => call.is_completed = false,
            _ => {}
        }
        if !call.is_completed || call.repeats {
            return;
        }
        let gives_pages = matches!(call.kind.as_str(), "fetch" | "search" | "other");
        let gave = std::mem::take(&mut call.gave);
        let gave = gave.into_iter().filter(|_| gives_pages || call.is_app);
        let seen = call.took.iter().copied().chain(gave);
        chat.addresses.extend(seen.map(|address| (address, now)));
        if chat.addresses.len() > MAX_ADDRESSES {
            let by_age = chat.addresses.iter().map(|(address, at)| (*at, *address));
            let mut by_age: Vec<(u64, u64)> = by_age.collect();
            let old = by_age.len() - MAX_ADDRESSES / 2;
            by_age.select_nth_unstable(old);
            for (_, address) in &by_age[..old] {
                chat.addresses.remove(address);
            }
        }
    }
}

fn number(address: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    address.hash(&mut hasher);
    hasher.finish()
}

fn numbers(text: &str) -> impl Iterator<Item = u64> {
    addresses(text).into_iter().map(|address| number(&address))
}

/// What `tool` is called, in all the places where an agent may say it.
pub(in crate::crew) fn names_of<'a>(tool: &'a Value, kind: &str) -> Vec<&'a str> {
    let input = &tool["rawInput"];
    let names = [
        // The title of a page that is opened is no name.
        tool["title"].as_str().filter(|_| kind == "other"),
        tool.pointer("/_meta/claudeCode/toolName")
            .and_then(Value::as_str),
        input["server"].as_str(),
        input["tool"].as_str(),
    ];
    names.into_iter().flatten().collect()
}

/// The tools of the host's own server answer with what AIs wrote, a proof of
/// the member too. Only its browser shows pages.
pub(in crate::crew) fn repeats(tool: &Value, kind: &str) -> bool {
    is_hosts_own(tool, kind) && !is_named(tool, kind, &["browser"])
}

/// Whether `tool` is one of the host's own server.
pub(in crate::crew) fn is_hosts_own(tool: &Value, kind: &str) -> bool {
    is_named(tool, kind, &["troupe", "crew_", "read_chat", "subagent_"])
}

fn is_named(tool: &Value, kind: &str, words: &[&str]) -> bool {
    let names = names_of(tool, kind).into_iter();
    let mut names = names.map(str::to_lowercase);
    names.any(|name| words.iter().any(|word| name.contains(word)))
}

/// The addresses a tool was called with: under a name that says so, or in a
/// command that opens pages. One in a text the tool writes somewhere is none.
fn taken(input: &Value) -> HashSet<u64> {
    let mut found = HashSet::new();
    let fields = [Some(input), input.get("arguments")].into_iter().flatten();
    for (name, value) in fields.filter_map(Value::as_object).flatten() {
        let name = name.to_lowercase();
        let one = name.trim_end_matches('s');
        let is_command = matches!(name.as_str(), "command" | "cmd");
        let is_address = ["url", "uri", "link", "href"]
            .iter()
            .any(|word| one.ends_with(word));
        if !is_command && !is_address {
            continue;
        }
        let mut texts = Vec::new();
        each_text(value, &mut |text| texts.push(text));
        let opens_pages = |text: &&str| {
            text.split(|c: char| !c.is_alphanumeric())
                .any(|word| matches!(word, "curl" | "wget"))
        };
        if is_address || texts.iter().any(opens_pages) {
            found.extend(texts.into_iter().flat_map(numbers));
        }
    }
    found
}

/// The addresses in what a tool answered.
fn given(tool: &Value) -> HashSet<u64> {
    let mut found = HashSet::new();
    let mut left = MAX_READ;
    for answer in [&tool["content"], &tool["rawOutput"]] {
        each_text(answer, &mut |text| {
            if text.len() <= left {
                left -= text.len();
                found.extend(numbers(text));
            }
        });
    }
    found
}

fn each_text<'a>(value: &'a Value, hear: &mut impl FnMut(&'a str)) {
    match value {
        Value::String(text) => hear(text),
        Value::Array(values) => values.iter().for_each(|value| each_text(value, hear)),
        Value::Object(values) => values.values().for_each(|value| each_text(value, hear)),
        _ => {}
    }
}

/// The web addresses in `text`, each as every way to write it comes out:
/// without `https://`, the part after `#`, and what ends the sentence.
pub fn addresses(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find("://") {
        let before = &rest.as_bytes()[..at];
        let is_web = [b"http".as_slice(), b"https"].iter().any(|scheme| {
            let start = before.len().checked_sub(scheme.len());
            start.is_some_and(|start| before[start..].eq_ignore_ascii_case(scheme))
        });
        let tail = &rest[at + 3..];
        let end = tail.find(ends_address).unwrap_or(tail.len());
        found.extend(plain(&tail[..end]).filter(|_| is_web));
        rest = &tail[end..];
    }
    found
}

fn ends_address(c: char) -> bool {
    c.is_whitespace()
        || c.is_control()
        || matches!(
            c,
            '"' | '\'' | '<' | '>' | '`' | '\\' | '|' | '{' | '}' | '^' | '[' | ']'
        )
        // The stops of scripts that put no space behind them.
        || matches!(c, '\u{3001}' | '\u{3002}' | '\u{300d}' | '\u{ff09}' | '\u{ff0c}')
}

fn plain(address: &str) -> Option<String> {
    let mut address = address.split('#').next()?;
    loop {
        let count = |c: char| address.matches(c).count();
        let closes_more = address.ends_with(')') && count(')') > count('(');
        let is_end =
            |c: char| matches!(c, '.' | ',' | ';' | ':' | '!' | '?' | '*' | '_' | '~' | '/');
        let shorter = if closes_more {
            &address[..address.len() - 1]
        } else {
            address.trim_end_matches(is_end)
        };
        if shorter.len() == address.len() {
            break;
        }
        address = shorter;
    }
    let host = address.find(['/', '?']).unwrap_or(address.len());
    let (host, rest) = address.split_at(host);
    host.contains(char::is_alphanumeric)
        .then(|| format!("{}{rest}", host.to_lowercase()))
}

#[cfg(test)]
#[path = "opened_tests.rs"]
mod tests;
