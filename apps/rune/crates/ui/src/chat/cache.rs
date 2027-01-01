//! What the transcript keeps across commits: each session's row list until its messages, tool
//! calls or switches are written ([`model::acp::revised::Revised`]), and each message's stamp,
//! the digest a cached row's version takes in place of the message.

use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

use model::acp;
use model::acp::types::{ChatMessage, Role};
use serde_json::Value;

use super::timeline::Row;

/// Sessions whose rows and stamps are kept before the tables start over.
const SESSIONS: usize = 32;

/// What a session's row list was derived from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Source {
    messages: u64,
    tools: u64,
    switches: u64,
    form: Form,
}

/// What a session's row list is besides its lists: whether its turn runs, whether it has the
/// worktree card, whether it is Simple's, and the digest of the runs it folds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct Form {
    pub active: bool,
    pub worktree: bool,
    pub simple: bool,
    pub folds: u64,
}

/// A session's rows, the timeline ids its enter tracking reads, and the version the virtual
/// list takes for their keys.
#[derive(Clone)]
pub(super) struct Listed {
    pub rows: Rc<Vec<Row>>,
    pub enter: Rc<Vec<String>>,
    pub version: u64,
}

struct Stamps {
    rev: u64,
    by_index: Vec<Option<u64>>,
}

thread_local! {
    static LISTS: RefCell<HashMap<String, (Source, Listed)>> = RefCell::new(HashMap::new());
    static STAMPS: RefCell<HashMap<String, Stamps>> = RefCell::new(HashMap::new());
}

/// The rows of `session` in `state`, from the last commit while the transcript maps and the
/// `form` are as they were; else `rows` and `enter` derive them again.
pub(super) fn listed(
    state: &acp::State,
    session: &str,
    form: Form,
    rows: impl FnOnce() -> Vec<Row>,
    enter: impl FnOnce(&[Row]) -> Vec<String>,
) -> Listed {
    let source = Source {
        messages: state.messages.rev(),
        tools: state.tool_calls.rev(),
        switches: state.agent_switches.rev(),
        form,
    };
    let held = LISTS.with_borrow(|lists| lists.get(session).filter(|(from, _)| *from == source).map(|(_, listed)| listed.clone()));
    held.unwrap_or_else(|| {
        let rows = rows();
        let enter = Rc::new(enter(rows.as_slice()));
        // The version follows the keys alone: a streaming token rewrites a row, not the list's
        // keys, so layout does not read them again for it.
        let keys: Vec<&str> = rows.iter().map(|r| r.key.as_str()).collect();
        let version = crate::markdown::probe::hash_of(&(session, keys));
        let listed = Listed { rows: Rc::new(rows), enter, version };
        LISTS.with_borrow_mut(|lists| {
            if lists.len() >= SESSIONS && !lists.contains_key(session) {
                lists.clear();
            }
            lists.insert(session.to_owned(), (source, listed.clone()));
        });
        listed
    })
}

/// The digest of what a row draws from message `index` of `session`: kept until the messages
/// are written, so a commit that touched no message hashes no text.
pub(super) fn message_stamp(state: &acp::State, session: &str, index: usize, message: &ChatMessage) -> u64 {
    let rev = state.messages.rev();
    let held = STAMPS.with_borrow(|stamps| {
        stamps.get(session).filter(|s| s.rev == rev).and_then(|s| s.by_index.get(index).copied().flatten())
    });
    if let Some(stamp) = held {
        return stamp;
    }
    let stamp = digest(message);
    STAMPS.with_borrow_mut(|stamps| {
        if stamps.len() >= SESSIONS && !stamps.contains_key(session) {
            stamps.clear();
        }
        let entry = stamps.entry(session.to_owned()).or_insert_with(|| Stamps { rev, by_index: Vec::new() });
        if entry.rev != rev {
            *entry = Stamps { rev, by_index: Vec::new() };
        }
        if entry.by_index.len() <= index {
            entry.by_index.resize(index + 1, None);
        }
        entry.by_index[index] = Some(stamp);
    });
    stamp
}

fn digest(message: &ChatMessage) -> u64 {
    let mut h = DefaultHasher::new();
    message.id.hash(&mut h);
    let role: u8 = match message.role {
        Role::User => 0,
        Role::Agent => 1,
        Role::Thought => 2,
    };
    (role, message.streaming).hash(&mut h);
    message.blocks.len().hash(&mut h);
    for block in &message.blocks {
        hash_value(block, &mut h);
    }
    message.rest.len().hash(&mut h);
    for (key, value) in &message.rest {
        key.hash(&mut h);
        hash_value(value, &mut h);
    }
    h.finish()
}

fn hash_value(value: &Value, h: &mut impl Hasher) {
    match value {
        Value::Null => 0u8.hash(h),
        Value::Bool(b) => (1u8, b).hash(h),
        Value::Number(n) => (2u8, n.as_u64(), n.as_i64(), n.as_f64().map(f64::to_bits)).hash(h),
        Value::String(s) => (3u8, s).hash(h),
        Value::Array(items) => {
            (4u8, items.len()).hash(h);
            for item in items {
                hash_value(item, h);
            }
        }
        Value::Object(fields) => {
            (5u8, fields.len()).hash(h);
            for (key, field) in fields {
                key.hash(h);
                hash_value(field, h);
            }
        }
    }
}
