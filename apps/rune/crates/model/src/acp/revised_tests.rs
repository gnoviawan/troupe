use std::collections::BTreeMap;

use super::revised::Revised;
use super::State;

#[test]
fn a_read_keeps_the_revision_and_a_mutable_borrow_moves_it() {
    let mut map: Revised<BTreeMap<String, u32>> = Revised::default();
    let first = map.rev();
    assert_eq!(map.get("a"), None);
    assert_eq!(map.rev(), first);
    map.insert("a".to_owned(), 1);
    let second = map.rev();
    assert_ne!(second, first);
    let _ = map.get_mut("missing");
    assert_ne!(map.rev(), second, "a mutable borrow counts even when it changes nothing");
}

#[test]
fn a_clone_shares_the_revision_until_either_is_written() {
    let mut map: Revised<BTreeMap<String, u32>> = Revised::new(BTreeMap::from([("a".to_owned(), 1)]));
    let copy = map.clone();
    assert_eq!(copy.rev(), map.rev());
    map.insert("b".to_owned(), 2);
    assert_ne!(copy.rev(), map.rev());
    assert_eq!(*copy, BTreeMap::from([("a".to_owned(), 1)]));
}

#[test]
fn equality_debug_and_serde_see_only_the_value() {
    let a: Revised<BTreeMap<String, u32>> = Revised::new(BTreeMap::from([("a".to_owned(), 1)]));
    let b: Revised<BTreeMap<String, u32>> = Revised::new(BTreeMap::from([("a".to_owned(), 1)]));
    assert_ne!(a.rev(), b.rev());
    assert_eq!(a, b);
    assert_eq!(*a, BTreeMap::from([("a".to_owned(), 1)]));
    assert_eq!(format!("{a:?}"), "{\"a\": 1}");
    assert_eq!(serde_json::to_string(&a).unwrap(), "{\"a\":1}");
    let back: Revised<BTreeMap<String, u32>> = serde_json::from_str("{\"a\":1}").unwrap();
    assert_eq!(back, a);
    assert_ne!(back.rev(), a.rev(), "a decoded value is a new revision");
}

#[test]
fn iterating_by_reference_reads_and_by_mutable_reference_writes() {
    let mut map: Revised<BTreeMap<String, u32>> = Revised::new(BTreeMap::from([("a".to_owned(), 1)]));
    let before = map.rev();
    let read: Vec<u32> = (&map).into_iter().map(|(_, v)| *v).collect();
    assert_eq!((read, map.rev()), (vec![1], before));
    for (_, v) in &mut map {
        *v = 2;
    }
    assert_ne!(map.rev(), before);
    assert_eq!(map.get("a"), Some(&2));
}

#[test]
fn writing_one_transcript_map_of_a_state_moves_only_its_revision() {
    let mut state: State = serde_json::from_value(serde_json::to_value(State::default()).unwrap()).unwrap();
    let (messages, tools, switches) = (state.messages.rev(), state.tool_calls.rev(), state.agent_switches.rev());
    state.messages.entry("s1".to_owned()).or_default();
    assert_ne!(state.messages.rev(), messages);
    assert_eq!((state.tool_calls.rev(), state.agent_switches.rev()), (tools, switches));
}
