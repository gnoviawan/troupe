//! Property tests for the plan tool rules of the durable payload, from c16b9e8ea (#1858)
//! (#3012, P1.4j).
//!
//! The chat header shows one plan and replaces it in place. The host recognises a plan tool
//! by name, as the renderer's `planToolLeaf` and `PLAN_TOOL_NAMES` do, and keeps a bounded
//! copy of its entries on the durable record, so a reloaded chat still shows the plan.

use proptest::prelude::*;
use proptest::sample::select;
use serde_json::{json, Map, Value};

use super::{
    durable_plan_entries, is_plan_tool_name, MAX_DURABLE_PLAN_CONTENT_CHARS,
    MAX_DURABLE_PLAN_ENTRIES,
};

/// The specified bounds, written out so a change to the production constants fails the
/// expected results instead of moving with them.
const SPEC_ENTRIES: usize = 100;
const SPEC_CHARS: usize = 240;

/// The renderer's `PLAN_TOOL_NAMES`.
const PLAN_NAMES: [&str; 6] = [
    "plan",
    "todowrite",
    "todo_write",
    "update_plan",
    "updatetodos",
    "update_todos",
];

/// `name` as an agent may spell it: any letter case, `-` for `_`, padding, and a namespace.
fn spelled(name: &'static str) -> impl Strategy<Value = String> {
    (
        proptest::collection::vec(any::<bool>(), name.len()),
        any::<bool>(),
        select(&["", " ", "\t"][..]),
        select(&["", "mcp__srv__", "srv:", "a/b/", "x:y/mcp__z__"][..]),
    )
        .prop_map(move |(upper, dash, pad, prefix)| {
            let leaf: String = name
                .chars()
                .zip(upper)
                .map(|(c, up)| match c {
                    '_' if dash => '-',
                    c if up => c.to_ascii_uppercase(),
                    c => c,
                })
                .collect();
            format!("{prefix}{pad}{leaf}{pad}")
        })
}

fn text(max: usize) -> impl Strategy<Value = String> {
    prop_oneof![
        3 => "[a-z ]{0,12}",
        1 => (max - 2..max + 3).prop_map(|n| "é".repeat(n)),
    ]
}

/// One plan item as an agent may send it.
fn item() -> impl Strategy<Value = Value> {
    let field = || {
        proptest::option::of(prop_oneof![
            3 => text(MAX_DURABLE_PLAN_CONTENT_CHARS).prop_map(Value::String),
            1 => Just(json!(7)),
        ])
    };
    prop_oneof![
        8 => (
            select(&["content", "step", "text", "title"][..]),
            field(),
            proptest::option::of(select(&["step", "text"][..])),
            field(),
            field(),
            field(),
        )
            .prop_map(|(key, value, second_key, second, status, priority)| {
                let mut o = Map::new();
                if let Some(v) = value {
                    o.insert(key.into(), v);
                }
                if let Some(k) = second_key {
                    o.insert(k.into(), second.clone().unwrap_or(Value::Null));
                }
                if let Some(v) = second {
                    o.insert("id".into(), v);
                }
                if let Some(v) = status {
                    o.insert("status".into(), v);
                }
                if let Some(v) = priority {
                    o.insert("priority".into(), v);
                }
                Value::Object(o)
            }),
        1 => Just(json!("a bare string")),
        1 => Just(Value::Null),
    ]
}

/// What the durable record keeps of one item, as described: the first string among
/// `content`, `step` and `text`, then `id`, `status` and `priority` when they are strings,
/// each cut to 240 characters. None for an item without content.
fn kept(item: &Value) -> Option<Value> {
    let o = item.as_object()?;
    let cut = |s: &str| s.chars().take(SPEC_CHARS).collect::<String>();
    let content = ["content", "step", "text"]
        .iter()
        .find_map(|k| o.get(*k).and_then(Value::as_str))?;
    let mut out = Map::new();
    out.insert("content".into(), json!(cut(content)));
    for key in ["id", "status", "priority"] {
        if let Some(s) = o.get(key).and_then(Value::as_str) {
            out.insert(key.into(), json!(cut(s)));
        }
    }
    Some(Value::Object(out))
}

proptest! {
    /// From c16b9e8ea (#1858): every plan tool name is recognised however the agent spells
    /// it: any letter case, `-` for `_`, padding, and an MCP, `server:` or path namespace.
    #[test]
    fn a_plan_tool_is_recognised_in_any_spelling(
        name in select(&PLAN_NAMES[..]).prop_flat_map(spelled),
    ) {
        prop_assert!(is_plan_tool_name(&name), "{:?}", name);
    }

    /// Only the leaf counts, and only one of the six names: a name that merely contains a
    /// plan name, or has one before its last separator, is not a plan tool.
    #[test]
    fn a_name_that_only_contains_a_plan_name_is_not_one(
        name in select(&PLAN_NAMES[..]),
        shape in select(&["{}er", "my_{}", "{}_x", "{}__other", "{}:other", "{}/other", "{}s"][..]),
    ) {
        let candidate = shape.replace("{}", name);
        prop_assert!(!is_plan_tool_name(&candidate), "{:?}", candidate);
    }

    /// From c16b9e8ea (#1858): the durable record keeps a bounded copy of the plan. The list
    /// is the first of `todos`, `plan`, `entries` and `tasks` that holds an array; from its
    /// first 100 items, each one with content becomes an entry, in order, with every kept
    /// field cut to 240 characters. An item without content still takes its place.
    #[test]
    fn the_durable_plan_keeps_a_bounded_copy_of_the_first_list(
        lists in proptest::collection::vec(
            (
                select(&["todos", "plan", "entries", "tasks", "steps"][..]),
                prop_oneof![
                    4 => proptest::collection::vec(item(), 0..8).prop_map(Value::Array),
                    1 => Just(json!("not a list")),
                ],
            ),
            0..4,
        ),
        long in proptest::option::of(MAX_DURABLE_PLAN_ENTRIES - 2..MAX_DURABLE_PLAN_ENTRIES + 20),
        invalid_first in 0usize..4,
    ) {
        let mut input = Map::new();
        for (key, list) in lists {
            input.insert(key.into(), list);
        }
        // A long list, sometimes led by items with no content: those still take places under
        // the cap, so `[null, 100 valid items]` keeps 99 entries.
        if let Some(n) = long {
            let items: Vec<Value> = (0..invalid_first)
                .map(|i| if i % 2 == 0 { Value::Null } else { json!({ "title": "no content" }) })
                .chain((0..n).map(|i| json!({ "content": format!("step {i}") })))
                .collect();
            input.insert("todos".into(), Value::Array(items));
        }
        let mut tool = Map::new();
        tool.insert("rawInput".into(), Value::Object(input.clone()));

        let list = ["todos", "plan", "entries", "tasks"]
            .iter()
            .find_map(|k| input.get(*k).and_then(Value::as_array));
        let want = list.map(|list| {
            Value::Array(list.iter().take(SPEC_ENTRIES).filter_map(kept).collect())
        });
        prop_assert_eq!(durable_plan_entries(&tool), want);
    }
}

/// The bounds are the specified 100 entries of 240 characters each.
#[test]
fn the_durable_plan_bounds_are_100_entries_of_240_chars() {
    assert_eq!(MAX_DURABLE_PLAN_ENTRIES, SPEC_ENTRIES);
    assert_eq!(MAX_DURABLE_PLAN_CONTENT_CHARS, SPEC_CHARS);
}
