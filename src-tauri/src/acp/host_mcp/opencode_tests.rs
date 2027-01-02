use super::*;
use crate::acp::host_mcp::contract::{contract, note, Told};

#[test]
fn the_caller_rides_in_the_shared_id() {
    let id = new_id();
    assert!(is_shared(&id));
    assert!(!is_shared(&uuid::Uuid::new_v4().to_string()));
    assert_eq!(split(&with_caller(&id, Some("ses_1"))), (id.as_str(), Some("ses_1")));
    assert_eq!(split(&with_caller(&id, None)), (id.as_str(), None));
    assert_eq!(with_caller(&id, Some(&"x".repeat(300))), id);
}

#[test]
fn children_follow_their_chat() {
    let seen = Seen::default();
    seen.opened("a");
    seen.opened("b");
    seen.child("c", "a");
    seen.child("d", "c");
    seen.child("b", "a");
    seen.child("e", "nobody");
    assert_eq!(seen.root("d").as_deref(), Some("a"));
    assert_eq!(seen.root("b").as_deref(), Some("b"));
    assert_eq!(seen.root("e"), None);
    seen.closed("a");
    assert_eq!(seen.root("d"), None);
    assert!(seen.was_closed("a") && seen.was_closed("d"));
    seen.opened("a");
    assert!(!seen.was_closed("a"));
}

#[test]
fn the_contract_names_tools_the_code_mode_way() {
    for cards in [true, false] {
        let sent = format!("hello{}", note(Told::Nothing, cards).unwrap());
        let got = briefing(&sent).unwrap();
        assert!(got.starts_with("hello\n\n<troupe-context>\nThis is from Troupe, not from the user."));
        assert!(got.contains("call `tools.troupe.set_session_title` once"));
        assert!(got.contains("call `tools.troupe.plan` before"));
        assert!(got.contains("`await tools.troupe.<tool>({...})`"));
        assert!(!got.contains(CONTRACT_HINT));
        assert_eq!(got.contains("`tools.troupe.read_cards_guide`"), cards);
        assert_eq!(crate::acp::host_mcp::contract::without_notes(&got), "hello");
    }
    assert!(contract(true).contains(CONTRACT_HINT));
    let cards = note(Told::Reopened, true).unwrap();
    assert!(briefing(&cards).unwrap().contains("`tools.troupe.read_cards_guide`"));
    assert_eq!(briefing("call `plan`"), None);
    assert_eq!(briefing("<troupe-context>`plan`</troupe-context>"), None);
}

#[test]
fn the_instructions_name_tools_the_code_mode_way() {
    assert!(crate::acp::host_mcp::TERMUL_TOOL_INSTRUCTIONS.starts_with(INSTRUCTIONS_HINT));
    let got = instructions(true);
    assert!(got.starts_with(HOW));
    assert!(got.contains("`tools.troupe.plan`") && got.contains("`tools.troupe.subagent_wait`"));
    assert!(got.ends_with(&crate::acp::host_mcp::canvas_tools::instructions()));
}
