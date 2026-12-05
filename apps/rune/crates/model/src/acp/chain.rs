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

/// A truthy `continuedFrom`: a non-empty string.
fn source_of(entry: &Object) -> Option<&str> {
    entry
        .get("continuedFrom")
        .and_then(Value::as_str)
        .filter(|source| !source.is_empty())
}

/// `sessionChainIndex`: the entries by id, the winning continuer per source
/// and the members of any cycle.
struct ChainIndex<'a> {
    by_id: BTreeMap<&'a str, &'a Object>,
    continuer_of: BTreeMap<&'a str, &'a str>,
    cycle_members: BTreeSet<&'a str>,
}

impl<'a> ChainIndex<'a> {
    fn new(entries: &[&'a Object]) -> Self {
        let by_id: BTreeMap<&str, &Object> = entries
            .iter()
            .filter_map(|entry| id_of(entry).map(|id| (id, *entry)))
            .collect();
        let mut continuer_of: BTreeMap<&str, &Object> = BTreeMap::new();
        for entry in entries {
            let (Some(id), Some(source)) = (id_of(entry), source_of(entry)) else {
                continue;
            };
            if source == id || !by_id.contains_key(source) {
                continue;
            }
            // On a fork the continuer created last wins, the id breaking a tie.
            let wins = continuer_of.get(source).is_none_or(|existing| {
                let (mine, theirs) = (created_at(entry), created_at(existing));
                match (mine, theirs) {
                    (Some(a), Some(b)) if a > b => true,
                    (a, b) if a == b => id_of(existing).is_some_and(|other| id > other),
                    _ => false,
                }
            });
            if wins {
                continuer_of.insert(source, entry);
            }
        }
        let continuer_of: BTreeMap<&str, &str> = continuer_of
            .into_iter()
            .filter_map(|(source, entry)| id_of(entry).map(|id| (source, id)))
            .collect();
        // Only a node still on the current path can close a loop.
        let mut cycle_members = BTreeSet::new();
        let mut done: BTreeMap<&str, bool> = BTreeMap::new();
        for entry in entries {
            let Some(start) = id_of(entry) else { continue };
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
            .and_then(|entry| source_of(entry))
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

fn created_at(entry: &Object) -> Option<f64> {
    entry.get("createdAt").and_then(Value::as_f64)
}

/// `projectScopedMembers`: the chain among the project's own Troupe-created
/// sessions, so an edge into another project is never followed.
pub(crate) fn project_scoped_members(entries: &[Object], id: &str) -> Vec<String> {
    let project = entries
        .iter()
        .find(|entry| id_of(entry) == Some(id))
        .and_then(|entry| entry.get("projectId"));
    let scoped: Vec<&Object> = entries
        .iter()
        .filter(|entry| entry.get("projectId") == project)
        .filter(|entry| entry.get("discovered") != Some(&Value::Bool(true)))
        .collect();
    ChainIndex::new(&scoped).members(id)
}

impl State {
    /// `conversationDeleteIds`: every session deleting `id`'s chat removes,
    /// its project-scoped chain plus the target of any live switch out of a
    /// member whose index edge has not landed yet. Read at confirm time.
    #[must_use]
    pub fn conversation_delete_ids(&self, id: &str) -> Vec<String> {
        let mut members = project_scoped_members(&self.session_index, id);
        for (target, (source, _)) in &self.book.switch.live_sources {
            if members.contains(source) && !members.contains(target) {
                members.push(target.clone());
            }
        }
        members
    }
}
