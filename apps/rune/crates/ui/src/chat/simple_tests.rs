//! Simple must retain narration without bringing tool/thought activity back in.
use super::{simple, timeline::RowKind};
use serde_json::json;

#[test]
fn simple_keeps_user_and_every_agent_message_with_original_indices() {
    let messages = ["user", "thought", "agent", "agent"].into_iter().enumerate().map(|(i, role)| {
        serde_json::from_value(json!({"id":format!("m{i}"),"role":role,"blocks":[{"type":"text","text":"Hello"}],"streaming":false,"timestamp":i as f64})).unwrap()
    }).collect::<Vec<_>>();
    let rows = simple::rows(&messages);
    assert_eq!(
        rows.iter().map(|r| r.key.as_str()).collect::<Vec<_>>(),
        ["m0", "m2", "m3"]
    );
    assert!(matches!(rows[0].kind, RowKind::User(0)));
    assert!(matches!(rows[1].kind, RowKind::Reply { index: 2, .. }));
    assert!(matches!(rows[2].kind, RowKind::Reply { index: 3, .. }));
    assert!(!rows.iter().any(|r| matches!(r.kind, RowKind::Activity(_))));
}
