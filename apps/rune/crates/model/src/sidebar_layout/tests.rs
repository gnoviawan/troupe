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
