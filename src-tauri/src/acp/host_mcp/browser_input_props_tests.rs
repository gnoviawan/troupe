//! Properties for reading the `browser` tool's arguments (#3012, P1.3v), from 0d89ae1bd
//! (#827): agents send them flat (`{"action": "navigate", "url": …}`) or nested
//! (`{"action": "navigate", "args": {"url": …}}`), and both must reach the browser alike.
//!
//! A call is generated as parts: an action, argument keys each placed flat, nested or both
//! (with different values), an `element` at the top (a string or `null`), nested or both,
//! and an empty `args`
//! written as absent, `null` or `{}`. The oracle is the documented rule set of
//! `TermulBrowserInput::parse`:
//!
//! * the arguments are the nested ones plus the flat ones not nested (nested wins);
//! * a top-level `element` wins; otherwise a nested one is hoisted out of the arguments;
//! * no arguments read as `null`;
//! * wrong JSON types are rejected, and a rejection never quotes an argument value.

use proptest::prelude::*;
use proptest::sample::select;
use serde_json::{json, Map, Value};

use super::TermulBrowserInput;

const ACTIONS: [&str; 5] = ["navigate", "click", "wait", "new_tab", "screenshot"];
const KEYS: [&str; 6] = ["url", "selector", "text", "ms", "tabId", "x"];
/// A number no other argument carries, so its text in a rejection can only be a quote.
const BAD_NUMBER: u64 = 987_654_321;

#[derive(Clone, Debug)]
enum Place {
    Flat,
    Nested,
    /// Flat and nested, with different values: the nested one wins.
    Both,
}

#[derive(Clone, Debug)]
enum Element {
    None,
    Top,
    Nested,
    Both,
    /// `"element": null` at the top: read as absent.
    NullTop,
    /// A top-level `null` with a nested element: the nested one is hoisted.
    NullTopNested,
}

/// A JSON value standing for an argument; strings carry a marker no rejection may quote.
fn value(n: usize) -> impl Strategy<Value = Value> {
    prop_oneof![
        Just(json!(format!("VALUE-{n}"))),
        Just(json!(n)),
        Just(json!(true)),
        Just(Value::Null),
        Just(json!({ "inner": format!("VALUE-{n}-inner") })),
        Just(json!([format!("VALUE-{n}-item")])),
    ]
}

fn place() -> impl Strategy<Value = Place> {
    prop_oneof![Just(Place::Flat), Just(Place::Nested), Just(Place::Both)]
}

/// Argument keys (unique), each with a value, a second value and a place.
fn arguments() -> impl Strategy<Value = Vec<(&'static str, Value, Value, Place)>> {
    proptest::sample::subsequence(&KEYS[..], 0..=KEYS.len()).prop_flat_map(|keys| {
        keys.into_iter()
            .enumerate()
            .map(|(i, key)| (Just(key), value(i), value(i + 10), place()).boxed())
            .collect::<Vec<_>>()
    })
}

struct Call {
    raw: Value,
    action: &'static str,
    args: Value,
    element: Option<String>,
}

fn call(
    action: &'static str,
    arguments: &[(&'static str, Value, Value, Place)],
    element: &Element,
    empty: usize,
) -> Call {
    let mut top = Map::new();
    let mut nested = Map::new();
    let mut expected = Map::new();
    top.insert("action".into(), json!(action));
    for (key, first, second, place) in arguments {
        match place {
            Place::Flat => {
                top.insert((*key).into(), first.clone());
                expected.insert((*key).into(), first.clone());
            }
            Place::Nested => {
                nested.insert((*key).into(), first.clone());
                expected.insert((*key).into(), first.clone());
            }
            Place::Both => {
                top.insert((*key).into(), second.clone());
                nested.insert((*key).into(), first.clone());
                expected.insert((*key).into(), first.clone());
            }
        }
    }
    let element = match element {
        Element::None => None,
        Element::Top => {
            top.insert("element".into(), json!("the top element"));
            Some("the top element".to_owned())
        }
        Element::Nested => {
            nested.insert("element".into(), json!("the nested element"));
            Some("the nested element".to_owned())
        }
        Element::Both => {
            top.insert("element".into(), json!("the top element"));
            nested.insert("element".into(), json!("the nested element"));
            // The nested one is not hoisted, so it stays among the arguments.
            expected.insert("element".into(), json!("the nested element"));
            Some("the top element".to_owned())
        }
        Element::NullTop => {
            top.insert("element".into(), Value::Null);
            None
        }
        Element::NullTopNested => {
            top.insert("element".into(), Value::Null);
            nested.insert("element".into(), json!("the nested element"));
            Some("the nested element".to_owned())
        }
    };
    if !nested.is_empty() {
        top.insert("args".into(), Value::Object(nested));
    } else {
        // An empty `args`, written three ways.
        match empty {
            0 => {}
            1 => {
                top.insert("args".into(), Value::Null);
            }
            _ => {
                top.insert("args".into(), json!({}));
            }
        }
    }
    let args = if expected.is_empty() {
        Value::Null
    } else {
        Value::Object(expected)
    };
    Call {
        raw: Value::Object(top),
        action,
        args,
        element,
    }
}

fn element() -> impl Strategy<Value = Element> {
    prop_oneof![
        Just(Element::None),
        Just(Element::Top),
        Just(Element::Nested),
        Just(Element::Both),
        Just(Element::NullTop),
        Just(Element::NullTopNested),
    ]
}

/// Every string an argument value carries, nested ones included.
fn markers(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::String(s) if s.starts_with("VALUE-") => out.push(s.clone()),
        Value::Array(items) => items.iter().for_each(|item| markers(item, out)),
        Value::Object(map) => map.values().for_each(|item| markers(item, out)),
        _ => {}
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    /// Flat, nested and mixed forms of a call parse to the documented arguments and element,
    /// through `parse` and through serde alike.
    #[test]
    fn flat_and_nested_calls_parse_alike(
        action in select(&ACTIONS[..]),
        arguments in arguments(),
        element in element(),
        empty in 0usize..3,
    ) {
        let call = call(action, &arguments, &element, empty);
        let parsed = TermulBrowserInput::parse(call.raw.clone()).expect("a well-typed call");
        prop_assert_eq!(&parsed.action, call.action);
        prop_assert_eq!(&parsed.args, &call.args, "{}", call.raw);
        prop_assert_eq!(&parsed.element, &call.element, "{}", call.raw);
        let via_serde: TermulBrowserInput = serde_json::from_value(call.raw.clone()).expect("serde reads it too");
        prop_assert_eq!((via_serde.action, via_serde.args, via_serde.element), (parsed.action, parsed.args, parsed.element));
    }

    /// A call with a wrongly typed part is rejected as `invalid_params`, and the rejection
    /// quotes none of the argument values.
    #[test]
    fn a_wrongly_typed_call_is_rejected_without_quoting_values(
        action in select(&ACTIONS[..]),
        arguments in arguments(),
        wrong in 0usize..6,
        bad in prop_oneof![
            Just(json!(BAD_NUMBER)),
            Just(json!(true)),
            Just(json!({ "inner": "VALUE-bad-inner" })),
            Just(json!(["VALUE-bad-item"])),
        ],
    ) {
        let mut raw = call(action, &arguments, &Element::None, 0).raw;
        let map = raw.as_object_mut().expect("an object");
        match wrong {
            // `action` missing, or not a string.
            0 => { map.remove("action"); }
            1 => { map.insert("action".into(), bad.clone()); }
            // A top-level `element` that is not a string.
            2 => { map.insert("element".into(), bad.clone()); }
            // A nested `element` that is not a string, with no top-level one to win.
            3 => { map.insert("args".into(), json!({ "element": bad.clone(), "url": "VALUE-url" })); }
            // `args` that is neither an object nor null.
            4 => {
                let not_object = if bad.is_object() { json!("VALUE-args") } else { bad.clone() };
                map.insert("args".into(), not_object);
            }
            // Not an object at all.
            _ => { raw = if bad.is_object() { json!(["VALUE-raw"]) } else { bad.clone() }; }
        }
        let error = TermulBrowserInput::parse(raw.clone()).expect_err("a wrongly typed call");
        let mut quoted = Vec::new();
        markers(&raw, &mut quoted);
        // A scalar wrong value is quoted only as its type name, never as its text.
        match &bad {
            Value::Number(_) => quoted.push(BAD_NUMBER.to_string()),
            Value::Bool(_) => quoted.push("true".to_owned()),
            _ => {}
        }
        for marker in quoted {
            prop_assert!(!error.contains(&marker), "{:?} quotes {:?} from {}", error, marker, raw);
        }
        let serde_error = serde_json::from_value::<TermulBrowserInput>(raw.clone()).expect_err("serde refuses it too").to_string();
        prop_assert!(serde_error.starts_with("invalid_params: "), "{:?}", serde_error);
    }
}
