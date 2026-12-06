//! The transcript of a chat the composer mentions (`lib/conversation-transcript.ts`
//! `readConversationTranscript`), with the switch chain it belongs to
//! (`lib/session-chain.ts` `projectScopedMembers`).
//!
//! The read is split in two so the app can fetch what the store lacks: [`plan`] says whether
//! the live store already answers, or which members' durable tails to read; [`assemble`]
//! joins the members' turns once those reads are back.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use super::State;
use super::splice::SPLICE_PREFIX;
use super::types::{ChatMessage, Object};

/// How many records a durable tail read asks for (`TRANSCRIPT_TAIL_LIMIT`).
pub const TRANSCRIPT_TAIL_LIMIT: usize = 200;

/// A member's durable tail: `(messages, toolCalls)`.
pub type Records = (Vec<ChatMessage>, Vec<Object>);

/// A transcript to summarise; `partial` when a chain member could not be read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Transcript {
    pub messages: Vec<ChatMessage>,
    pub tools: Vec<Object>,
    pub partial: bool,
}

/// What the store can say about a mentioned chat now.
#[derive(Clone, Debug, PartialEq)]
pub enum Plan {
    /// The loaded transcript covers the whole chain (what of it a context can use).
    Loaded(Transcript),
    /// The chain's members, oldest first; `read` are those whose turns the store lacks and
    /// whose durable tails must be read. `loaded` holds the others' own turns as they were at
    /// plan time, as far as a context uses them: a member that starts replaying before the
    /// reads are back keeps them.
    Read { members: Vec<String>, read: Vec<String>, loaded: BTreeMap<String, Transcript> },
}

fn text<'a>(entry: &'a Object, key: &str) -> Option<&'a str> {
    entry.get(key).and_then(Value::as_str)
}

/// `sessionChainIndex` over `entries`: each source's winning continuer (the one created
/// last, then the larger id), and the members of any cycle.
struct Chain<'a> {
    by_id: BTreeMap<&'a str, &'a Object>,
    continuer: BTreeMap<&'a str, &'a str>,
    cycle: BTreeSet<&'a str>,
}

fn created(entry: &Object) -> f64 {
    entry.get("createdAt").and_then(Value::as_f64).unwrap_or(0.0)
}

impl<'a> Chain<'a> {
    fn new(entries: &[&'a Object]) -> Self {
        let by_id: BTreeMap<&str, &Object> = entries.iter().filter_map(|e| Some((text(e, "id")?, *e))).collect();
        let mut continuer: BTreeMap<&str, &str> = BTreeMap::new();
        for entry in entries {
            let (Some(id), Some(source)) = (text(entry, "id"), text(entry, "continuedFrom")) else { continue };
            if source == id || !by_id.contains_key(source) {
                continue;
            }
            let wins = match continuer.get(source).map(|old| (*old, by_id[old])) {
                None => true,
                Some((old_id, old)) => created(entry) > created(old) || (created(entry) == created(old) && id > old_id),
            };
            if wins {
                continuer.insert(source, id);
            }
        }
        // Cycle detection on the continuer graph: only nodes on the current path close a loop.
        let mut cycle = BTreeSet::new();
        let mut state: BTreeMap<&str, u8> = BTreeMap::new();
        for id in by_id.keys() {
            if state.contains_key(id) {
                continue;
            }
            let mut path = Vec::new();
            let mut current = Some(*id);
            while let Some(at) = current.filter(|at| !state.contains_key(at)) {
                state.insert(at, 1);
                path.push(at);
                current = continuer.get(at).copied();
            }
            if let Some(at) = current.filter(|at| state.get(at) == Some(&1)) {
                let from = path.iter().position(|p| *p == at).unwrap_or(0);
                cycle.extend(path[from..].iter().copied());
            }
            for node in path {
                state.insert(node, 2);
            }
        }
        Chain { by_id, continuer, cycle }
    }

    fn members(&self, id: &'a str) -> Vec<String> {
        if !self.by_id.contains_key(id) {
            return vec![id.to_owned()];
        }
        let mut ancestors = Vec::new();
        let mut seen = BTreeSet::from([id]);
        let mut current = id;
        while let Some(source) = self.by_id.get(current).and_then(|e| text(e, "continuedFrom")) {
            if source == current
                || seen.contains(source)
                || !self.by_id.contains_key(source)
                || self.cycle.contains(source)
                || self.continuer.get(source) != Some(&current)
            {
                break;
            }
            ancestors.insert(0, source);
            seen.insert(source);
            current = source;
        }
        let mut out: Vec<String> = ancestors.into_iter().map(str::to_owned).collect();
        out.push(id.to_owned());
        let mut current = id;
        while let Some(next) = self.continuer.get(current).copied() {
            if seen.contains(next) || self.cycle.contains(next) {
                break;
            }
            out.push(next.to_owned());
            seen.insert(next);
            current = next;
        }
        out
    }
}

/// `projectScopedMembers`: `id`'s switch chain among its own project's Troupe-made chats,
/// oldest first. An edge into another project is never followed.
pub fn project_scoped_members(index: &[Object], id: &str) -> Vec<String> {
    let project = index.iter().find(|e| text(e, "id") == Some(id)).map(|e| e.get("projectId"));
    let scoped: Vec<&Object> = index
        .iter()
        .filter(|e| project.is_some_and(|p| e.get("projectId") == p) && e.get("discovered") != Some(&Value::Bool(true)))
        .collect();
    Chain::new(&scoped).members(id)
}

fn replaying(state: &State, id: &str) -> bool {
    state.sessions.get(id).is_some_and(|s| s.replaying().is_some())
}

/// What of a chat's turns its mentioned-chat context can still use, copied
/// ([`conversation_context_snapshot`](super::handoff::conversation_context_snapshot)): a
/// snapshot held while reads are out stays bounded however long the chat is.
fn context_snapshot(messages: &[&ChatMessage], tools: &[&Object]) -> Transcript {
    let (messages, tools) = super::handoff::conversation_context_snapshot(messages, tools);
    Transcript { messages, tools, partial: false }
}

/// `ownTurns`: a member's own turns from the live store, splice bands stripped, as far as a
/// context uses them. An empty or replaying list is not its history.
fn own_turns(state: &State, id: &str) -> Option<Transcript> {
    let loaded = state.messages.get(id).filter(|m| !m.is_empty())?;
    if replaying(state, id) {
        return None;
    }
    let tools = state.tool_calls.get(id).map(Vec::as_slice).unwrap_or_default();
    let messages: Vec<&ChatMessage> = loaded.iter().filter(|m| !m.id.starts_with(SPLICE_PREFIX)).collect();
    let tools: Vec<&Object> = tools
        .iter()
        .filter(|t| !t.get("toolCallId").and_then(Value::as_str).is_some_and(|i| i.starts_with(SPLICE_PREFIX)))
        .collect();
    Some(context_snapshot(&messages, &tools))
}

/// The first half of `readConversationTranscript`: the loaded transcript when its splice
/// provably covers every ancestor, else the members and which of them to read.
pub fn plan(state: &State, id: &str) -> Plan {
    let members = project_scoped_members(&state.session_index, id);
    // An empty live list (a cleared or failed reopen) is not the chat's history: read it.
    if let Some(loaded) = state.messages.get(id).filter(|m| !m.is_empty() && !replaying(state, id)) {
        // A live switch re-splices the previous target's list, so an earlier hop's band nests
        // (`switch-splice:B:switch-splice:A:<id>`).
        let covers = members.iter().filter(|m| *m != id).all(|ancestor| {
            let band = format!("{ancestor}:");
            loaded.iter().any(|m| m.id.split(SPLICE_PREFIX).skip(1).any(|b| b.starts_with(&band)))
        });
        if covers {
            let tools = state.tool_calls.get(id).map(Vec::as_slice).unwrap_or_default();
            return Plan::Loaded(context_snapshot(&loaded.iter().collect::<Vec<_>>(), &tools.iter().collect::<Vec<_>>()));
        }
    } else if members.len() == 1 {
        return Plan::Read { read: members.clone(), members, loaded: BTreeMap::new() };
    }
    let mut read = Vec::new();
    let mut loaded = BTreeMap::new();
    for member in &members {
        match own_turns(state, member) {
            Some(turns) => {
                loaded.insert(member.clone(), turns);
            }
            None => read.push(member.clone()),
        }
    }
    Plan::Read { members, read, loaded }
}

/// A `SessionPayload`'s records: `(messages, toolCalls)`, `None` when it has none to give.
pub fn payload_records(payload: &Value) -> Option<Records> {
    if payload.is_null() {
        return None;
    }
    let messages = serde_json::from_value(payload.get("messages")?.clone()).ok()?;
    let tools = match payload.get("toolCalls") {
        Some(Value::Array(calls)) => calls.iter().filter_map(|c| c.as_object().cloned()).collect(),
        _ => Vec::new(),
    };
    Some((messages, tools))
}

/// The second half: each member's own turns (the plan's snapshot, moved in, else a copy of its
/// read tail, which another mentioned chain may share; `None` when unreadable), re-stamped into increasing seq bands so the chain keeps its order. `None`
/// when no member could be read. The live store is not consulted for turns: a member loaded
/// at plan time may be replaying by now.
pub fn assemble(
    state: &State,
    members: &[String],
    mut loaded: BTreeMap<String, Transcript>,
    reads: &BTreeMap<String, Option<Records>>,
) -> Option<Transcript> {
    if members.len() == 1 {
        let (messages, tools) = reads.get(&members[0]).cloned().flatten()?;
        return Some(Transcript { messages, tools, partial: false });
    }
    let parts: Vec<Option<Transcript>> = members
        .iter()
        .map(|m| {
            loaded.remove(m).or_else(|| {
                reads.get(m).cloned().flatten().map(|(messages, tools)| Transcript { messages, tools, partial: false })
            })
        })
        .collect();
    if parts.iter().all(Option::is_none) {
        return None;
    }
    let last_seq = |id: &str| {
        state
            .session_index
            .iter()
            .find(|e| text(e, "id") == Some(id))
            .and_then(|e| e.get("lastSeq"))
            .and_then(Value::as_f64)
            .unwrap_or(0.0)
    };
    let mut out = Transcript::default();
    let mut offset = 0.0;
    for (member, part) in members.iter().zip(parts) {
        let Some(part) = part else {
            out.partial = true;
            continue;
        };
        let mut span = last_seq(member).max(1.0);
        for mut message in part.messages {
            let seq = message.seq.unwrap_or(0.0);
            span = span.max(seq);
            message.seq = Some(offset + seq);
            out.messages.push(message);
        }
        for mut call in part.tools {
            let seq = call.get("seq").and_then(Value::as_f64).unwrap_or(0.0);
            span = span.max(seq);
            call.insert("seq".into(), Value::from(offset + seq));
            out.tools.push(call);
        }
        offset += span;
    }
    Some(out)
}

/// `agentNameOf`: the name of the agent config the chat's index row names.
pub fn agent_name_of(state: &State, id: &str) -> Option<String> {
    let config = state.session_index.iter().find(|e| text(e, "id") == Some(id)).and_then(|e| text(e, "agentConfigId"))?;
    state
        .agent_configs
        .iter()
        .find(|c| text(c, "id") == Some(config))
        .and_then(|c| text(c, "name"))
        .map(str::to_owned)
}
