//! Property tests for resolving an automation's MCP `server_id` through the import's aliases
//! (#3012, P1.3z), from 62cd10cef (#1830): the one-time per-host import keeps the first copy
//! of a server two projects added under different ids and records the dropped id as an alias,
//! so a step naming the dropped id still reaches the kept server.
//!
//! A stored list (bare, in the `{ _version, data }` envelope, or of the wrong shape) is
//! generated from a small id pool, with ids padded by spaces, duplicates, disabled and
//! malformed items; an alias map (bare, in the envelope, or not an object) maps pool ids,
//! padded or not, to pool ids or to non-strings. The oracle is the documented rule: an id
//! names the enabled entry that has it; failing that, an id that a stored item has (trimmed,
//! enabled or not) names nothing; failing that, an alias names the entry it maps to, if that
//! entry is enabled.

use std::collections::BTreeSet;

use proptest::prelude::*;
use serde_json::{json, Map, Value};

use super::registry::{agent_servers, attach_aliases, find_server, parse_registry};
use super::{McpServerConfig, McpServerEntry};

const POOL: [&str; 5] = ["a", "b", "c", "d", "e"];

/// A pool id as written: bare, or with a space before or after it.
fn written_id() -> impl Strategy<Value = String> {
    (0..POOL.len(), 0u8..4).prop_map(|(i, pad)| match pad {
        0 => format!(" {}", POOL[i]),
        1 => format!("{} ", POOL[i]),
        _ => POOL[i].to_owned(),
    })
}

fn item() -> impl Strategy<Value = Value> {
    let id = prop_oneof![8 => written_id().prop_map(Value::from), 1 => Just(json!(7)), 1 => Just(Value::Null)];
    let name = prop_oneof![6 => Just("srv"), 1 => Just(""), 1 => Just("  ")];
    let enabled = prop_oneof![Just(None), Just(Some(true)), Just(Some(false))];
    prop_oneof![
        12 => (id, name, enabled).prop_map(|(id, name, enabled)| {
            let mut item = Map::new();
            if !id.is_null() {
                item.insert("id".into(), id);
            }
            item.insert("name".into(), json!(name));
            item.insert("command".into(), json!("run"));
            if let Some(enabled) = enabled {
                item.insert("enabled".into(), json!(enabled));
            }
            Value::Object(item)
        }),
        1 => Just(json!("not an item")),
    ]
}

fn items() -> impl Strategy<Value = Vec<Value>> {
    proptest::collection::vec(item(), 0..8)
}

fn list() -> impl Strategy<Value = Value> {
    prop_oneof![
        4 => items().prop_map(Value::Array),
        4 => items().prop_map(|items| json!({ "_version": 1, "data": items })),
        1 => Just(json!("not a list")),
    ]
}

fn alias_map() -> impl Strategy<Value = Map<String, Value>> {
    let target = prop_oneof![6 => written_id().prop_map(Value::from), 1 => Just(json!(3))];
    proptest::collection::btree_map(written_id(), target, 0..7)
        .prop_map(|map| map.into_iter().collect::<Map<String, Value>>())
}

fn aliases() -> impl Strategy<Value = Value> {
    prop_oneof![
        4 => alias_map().prop_map(Value::Object),
        4 => alias_map().prop_map(|map| json!({ "_version": 1, "data": map })),
        1 => Just(json!(["not", "a", "map"])),
    ]
}

/// The stored list's items, bare or in the envelope.
fn items_of(list: &Value) -> Vec<Value> {
    match list {
        Value::Array(items) => items.clone(),
        Value::Object(map) => match map.get("data") {
            Some(Value::Array(items)) => items.clone(),
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}

/// The alias map, bare or in the envelope; nothing when it is not an object.
fn map_of(aliases: &Value) -> Map<String, Value> {
    match aliases {
        Value::Object(map) => match map.get("data") {
            Some(Value::Object(data)) => data.clone(),
            _ => map.clone(),
        },
        _ => Map::new(),
    }
}

/// The ids the documented rule lets an entry have: a string id and name, both non-empty
/// after trimming, on an item that isn't disabled.
fn enabled_ids(list: &Value) -> BTreeSet<String> {
    items_of(list)
        .iter()
        .filter(|item| item.get("enabled").and_then(Value::as_bool) != Some(false))
        .filter(|item| {
            item.get("name")
                .and_then(Value::as_str)
                .is_some_and(|name| !name.trim().is_empty())
        })
        .filter_map(|item| {
            item.get("id")?
                .as_str()
                .map(str::trim)
                .filter(|id| !id.is_empty())
        })
        .map(str::to_owned)
        .collect()
}

/// What `id` names under the documented rule, as an entry id.
fn expected(base: &[McpServerEntry], list: &Value, aliases: &Value, id: &str) -> Option<String> {
    let enabled = |id: &str| {
        base.iter()
            .find(|e| e.server_id == id)
            .map(|e| e.server_id.clone())
    };
    if let Some(own) = enabled(id) {
        return Some(own);
    }
    let stored = items_of(list)
        .iter()
        .any(|item| item.get("id").and_then(Value::as_str).map(str::trim) == Some(id));
    if stored {
        return None;
    }
    map_of(aliases)
        .get(id)
        .and_then(Value::as_str)
        .and_then(enabled)
}

fn queries() -> Vec<String> {
    let mut queries: Vec<String> = POOL
        .iter()
        .flat_map(|id| [id.to_string(), format!(" {id}"), format!("{id} ")])
        .collect();
    queries.push("unknown".into());
    queries
}

/// An entry built by hand, so an alias may collide with another entry's id, which
/// `attach_aliases` never produces.
fn entry(id: usize, aliases: &[usize]) -> McpServerEntry {
    McpServerEntry {
        server_id: POOL[id].to_owned(),
        name: format!("srv-{id}"),
        config: McpServerConfig {
            r#type: None,
            name: format!("srv-{id}"),
            command: Some("run".into()),
            args: vec![],
            env: vec![],
            url: None,
            headers: vec![],
        },
        aliases: aliases.iter().map(|a| POOL[*a].to_owned()).collect(),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn a_server_id_resolves_by_id_then_by_alias(list in list(), aliases in aliases()) {
        let base = parse_registry(&list);
        let mut entries = base.clone();
        attach_aliases(&mut entries, &list, &aliases);

        // Only enabled, well-formed items become entries, so neither an id nor an alias can
        // name a disabled server.
        let ids: BTreeSet<String> = base.iter().map(|e| e.server_id.clone()).collect();
        prop_assert_eq!(ids, enabled_ids(&list), "enabled ids");

        // Attaching aliases changes nothing else, and each entry holds exactly its aliases.
        prop_assert_eq!(entries.len(), base.len());
        for (entry, before) in entries.iter().zip(&base) {
            prop_assert_eq!(&entry.server_id, &before.server_id);
            prop_assert_eq!(&entry.name, &before.name);
            prop_assert_eq!(&entry.config, &before.config);
            let held: BTreeSet<&str> = entry.aliases.iter().map(String::as_str).collect();
            prop_assert_eq!(held.len(), entry.aliases.len(), "an alias attached twice");
            let owed: BTreeSet<String> = map_of(&aliases)
                .keys()
                .filter(|alias| base.iter().all(|e| &e.server_id != *alias))
                .filter(|alias| expected(&base, &list, &aliases, alias).as_deref() == Some(entry.server_id.as_str()))
                .cloned()
                .collect();
            let owed: BTreeSet<&str> = owed.iter().map(String::as_str).collect();
            prop_assert_eq!(held, owed, "aliases of {}", entry.server_id);
        }

        for query in queries() {
            let found = find_server(&entries, &query).map(|e| e.server_id.clone());
            prop_assert_eq!(found, expected(&base, &list, &aliases, &query), "query {:?}", query);
        }
    }

    #[test]
    fn an_id_wins_over_a_colliding_alias(
        shapes in proptest::collection::vec(
            (0..POOL.len(), proptest::collection::vec(0..POOL.len(), 0..4)),
            0..6,
        ),
    ) {
        let entries: Vec<McpServerEntry> =
            shapes.iter().map(|(id, aliases)| entry(*id, aliases)).collect();
        for query in POOL {
            let want = entries
                .iter()
                .position(|e| e.server_id == query)
                .or_else(|| entries.iter().position(|e| e.aliases.iter().any(|a| a == query)));
            let found = find_server(&entries, query).map(|found| {
                entries.iter().position(|e| std::ptr::eq(e, found)).expect("an entry of the list")
            });
            prop_assert_eq!(found, want, "query {}", query);
        }
    }

    #[test]
    fn an_agent_scope_lists_each_named_server_once_in_order(
        list in list(),
        aliases in aliases(),
        scope in proptest::option::of(proptest::collection::vec(proptest::sample::select(queries()), 0..8)),
    ) {
        let base = parse_registry(&list);
        let mut entries = base.clone();
        attach_aliases(&mut entries, &list, &aliases);

        let picked: Vec<String> = agent_servers(scope.as_deref(), &entries)
            .into_iter()
            .map(|e| e.server_id.clone())
            .collect();
        let want: Vec<String> = match &scope {
            None => base.iter().map(|e| e.server_id.clone()).collect(),
            Some(ids) => {
                let mut want: Vec<String> = Vec::new();
                for id in ids.iter().filter_map(|id| expected(&base, &list, &aliases, id)) {
                    if !want.contains(&id) {
                        want.push(id);
                    }
                }
                want
            }
        };
        prop_assert_eq!(picked, want, "scope {:?}", scope);
    }
}
