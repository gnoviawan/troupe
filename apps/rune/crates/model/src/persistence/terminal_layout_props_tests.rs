//! Property tests for merging Rune's terminal changes into the shared terminal layout, from
//! 5d3c2bc59 (#2288, #2291) (#3012, P1.2k).
//!
//! Rune web and React web share the `terminals/<projectId>` key. Before each write Rune reads
//! the key again (`fresh`) and merges in only what it changed, so React's entries, scrollback
//! and renames are never dropped or rolled back.

use std::collections::BTreeSet;

use proptest::prelude::*;
use proptest::sample::subsequence;
use serde_json::{Value, json};

use super::{Shown, merge};

const IDS: [&str; 5] = ["t0", "t1", "t2", "t3", "t4"];

fn name() -> impl Strategy<Value = Option<String>> {
    proptest::option::of(prop_oneof![Just("A"), Just("B"), Just("C")].prop_map(str::to_owned))
}

fn shell() -> impl Strategy<Value = Option<String>> {
    proptest::option::of(prop_oneof![Just("bash"), Just("zsh")].prop_map(str::to_owned))
}

fn cwd() -> impl Strategy<Value = Option<String>> {
    proptest::option::of(prop_oneof![Just("/x"), Just("/y"), Just("")].prop_map(str::to_owned))
}

/// Tabs for a subset of the ids, in a random order, each knowing a random subset of fields.
fn tabs() -> impl Strategy<Value = Vec<Shown>> {
    subsequence(&IDS[..], 0..=IDS.len())
        .prop_shuffle()
        .prop_flat_map(|ids| {
            let n = ids.len();
            (
                Just(ids),
                proptest::collection::vec((name(), shell(), cwd()), n),
            )
        })
        .prop_map(|(ids, fields)| {
            ids.into_iter()
                .zip(fields)
                .map(|(id, (name, shell, cwd))| Shown {
                    id: id.to_owned(),
                    name,
                    shell,
                    cwd,
                })
                .collect()
        })
}

/// A stored list: entries for a subset of the ids, in a random order, each with what React
/// writes, including scrollback only React keeps. Sometimes an entry without an id.
fn list() -> impl Strategy<Value = Vec<Value>> {
    (tabs(), any::<bool>()).prop_map(|(tabs, odd)| {
        let mut list: Vec<Value> = tabs
            .iter()
            .map(|t| {
                json!({
                    "id": t.id,
                    "name": t.name.clone().unwrap_or_else(|| "Terminal".into()),
                    "shell": t.shell.clone().unwrap_or_default(),
                    "cwd": t.cwd,
                    "scrollback": format!("output of {}", t.id),
                })
            })
            .collect();
        if odd {
            list.insert(list.len() / 2, json!({ "name": "no id" }));
        }
        list
    })
}

fn removed() -> impl Strategy<Value = BTreeSet<String>> {
    subsequence(&IDS[..], 0..=IDS.len())
        .prop_map(|ids| ids.into_iter().map(str::to_owned).collect())
}

fn id_of(entry: &Value) -> Option<&str> {
    entry["id"].as_str()
}

proptest! {
    /// From 5d3c2bc59 (#2291): every entry of the key's current list stays, in its order,
    /// unless Rune closed that terminal itself; an entry Rune doesn't show is kept as it is,
    /// and every entry keeps fields only React writes (its scrollback). Output ids are
    /// unique, and every entry has the `name` and `shell` `PersistedTerminal` requires.
    #[test]
    fn entries_react_wrote_survive_in_order(
        fresh in list(),
        known in list(),
        prior in tabs(),
        shown in tabs(),
        removed in removed(),
    ) {
        let out = merge(&fresh, &known, &prior, &shown, &removed);
        let is_shown = |id: &str| shown.iter().any(|t| t.id == id);

        let kept: Vec<&Value> = fresh
            .iter()
            .filter(|e| id_of(e).is_none_or(|id| is_shown(id) || !removed.contains(id)))
            .collect();
        prop_assert!(out.len() >= kept.len(), "{:?}", out);
        for (want, got) in kept.iter().zip(&out) {
            prop_assert_eq!(id_of(want), id_of(got), "order: {:?}", out);
            match id_of(want) {
                Some(id) if is_shown(id) => {
                    prop_assert_eq!(&got["scrollback"], &want["scrollback"]);
                }
                _ => prop_assert_eq!(got, *want),
            }
        }

        let ids: Vec<&str> = out.iter().filter_map(id_of).collect();
        let unique: BTreeSet<&str> = ids.iter().copied().collect();
        prop_assert_eq!(unique.len(), ids.len(), "duplicate ids: {:?}", ids);
        for entry in out.iter().filter(|e| id_of(e).is_some()) {
            prop_assert!(entry["name"].is_string() && entry["shell"].is_string(), "{:?}", entry);
        }
        for id in &removed {
            if !is_shown(id) {
                prop_assert!(!ids.contains(&id.as_str()), "{} was closed here but kept: {:?}", id, ids);
            }
        }
    }

    /// From 5d3c2bc59 (#2291): for a terminal both lists hold, a field Rune did not change
    /// since its last save (its value is the one it saved then, or it knows none) keeps what
    /// the key holds now, so a rename React made meanwhile is not rolled back. A field Rune
    /// did change takes Rune's value.
    #[test]
    fn only_the_fields_rune_changed_are_written(
        fresh in list(),
        known in list(),
        prior in tabs(),
        shown in tabs(),
    ) {
        let out = merge(&fresh, &known, &prior, &shown, &BTreeSet::new());
        for tab in &shown {
            let Some(base) = fresh.iter().find(|e| id_of(e) == Some(tab.id.as_str())) else { continue };
            let got = out.iter().find(|e| id_of(e) == Some(tab.id.as_str())).expect("a shown entry stays");
            let before = prior.iter().find(|t| t.id == tab.id);
            let fields = [
                ("name", tab.name.as_deref(), before.and_then(|b| b.name.as_deref())),
                ("shell", tab.shell.as_deref(), before.and_then(|b| b.shell.as_deref())),
                (
                    "cwd",
                    tab.cwd.as_deref().filter(|c| !c.is_empty()),
                    before.and_then(|b| b.cwd.as_deref()).filter(|c| !c.is_empty()),
                ),
            ];
            for (field, now, was) in fields {
                match (now, was) {
                    (None, _) => prop_assert_eq!(&got[field], &base[field], "{} of {} untouched by Rune", field, tab.id),
                    (Some(now), Some(was)) if now == was => {
                        prop_assert_eq!(&got[field], &base[field], "{} of {} unchanged since Rune's save", field, tab.id);
                    }
                    (Some(now), Some(_)) => prop_assert_eq!(&got[field], &Value::from(now), "{} of {} changed by Rune", field, tab.id),
                    (Some(_), None) => {}
                }
            }
        }
    }
}
