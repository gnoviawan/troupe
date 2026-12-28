//! Property tests for the paths a file-changing tool event claims, from a43cf1beb (#1706)
//! (#3012, P1.4i).
//!
//! The durable file-change summary keeps these paths, so a reopened chat's Changed files
//! panel lists every file a multi-file edit touched.

use proptest::prelude::*;
use proptest::sample::select;
use serde_json::{json, Map, Value};

use super::{file_change_paths, MAX_SUMMARY_PATHS, MAX_SUMMARY_PATH_CHARS};

/// Path spellings a tool event may carry: plain, padded, blank, repeated, too long.
fn path() -> impl Strategy<Value = String> {
    prop_oneof![
        4 => select(&["a.rs", "src/b.rs", "c d.md", "é.txt"][..]).prop_map(str::to_owned),
        2 => select(&[" a.rs", "src/b.rs  ", "\tc d.md\n"][..]).prop_map(str::to_owned),
        1 => select(&["", "   "][..]).prop_map(str::to_owned),
        1 => Just("x".repeat(MAX_SUMMARY_PATH_CHARS + 1)),
        1 => Just(format!(" {} ", "y".repeat(MAX_SUMMARY_PATH_CHARS))),
    ]
}

#[derive(Clone, Debug)]
struct Event {
    locations: Option<Vec<Option<String>>>,
    raw_input: Option<(&'static str, String)>,
    /// Content items: a diff (with or without a path) or another item with a path.
    content: Vec<(bool, Option<String>)>,
}

fn event() -> impl Strategy<Value = Event> {
    (
        proptest::option::of(proptest::collection::vec(
            proptest::option::of(path()),
            0..4,
        )),
        proptest::option::of((
            select(&["path", "filePath", "file_path", "target"][..]),
            path(),
        )),
        proptest::collection::vec((any::<bool>(), proptest::option::of(path())), 0..4),
    )
        .prop_map(|(locations, raw_input, content)| Event {
            locations,
            raw_input,
            content,
        })
}

fn tool(e: &Event) -> Map<String, Value> {
    let mut tool = Map::new();
    if let Some(locations) = &e.locations {
        let items: Vec<Value> = locations
            .iter()
            .map(|p| {
                p.as_ref()
                    .map_or_else(|| json!({ "line": 1 }), |p| json!({ "path": p }))
            })
            .collect();
        tool.insert("locations".into(), Value::Array(items));
    }
    if let Some((key, p)) = &e.raw_input {
        tool.insert("rawInput".into(), json!({ *key: p }));
    }
    let items: Vec<Value> = e
        .content
        .iter()
        .map(|(diff, p)| {
            let mut item = json!({ "type": if *diff { "diff" } else { "content" } });
            if let Some(p) = p {
                item["path"] = json!(p);
            }
            item
        })
        .collect();
    tool.insert("content".into(), Value::Array(items));
    tool
}

/// A path the summary may keep: trimmed, not blank, not too long.
fn keepable(p: &str) -> Option<&str> {
    let p = p.trim();
    (!p.is_empty() && p.chars().count() <= MAX_SUMMARY_PATH_CHARS).then_some(p)
}

proptest! {
    /// From a43cf1beb (#1706): a multi-file edit claims every file it lists, not just the
    /// first. As the renderer's `toolCallChangedPaths` does, the claims are the event's own
    /// path (`toolCallPath`: the first location's path, else a `rawInput` path key, else the
    /// first diff's path), then each location (both ends of a move), then each diff item's
    /// path. They are trimmed and kept once each, in that order; blank and over-long ones are
    /// skipped.
    #[test]
    fn every_claimed_file_is_kept_once_in_order(e in event()) {
        let tool = tool(&e);
        let got = file_change_paths(&tool);

        let locations: Vec<&str> = e.locations.iter().flatten().flatten().map(String::as_str).collect();
        let first_location = e.locations.as_ref().and_then(|l| l.first()).and_then(Option::as_deref);
        let diffs: Vec<&str> = e.content.iter().filter(|(diff, _)| *diff).filter_map(|(_, p)| p.as_deref()).collect();
        let event_path = first_location
            .filter(|p| !p.is_empty())
            .or_else(|| {
                e.raw_input
                    .as_ref()
                    .filter(|(key, _)| *key != "target")
                    .map(|(_, p)| p.trim())
                    .filter(|p| !p.is_empty())
            })
            .or_else(|| diffs.iter().copied().find(|p| !p.is_empty()));

        let mut want: Vec<&str> = Vec::new();
        for p in event_path.into_iter().chain(locations).chain(diffs).filter_map(keepable) {
            if !want.contains(&p) {
                want.push(p);
            }
        }
        prop_assert_eq!(got, want);
    }

    /// A call that claims more than `MAX_SUMMARY_PATHS` distinct files keeps its first ones.
    #[test]
    fn a_call_keeps_its_first_paths_up_to_the_cap(extra in 1usize..64, as_diffs in any::<bool>()) {
        let paths: Vec<String> = (0..MAX_SUMMARY_PATHS + extra).map(|i| format!("f{i}.rs")).collect();
        let items: Vec<Value> = paths
            .iter()
            .map(|p| if as_diffs { json!({ "type": "diff", "path": p }) } else { json!({ "path": p }) })
            .collect();
        let mut tool = Map::new();
        tool.insert((if as_diffs { "content" } else { "locations" }).into(), Value::Array(items));
        let got = file_change_paths(&tool);
        let want: Vec<&str> = paths[..MAX_SUMMARY_PATHS].iter().map(String::as_str).collect();
        prop_assert_eq!(got, want);
    }
}
