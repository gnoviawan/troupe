use serde_json::{json, Value};

use super::*;
use crate::crew_groups::Change;

fn group(answers: &Value, lead: Option<&str>, members: &[&str]) -> CrewGroupView {
    let mut group =
        json!({"id": "shop-team", "name": "Shop team", "members": members, "lead": lead});
    if !answers.is_null() {
        group["answers"] = answers.clone();
    }
    serde_json::from_value(group).expect("a group")
}

fn turn(name: &str, over: &Value) -> Turn {
    let mut turn = json!({"id": name, "memberName": name, "state": "running", "mayPass": true});
    for (key, value) in over.as_object().expect("fields") {
        turn[key] = value.clone();
    }
    serde_json::from_value(turn).expect("a turn")
}

#[test]
fn everybody_hears_a_message_where_the_host_has_it_so() {
    let hears = |answers: Value, lead: Option<&'static str>, members: &[&str]| {
        Hears::of(&group(&answers, lead, members), lead.map(|_| "Nina"))
    };
    let both = ["nina", "raka"];
    assert_eq!(
        hears(json!("everyone"), Some("nina"), &both),
        Hears::Everyone
    );
    assert_eq!(
        hears(json!("a newer word"), Some("nina"), &both),
        Hears::Everyone
    );
    assert_eq!(
        hears(json!("lead"), Some("nina"), &both),
        Hears::Lead("Nina")
    );
    assert_eq!(
        hears(Value::Null, Some("nina"), &both),
        Hears::Lead("Nina"),
        "an older host"
    );
    assert_eq!(hears(json!("everyone"), None, &both), Hears::Nobody);
    assert_eq!(
        hears(json!("everyone"), Some("nina"), &["nina"]),
        Hears::Lead("Nina"),
        "one alone"
    );
    // Who leads is not on the crew any more.
    assert_eq!(
        Hears::of(&group(&json!("everyone"), Some("nina"), &both), None),
        Hears::Nobody
    );
}

#[test]
fn a_choice_keeps_somebody_who_leads() {
    let mut shop = group(&json!("lead"), Some("nina"), &["raka", "nina"]);
    shop.apply(&Change::Answers(Answers::Everyone));
    assert_eq!(
        (shop.who_answers(), shop.lead.as_deref()),
        (Answers::Everyone, Some("nina"))
    );
    shop.apply(&Change::Answers(Answers::Named));
    assert_eq!(
        (shop.who_answers(), shop.lead.as_deref()),
        (Answers::Named, None)
    );
    shop.apply(&Change::Answers(Answers::Lead));
    assert_eq!(
        (shop.who_answers(), shop.lead.as_deref()),
        (Answers::Lead, Some("raka"))
    );
    assert_eq!(serde_json::to_value(&shop).unwrap()["answers"], "lead");
    // An older host is not sent a setting it does not have.
    let mut older = group(&Value::Null, None, &["raka", "nina"]);
    older.apply(&Change::Answers(Answers::Lead));
    assert_eq!(
        (older.who_answers(), older.lead.as_deref()),
        (Answers::Lead, Some("raka"))
    );
    assert!(serde_json::to_value(&older)
        .unwrap()
        .get("answers")
        .is_none());
}

#[test]
fn one_line_says_who_reads_it() {
    let words = |names: &[&str], over: Value| {
        let turns: Vec<Turn> = names.iter().map(|name| turn(name, &over)).collect();
        reading_words(&turns.iter().collect::<Vec<_>>())
    };
    assert_eq!(words(&["Nina"], json!({})), "Nina is reading it");
    assert_eq!(
        words(&["Nina", "Raka", "Bima"], json!({})),
        "Nina, Raka and Bima are reading it"
    );
    assert_eq!(
        words(&["A", "B", "C", "D", "E", "F", "G", "H"], json!({})),
        "8 teammates are reading it"
    );
    let full = json!({"state": "queued", "waitsFor": "host"});
    assert_eq!(
        words(&["Nina"], full.clone()),
        "Nina reads it when another job is done"
    );
    assert_eq!(
        words(&["Nina", "Raka"], full),
        "Nina and Raka read it when another job is done"
    );
}

/// However an AI writes it; `troupe_crew_words::pass` has the list.
#[test]
fn the_sign_of_a_pass_is_never_read() {
    for sign in ["<pass/>", "\n <pass /> \n", "`<pass/>`", "<PASS/>", "< pass/>", "<pass></pass>", "&lt;pass/&gt;", "(<pass/>)", "```xml\n<pass/>\n```"] {
        let said = said(sign, false);
        assert_eq!((said.words.as_str(), said.passed), ("", true), "{sign:?}");
    }
    for (whole, words) in [
        ("Nothing from me.\n\n<pass/>", "Nothing from me."),
        ("<pass/>\nAll is well.", "All is well."),
        ("All is well. `<pass/>`", "All is well."),
        ("I read <password/>.", "I read <password/>."),
        ("", ""),
    ] {
        let said = said(whole, false);
        assert_eq!((said.words.as_str(), said.passed), (words, false), "{whole:?}");
    }
}

#[test]
fn a_sign_that_comes_in_does_not_show_by_its_first_letters() {
    for part in ["", "<", "<pa", "<pass/", "`<pas", "< PASS", "&lt;pa", "```\n<pass/>\n"] {
        let said = said(part, true);
        assert_eq!((said.words.as_str(), said.passed), ("", false), "{part:?}");
    }
    assert_eq!(said("One line.\n<p", true).words, "One line.");
    assert_eq!(said("a <b", true).words, "a <b");
    assert_eq!(said("It ends with <p", false).words, "It ends with <p", "a message that ends so ends so");
}
