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

#[test]
fn plan_only_rows_are_hidden_and_final_copy_keeps_the_whole_turn() {
    let messages = [
        ("u", "user", "Please check"),
        ("p", "agent", "```termul-plan\n{}\n```"),
        ("n", "agent", "Checking files"),
        ("a", "agent", "Done"),
    ].into_iter().enumerate().map(|(i,(id,role,words))| serde_json::from_value(json!({"id":id,"role":role,"blocks":[{"type":"text","text":words}],"streaming":false,"timestamp":i as f64})).unwrap()).collect::<Vec<_>>();
    let rows = simple::rows(&messages);
    assert_eq!(
        rows.iter().map(|r| r.key.as_str()).collect::<Vec<_>>(),
        ["u", "n", "a"]
    );
    let RowKind::Reply { tail, turn, .. } = &rows[2].kind else {
        panic!("final reply")
    };
    assert!(*tail);
    assert_eq!(
        super::timeline::turn_text(&messages, turn).as_deref(),
        Some("Checking files\n\nDone")
    );
}

#[test]
fn the_last_empty_streaming_reply_keeps_its_caret_until_it_finishes() {
    let mut messages: Vec<model::acp::types::ChatMessage> = vec![
        serde_json::from_value(
            json!({"id":"a","role":"agent","blocks":[],"streaming":true,"timestamp":0.0}),
        )
        .unwrap(),
    ];
    assert!(matches!(
        simple::rows(&messages)[0].kind,
        RowKind::Reply { index: 0, .. }
    ));
    messages[0].streaming = false;
    assert!(simple::rows(&messages).is_empty());
}
