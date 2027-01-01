#![allow(clippy::unwrap_used)]
//! What each member reads of a message that names nobody.

use serde_json::json;

use super::*;
use crate::crew::rooms::store::Read;

fn crew() -> CrewState {
    let member = |id: &str, title: &str| {
        json!({
            "id": id, "name": id.to_uppercase(), "title": title,
            "brain": { "agentId": "claude-acp" }
        })
    };
    let members = [
        member("nina", "Chief of staff"),
        member("raka", "Stock"),
        member("sari", ""),
    ];
    serde_json::from_value(json!({ "version": 1, "members": members })).unwrap()
}

fn group() -> CrewGroup {
    serde_json::from_value(json!({
        "id": "launch", "name": "Launch", "members": ["nina", "raka", "sari"], "lead": "nina"
    }))
    .unwrap()
}

fn other(id: &str, answer: Option<Read>) -> Asked {
    Asked {
        turn: format!("{id}-turn"),
        member: id.to_string(),
        name: id.to_uppercase(),
        answer,
    }
}

#[test]
fn each_reads_who_else_hears_it_with_their_titles() {
    let others = [other("nina", None), other("sari", None)];
    let block = hears_block(&group(), &crew(), "raka", &others);
    assert!(block.contains("Who else reads it now: NINA (Chief of staff, leads), SARI.\n"));
    assert!(!block.contains("Who answered already"));
    assert!(block.contains("your whole reply is <pass/> and nothing else"));
    assert!(block.contains("who leads the group gives it: pass."));
    assert!(!block.contains("You lead the group"));
}

#[test]
fn who_comes_later_reads_who_answered_and_the_lead_that_it_may_pass() {
    let others = [other("raka", Some(Read::NotYet)), other("sari", None)];
    let block = hears_block(&group(), &crew(), "nina", &others);
    assert!(block.contains("Who else reads it now: SARI.\n"));
    assert!(block.contains("Who answered already: RAKA (Stock). Answer only what is missing"));
    assert!(block.contains("you do not have to answer each time"));
    assert!(block.contains("that one is yours."));
}

#[test]
fn who_has_to_answer_is_not_offered_to_pass() {
    for (leads, why) in [
        (true, "You lead the group"),
        (false, "So you answer it now"),
    ] {
        let block = nobody_answered(leads);
        assert!(block.contains(why));
        assert!(block.contains("You cannot pass this time."));
        assert!(!block.contains(WORD));
    }
}
