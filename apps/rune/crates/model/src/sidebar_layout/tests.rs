//! The layout's own invariants; the `sidebar-layout` store vectors pin it to
//! the TypeScript functions step by step (`tests/sidebar_layout`).

use serde_json::json;

use super::ops::{ChatBlock, Op};
use super::*;

fn group(id: &str, after: Option<&str>, before: Option<&str>) -> Op {
    Op::AddGroup {
        id: id.into(),
        name: id.to_uppercase(),
        color: None,
        after: after.map(Into::into),
        before: before.map(Into::into),
    }
}

#[test]
fn keys_stay_between_their_bounds_when_one_gap_is_split_again_and_again() {
    let mut lower = "V".to_string();
    for _ in 0..200 {
        let key = key_between(Some(&lower), Some("W")).expect("a key");
        assert!(key > lower && key.as_str() < "W" && is_order_key(&key), "{key}");
        lower = key;
    }
    assert_eq!(key_between(Some("W"), Some("V")), None);
    assert_eq!(key_between(Some("V0"), None), None);
}

#[test]
fn spread_keys_ascend_and_stay_short() {
    for count in [0, 1, 2, 61, 62, 500] {
        let keys = spread_keys(count);
        assert_eq!(keys.len(), count);
        assert!(keys.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(keys.iter().all(|key| is_order_key(key)));
    }
    assert!(spread_keys(61).iter().all(|key| key.len() == 1));
}

#[test]
fn groups_move_by_their_neighbours() {
    let mut layout = Layout::default();
    for op in [group("a", None, None), group("b", Some("a"), None), group("c", None, Some("a"))] {
        apply(&mut layout, &op);
    }
    let order = |layout: &Layout| layout_projects(layout, &[]).groups.into_iter().map(|g| g.id).collect::<Vec<_>>();
    assert_eq!(order(&layout), ["c", "a", "b"]);
    apply(&mut layout, &Op::MoveGroup { id: "c".into(), after: Some("b".into()), before: None });
    assert_eq!(order(&layout), ["a", "b", "c"]);
}

#[test]
fn a_chat_dropped_at_the_top_keeps_its_place_and_newer_activity_rises_above_it() {
    let chat = |id: &str, at: f64| Chat { id: id.into(), last_activity_at: at };
    let chats = [chat("new", 3_000.0), chat("mid", 2_000.0), chat("old", 1_000.0)];
    let mut layout = Layout::default();
    let DropBounds { lower, upper } = chat_drop_bounds(&layout, &chats[..2], 0);
    apply(&mut layout, &Op::MoveChat { id: "old".into(), to: ChatBlock::Recent, folder_id: None, lower, upper });
    assert_eq!(layout_chats(&layout, "p", &chats).recent, ["old", "new", "mid"]);
    let later = [chat("mid", 4_000.0), chat("new", 3_000.0), chat("old", 1_000.0)];
    assert_eq!(layout_chats(&layout, "p", &later).recent, ["mid", "old", "new"]);
}

#[test]
fn the_record_round_trips_through_json_and_parse() {
    let mut layout = Layout::default();
    apply(&mut layout, &Op::PlaceProjects { ids: vec!["p".into()] });
    apply(&mut layout, &Op::SetArchived { id: "c".into(), archived: true, at: 5.0 });
    let stored = serde_json::to_value(&layout).expect("json");
    assert_eq!(stored["projects"]["p"], json!({ "groupId": null, "key": "V" }));
    assert_eq!(parse(&stored), layout);
    assert_eq!(parse(&json!({ "version": 2 })), Layout::default());
}

#[test]
fn a_key_after_a_very_long_run_of_z_takes_no_recursion() {
    let long = "z".repeat(20_000);
    assert_eq!(key_between(Some(&long), None), Some(format!("{long}V")));
}

#[test]
fn ids_tie_break_in_utf16_order_like_typescript() {
    let value = json!({ "version": 1, "groups": { "\u{E000}": { "name": "A", "key": "V" }, "\u{10000}": { "name": "B", "key": "V" } } });
    let ids: Vec<String> = layout_projects(&parse(&value), &[]).groups.into_iter().map(|g| g.id).collect();
    assert_eq!(ids, ["\u{10000}", "\u{E000}"]);
}

#[test]
fn proto_may_be_a_name_but_not_an_id() {
    let mut layout = Layout::default();
    apply(&mut layout, &Op::AddGroup { id: "g".into(), name: RESERVED_ID.into(), color: None, after: None, before: None });
    apply(&mut layout, &group(RESERVED_ID, None, None));
    assert_eq!(layout.groups.keys().collect::<Vec<_>>(), ["g"]);
    assert_eq!(layout.groups["g"].name, RESERVED_ID);
}

#[test]
fn a_chat_keeps_its_unpinned_place_while_in_a_folder() {
    let mut layout = Layout::default();
    let chats = [
        Chat { id: "new".into(), last_activity_at: 3_000.0 },
        Chat { id: "mid".into(), last_activity_at: 2_000.0 },
        Chat { id: "old".into(), last_activity_at: 1_000.0 },
    ];
    let folder = Op::AddFolder { id: "f".into(), project_id: "p".into(), name: "F".into(), color: None, before: None, after: None };
    let to = |folder_id: Option<&str>, upper: Option<&str>| Op::MoveChat {
        id: "old".into(),
        to: ChatBlock::Recent,
        folder_id: folder_id.map(Into::into),
        lower: None,
        upper: upper.map(Into::into),
    };
    apply(&mut layout, &folder);
    apply(&mut layout, &to(None, Some("V")));
    apply(&mut layout, &to(Some("f"), None));
    assert_eq!(layout.chats["old"].folder_key.as_deref(), Some("V"));
    apply(&mut layout, &Op::ResetChatPosition { id: "old".into() });
    assert!(layout.chats["old"].folder_key.is_none() && layout.chats["old"].order_key.is_some());
    apply(&mut layout, &Op::RemoveFolder { id: "f".into() });
    assert_eq!(layout_chats(&layout, "p", &chats).recent, ["old", "new", "mid"]);
}

#[test]
fn a_chat_stays_where_it_is_when_its_destination_folder_is_gone() {
    let mut layout = Layout::default();
    let to = |folder_id: Option<&str>| Op::MoveChat {
        id: "old".into(),
        to: ChatBlock::Recent,
        folder_id: folder_id.map(Into::into),
        lower: None,
        upper: Some("V".into()),
    };
    apply(&mut layout, &Op::AddFolder { id: "g".into(), project_id: "p".into(), name: "From".into(), color: None, before: None, after: None });
    apply(&mut layout, &to(Some("g")));
    let before = layout.clone();
    // Another device removed `f` before this retried drop landed: no Recent move instead.
    apply(&mut layout, &to(Some("f")));
    assert_eq!(layout, before);
    // An explicit move out of folders still lands in Recent.
    apply(&mut layout, &to(None));
    assert!(layout.chats["old"].folder_id.is_none() && layout.chats["old"].order_key.is_some());
}

#[test]
fn a_chat_filed_in_another_projects_folder_sorts_by_its_unpinned_place() {
    let mut layout = Layout::default();
    let to = |id: &str, folder: Option<&str>, lower: Option<&str>, upper: Option<&str>| Op::MoveChat {
        id: id.into(),
        to: ChatBlock::Recent,
        folder_id: folder.map(Into::into),
        lower: lower.map(Into::into),
        upper: upper.map(Into::into),
    };
    apply(&mut layout, &Op::AddFolder { id: "f".into(), project_id: "q".into(), name: "Elsewhere".into(), color: None, before: None, after: None });
    apply(&mut layout, &to("x", None, None, Some("B")));
    apply(&mut layout, &to("y", None, Some("B"), None));
    apply(&mut layout, &to("x", Some("f"), Some("c"), None));
    let chats = [Chat { id: "x".into(), last_activity_at: 1.0 }, Chat { id: "y".into(), last_activity_at: 2.0 }];
    assert_eq!(layout_chats(&layout, "p", &chats).recent, ["x", "y"]);
}

#[test]
fn folding_an_unplaced_project_keeps_the_project_order() {
    let order: Vec<String> = ["a", "b", "c"].map(String::from).to_vec();
    let fold = |ids: &[&str], collapsed: Option<bool>| Op::FoldProjects {
        ids: ids.iter().map(|id| (*id).to_string()).collect(),
        collapsed,
    };
    let mut layout = Layout::default();
    apply(&mut layout, &fold(&["b"], Some(true)));
    assert_eq!(layout_projects(&layout, &order).ungrouped, ["a", "b", "c"]);
    // The entry holds only the fold, and it survives the trip through JSON.
    let json = serde_json::to_value(&layout).expect("json");
    assert_eq!(json["projects"]["b"], json!({ "groupId": null, "collapsed": true }));
    assert_eq!(parse(&json), layout);
    // Dropping the fold of an unplaced project drops its entry.
    apply(&mut layout, &fold(&["b"], None));
    assert!(layout.projects.is_empty());
    // A placed project keeps its key.
    apply(&mut layout, &Op::PlaceProjects { ids: vec!["c".into()] });
    let key = layout.projects["c"].key.clone();
    apply(&mut layout, &fold(&["c", "b"], Some(true)));
    assert_eq!(layout.projects["c"].key, key);
    assert_eq!(layout_projects(&layout, &order).ungrouped, ["c", "a", "b"]);
}

/// The record React writes (`JSON.stringify` of `parseSidebarLayout`); `parse-wire.test.ts`
/// pins the React half against the same file.
const REACT_RECORD: &str = include_str!("../../../../../../tools/parity/fixtures/sidebar-layout/archived-record.json");

#[test]
fn a_record_written_by_rune_is_the_value_react_sends_back() {
    let react: serde_json::Value = serde_json::from_str(REACT_RECORD).expect("fixture");
    let layout = parse(&react);
    assert_eq!(layout.chats["chat-archived"].archived_at, Some(1_797_780_454_787.0));
    // Strict `serde_json` equality, as the host compared a `shared/cas` `expected`: an epoch ms
    // written as `…787.0` would never match the `…787` React parsed and sends back.
    assert_eq!(serde_json::to_value(&layout).expect("json"), react);
    let text = serde_json::to_string(&layout).expect("json");
    assert!(text.contains(r#""archivedAt":1797780454787}"#), "{text}");
}

#[test]
fn a_fractional_archived_at_stays_a_float() {
    let mut layout = Layout::default();
    apply(&mut layout, &Op::SetArchived { id: "c".into(), archived: true, at: 5.5 });
    assert_eq!(serde_json::to_value(&layout).expect("json")["chats"]["c"]["archivedAt"], json!(5.5));
}

/// Every key of up to four telling digits, and both open ends: the lowest digits, the middle, and
/// the highest ones. If one pair had no key between, a chat dropped there would jump elsewhere.
#[test]
fn between_any_two_keys_there_is_another() {
    let mut keys = vec![String::new()];
    let mut from = 0;
    for _ in 0..4 {
        let until = keys.len();
        for at in from..until {
            keys.extend(["0", "1", "V", "y", "z"].map(|digit| format!("{}{digit}", keys[at])));
        }
        from = until;
    }
    keys.retain(|key| is_order_key(key));
    keys.sort_unstable();
    assert_eq!(keys.len(), 4 + 20 + 100 + 500);
    let ends = || std::iter::once(None).chain(keys.iter().map(|key| Some(key.as_str())));
    for lower in ends() {
        for upper in ends() {
            let ordered = lower.is_none_or(|lower| upper.is_none_or(|upper| lower < upper));
            let key = key_between(lower, upper);
            let fits = |key: &str| is_order_key(key) && lower.is_none_or(|lower| lower < key) && upper.is_none_or(|upper| key < upper);
            assert_eq!(key.as_deref().is_some_and(fits), ordered, "{key:?} between {lower:?} and {upper:?}");
            assert_eq!(key.is_some(), ordered, "{key:?} between {lower:?} and {upper:?}");
        }
    }
}
