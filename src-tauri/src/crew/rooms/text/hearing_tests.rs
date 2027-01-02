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
    assert!(block.contains("who leads the group gives it: pass, or only react."));
    assert!(!block.contains("You lead the group"));
}

#[test]
fn who_comes_later_reads_who_answered_and_the_lead_that_it_may_pass() {
    let others = [other("raka", Some(Read::NotYet)), other("sari", None)];
    let block = hears_block(&group(), &crew(), "nina", &others);
    assert!(block.contains("Who else reads it now: SARI.\n"));
    assert!(block.contains("Who answered already: RAKA (Stock). Answer only what is missing"));
    assert!(block.contains("you do not have to answer each time"));
    assert!(block.contains("that one is yours, in words or as a reaction alone."));
}

#[test]
fn who_is_asked_by_name_may_react_and_still_has_to_answer() {
    let told = may_react();
    assert!(told.contains(SIGN) && told.contains("Most messages need none."));
    assert!(told.contains("write the sign on its own before you begin to work"));
    assert!(told.ends_with("You still have to answer in words."));
}

/// In no language a list of words decides it.
#[test]
fn a_question_is_known_by_its_mark() {
    for question in [
        "Who has the keys?",
        "Thanks! Anything left?)",
        "Really?!",
        "谁有钥匙？",
        "من لديه المفاتيح؟",
        "部署好了吗？谢谢",
        "ok?thanks",
        "See https://shop.id/list?page=2, ok?thanks",
        "Is it https://shop.id/list?",
        "> Two are left.\n\nStill?",
    ] {
        assert!(asks(question), "{question}");
    }
    for message in [
        "Thanks, all!",
        "Makasih ya 🙏",
        "See https://shop.id/list?page=2",
        "See https://shop.id/list?new and shop.id/?utm_source=x",
        "> Who has the keys?\n\nThanks!",
        "",
    ] {
        assert!(!asks(message), "{message}");
    }
}

#[test]
fn who_has_to_answer_is_not_offered_to_pass() {
    for (leads, why) in [
        (true, "You lead the group"),
        (false, "So you answer it now"),
    ] {
        let block = nobody_answered(leads, ReadBy::Everyone);
        assert!(block.contains(why));
        assert!(block.contains("You cannot pass this time."));
        assert!(!block.contains(WORD));
    }
}

#[test]
fn who_has_to_answer_hears_who_read_it_and_who_did_not() {
    let says = |read_by| nobody_answered(true, read_by);
    assert!(says(ReadBy::Everyone).starts_with("Everyone in the group could answer"));
    assert!(says(ReadBy::Some).contains("The others were busy or paused and have not read it."));
    let nobody = says(ReadBy::Nobody);
    assert!(nobody.contains("nobody has read it yet"));
    assert!(!nobody.contains("nobody did"));
}
