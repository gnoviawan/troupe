//! A conversation's sessions: the switch chain an in-chat agent switch builds
//! with `continuedFrom` edges in the session index (`lib/session-chain.ts`),
//! and the set deleting a chat removes (`conversationDeleteIds`).

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use super::State;
use super::types::Object;

fn id_of(entry: &Object) -> Option<&str> {
    entry.get("id").and_then(Value::as_str)
}

/// One session of a switch chain: its id, its truthy `continuedFrom` and its `createdAt`.
#[derive(Clone, Copy, Debug)]
pub struct ChainNode<'a> {
    pub id: &'a str,
    /// A non-empty `continuedFrom`.
    pub source: Option<&'a str>,
    pub created_at: Option<f64>,
}

impl<'a> ChainNode<'a> {
    /// The node of an index entry; None for an entry with no id.
    fn of(entry: &'a Object) -> Option<Self> {
        Some(Self {
            id: id_of(entry)?,
            source: entry.get("continuedFrom").and_then(Value::as_str).filter(|source| !source.is_empty()),
            created_at: entry.get("createdAt").and_then(Value::as_f64),
        })
    }
}

/// `sessionChainIndex`: the entries by id, the winning continuer per source
/// and the members of any cycle.
struct ChainIndex<'a> {
    by_id: BTreeMap<&'a str, ChainNode<'a>>,
    continuer_of: BTreeMap<&'a str, &'a str>,
    cycle_members: BTreeSet<&'a str>,
}

impl<'a> ChainIndex<'a> {
    fn new(nodes: &[ChainNode<'a>]) -> Self {
        let by_id: BTreeMap<&str, ChainNode<'a>> = nodes.iter().map(|node| (node.id, *node)).collect();
        let mut continuer_of: BTreeMap<&str, ChainNode<'a>> = BTreeMap::new();
        for node in nodes {
            let Some(source) = node.source else {
                continue;
            };
            if source == node.id || !by_id.contains_key(source) {
                continue;
            }
            // On a fork the continuer created last wins, the id breaking a tie.
            let wins = continuer_of.get(source).is_none_or(|existing| {
                match (node.created_at, existing.created_at) {
                    (Some(a), Some(b)) if a > b => true,
                    (a, b) if a == b => node.id > existing.id,
                    _ => false,
                }
            });
            if wins {
                continuer_of.insert(source, *node);
            }
        }
        let continuer_of: BTreeMap<&str, &str> = continuer_of.into_iter().map(|(source, node)| (source, node.id)).collect();
        // Only a node still on the current path can close a loop.
        let mut cycle_members = BTreeSet::new();
        let mut done: BTreeMap<&str, bool> = BTreeMap::new();
        for start in nodes.iter().map(|node| node.id) {
            if done.contains_key(start) {
                continue;
            }
            let mut path = Vec::new();
            let mut current = Some(start);
            while let Some(node) = current.filter(|node| !done.contains_key(node)) {
                done.insert(node, false);
                path.push(node);
                current = continuer_of.get(node).copied();
            }
            if let Some(node) = current
                && done.get(node) == Some(&false)
                && let Some(at) = path.iter().position(|member| *member == node)
            {
                cycle_members.extend(path[at..].iter().copied());
            }
            for node in path {
                done.insert(node, true);
            }
        }
        Self {
            by_id,
            continuer_of,
            cycle_members,
        }
    }

    /// `ancestorsOf`, oldest first, over the edges the continuer map kept.
    fn ancestors(&self, id: &'a str) -> Vec<&'a str> {
        let mut ancestors = Vec::new();
        let mut seen = BTreeSet::from([id]);
        let mut current = id;
        while let Some((&source, _)) = self
            .by_id
            .get(current)
            .and_then(|node| node.source)
            .and_then(|source| self.by_id.get_key_value(source))
        {
            if source == current
                || seen.contains(source)
                || self.cycle_members.contains(source)
                || self.continuer_of.get(source) != Some(&current)
            {
                break;
            }
            ancestors.insert(0, source);
            seen.insert(source);
            current = source;
        }
        ancestors
    }

    /// `descendantsOf`, from `id` towards the newest member.
    fn descendants(&self, id: &'a str) -> Vec<&'a str> {
        let mut descendants = Vec::new();
        let mut seen = BTreeSet::from([id]);
        let mut current = id;
        while let Some(&next) = self.continuer_of.get(current) {
            if seen.contains(next) || self.cycle_members.contains(next) {
                break;
            }
            descendants.push(next);
            seen.insert(next);
            current = next;
        }
        descendants
    }

    /// `membersOf`: the chain oldest to newest; `[id]` for an unknown id.
    fn members(&self, id: &str) -> Vec<String> {
        let Some((&id, _)) = self.by_id.get_key_value(id) else {
            return vec![id.to_owned()];
        };
        self.ancestors(id)
            .into_iter()
            .chain([id])
            .chain(self.descendants(id))
            .map(str::to_owned)
            .collect()
    }
}

/// `foldEntries`' rows: each entry the fold keeps, in input order, with its chain oldest
/// first (its ancestors, then itself). A session a continuer absorbs gets no row of its own;
/// a cycle member keeps its row and absorbs nobody.
#[must_use]
pub fn fold_rows(entries: &[Object]) -> Vec<Vec<String>> {
    let nodes: Vec<ChainNode<'_>> = entries.iter().filter_map(ChainNode::of).collect();
    fold_nodes(&nodes).into_iter().map(|chain| chain.into_iter().map(str::to_owned).collect()).collect()
}

/// [`fold_rows`] over typed nodes.
#[must_use]
pub fn fold_nodes<'a>(nodes: &[ChainNode<'a>]) -> Vec<Vec<&'a str>> {
    let ix = ChainIndex::new(nodes);
    nodes
        .iter()
        .map(|node| node.id)
        .filter(|id| {
            ix.cycle_members.contains(id)
                || ix.continuer_of.get(id).is_none_or(|next| ix.cycle_members.contains(next))
        })
        .map(|id| ix.ancestors(id).into_iter().chain([id]).collect())
        .collect()
}

/// `projectScopedMembers`: the chain among the project's own Troupe-created
/// sessions, so an edge into another project is never followed.
pub(crate) fn project_scoped_members(entries: &[Object], id: &str) -> Vec<String> {
    let project = entries
        .iter()
        .find(|entry| id_of(entry) == Some(id))
        .and_then(|entry| entry.get("projectId"));
    let scoped: Vec<ChainNode<'_>> = entries
        .iter()
        .filter(|entry| entry.get("projectId") == project)
        .filter(|entry| entry.get("discovered") != Some(&Value::Bool(true)))
        .filter_map(ChainNode::of)
        .collect();
    ChainIndex::new(&scoped).members(id)
}

/// A row's project; a quick or older chat's empty id and the host's sentinel both name none.
fn project_of(entry: &Object) -> &str {
    let project = entry.get("projectId").and_then(Value::as_str).unwrap_or_default();
    if project == crate::chats::UNASSIGNED_PROJECT { "" } else { project }
}

impl State {
    /// The live switches of this run: the new session and the one it continues.
    pub fn live_switches(&self) -> impl Iterator<Item = (&str, &str)> {
        self.book.switch.live_sources.iter().map(|(target, (source, _))| (target.as_str(), source.as_str()))
    }

    /// `conversationMemberIds`: the sessions of `id`'s conversation, oldest first, among its
    /// own project's. The index names the chats opened here and `listed` the host's; a live
    /// switch links its two sessions before any row carries the edge.
    #[must_use]
    pub fn conversation_member_ids(&self, id: &str, listed: &[Object]) -> Vec<String> {
        let mut rows: BTreeMap<&str, (ChainNode<'_>, &str)> = BTreeMap::new();
        for entry in self.session_index.iter().chain(listed) {
            let Some(node) = ChainNode::of(entry) else { continue };
            let row = rows.entry(node.id).or_insert((node, ""));
            row.0.source = row.0.source.or(node.source);
            row.0.created_at = row.0.created_at.or(node.created_at);
            if row.1.is_empty() {
                row.1 = project_of(entry);
            }
        }
        let projects: BTreeMap<&str, &str> = rows.iter().map(|(id, row)| (*id, row.1)).collect();
        let mut nodes: BTreeMap<&str, ChainNode<'_>> = rows.into_iter().map(|(id, row)| (id, row.0)).collect();
        for node in nodes.values_mut() {
            node.source = node.source.filter(|source| projects.get(source) == projects.get(node.id));
        }
        for (target, source) in self.live_switches() {
            for id in [target, source] {
                nodes.entry(id).or_insert(ChainNode { id, source: None, created_at: None });
            }
            if let Some(node) = nodes.get_mut(target) {
                node.source = Some(source);
            }
        }
        let nodes: Vec<ChainNode<'_>> = nodes.into_values().collect();
        ChainIndex::new(&nodes).members(id)
    }

    /// `conversationDeleteIds`: every session deleting `id`'s chat removes,
    /// its project-scoped chain plus the target of any live switch out of a
    /// member whose index edge has not landed yet. Read at confirm time.
    #[must_use]
    pub fn conversation_delete_ids(&self, id: &str) -> Vec<String> {
        let mut members = project_scoped_members(&self.session_index, id);
        // React walks its links in the order they were made, so a hop out of a target added
        // earlier in the pass is caught; links here are keyed by target, so repeat until no
        // pass adds one.
        loop {
            let before = members.len();
            for (target, (source, _)) in &self.book.switch.live_sources {
                if members.contains(source) && !members.contains(target) {
                    members.push(target.clone());
                }
            }
            if members.len() == before {
                return members;
            }
        }
    }
}

/// One row of the host's chat list (`list_persisted_sessions`) as a session index row: the
/// host's row with every field it has, `id` set to its session id, and the defaults
/// `fromPersistedSessionSummary` applies (`agentId` from `runtimeAgentId` or empty, the
/// `config:` namespace as `agentConfigId`, the untitled title, an empty `projectId`,
/// `discovered` for an empty log, `kind` only for a quick or crew chat). None for a row with no id.
#[must_use]
pub fn index_entry_from_summary(row: &Value) -> Option<Object> {
    let mut entry = row.as_object()?.clone();
    let id = entry.get("sessionId").and_then(Value::as_str)?.to_owned();
    entry.insert("id".into(), Value::String(id));
    let text = |entry: &Object, key: &str| entry.get(key).and_then(Value::as_str).map(str::to_owned);
    if text(&entry, "agentId").is_none() {
        let agent = text(&entry, "runtimeAgentId").unwrap_or_default();
        entry.insert("agentId".into(), Value::String(agent));
    }
    if !entry.contains_key("agentConfigId")
        && let Some(config) = text(&entry, "stableAgentNamespace").and_then(|ns| ns.strip_prefix("config:").map(str::to_owned))
    {
        entry.insert("agentConfigId".into(), Value::String(config));
    }
    if text(&entry, "title").is_none() {
        entry.insert("title".into(), Value::String(crate::chats::UNTITLED_HOST_TITLE.to_owned()));
    }
    if text(&entry, "projectId").is_none() {
        entry.insert("projectId".into(), Value::String(String::new()));
    }
    if !entry.get("discovered").is_some_and(Value::is_boolean) {
        let empty = ["messageCount", "toolCount", "lastSeq"].iter().all(|key| entry.get(*key).and_then(Value::as_f64) == Some(0.0));
        entry.insert("discovered".into(), Value::Bool(empty));
    }
    if !matches!(entry.get("kind").and_then(Value::as_str), Some("quick" | "crew")) {
        entry.remove("kind");
    }
    Some(entry)
}

impl State {
    /// The host's chat list as index rows (React's index is built from that list): a row the
    /// index has gains only the fields it lacks, and a chat never opened here is added, so a
    /// delete resolves its whole conversation and its agent.
    pub fn adopt_listed_index(&mut self, rows: &[Object]) {
        for row in rows {
            let Some(id) = id_of(row) else { continue };
            match self.session_index.iter_mut().find(|entry| id_of(entry) == Some(id)) {
                Some(entry) => {
                    for (key, value) in row {
                        let empty = entry.get(key).is_none_or(|v| v.is_null() || v.as_str() == Some(""));
                        if empty {
                            entry.insert(key.clone(), value.clone());
                        }
                    }
                }
                None => self.session_index.push(row.clone()),
            }
        }
    }
}
