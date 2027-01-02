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
    assert_eq!(words(&["Nina"], json!({})), "is reading");
    assert_eq!(words(&["Nina", "Raka", "Bima"], json!({})), "are reading");
    let full = json!({"state": "queued", "waitsFor": "host"});
    assert_eq!(words(&["Nina"], full.clone()), "reads it when another job is done");
    assert_eq!(words(&["Nina", "Raka"], full), "read it when another job is done");
}

#[test]
fn who_reacted_is_said_in_words() {
    let reacted = |names: &[&'static str]| reacted_words(&Reaction { emoji: "\u{1F44D}".to_owned(), names: names.to_vec() });
    assert_eq!(reacted(&["Mia"]), "Mia reacted \u{1F44D}");
    assert_eq!(reacted(&["Mia", "Bima"]), "Mia and Bima reacted \u{1F44D}");
}

const PASSED: &str = "Read it and had nothing to add";

#[test]
fn a_reaction_alone_is_said_in_words_in_their_own_chat() {
    let alone = said("<react \u{1F44D}/>", false);
    assert_eq!((alone.words.as_str(), alone.passed.as_deref()), ("", Some("Reacted \u{1F44D} and had nothing to add")));
    assert_eq!(alone.reacted.as_deref(), Some("Reacted \u{1F44D}"), "before the work that is all there is to say");
    let both = said("<react \u{1F44D}/> 90 bags.", false);
    assert_eq!((both.words.trim(), both.passed), ("90 bags.", None));
    assert_eq!(said("<react \u{1F44D}", true).words, "");
}

/// However an AI writes it; `troupe_crew_words::pass` has the list.
#[test]
fn the_sign_of_a_pass_is_never_read() {
    for sign in ["<pass/>", "\n <pass /> \n", "`<pass/>`", "<PASS/>", "< pass/>", "<pass></pass>", "&lt;pass/&gt;", "(<pass/>)", "```xml\n<pass/>\n```"] {
        let said = said(sign, false);
        assert_eq!((said.words.as_str(), said.passed.as_deref()), ("", Some(PASSED)), "{sign:?}");
    }
    for (whole, words) in [
        ("Nothing from me.\n\n<pass/>", "Nothing from me."),
        ("<pass/>\nAll is well.", "All is well."),
        ("All is well. `<pass/>`", "All is well."),
        ("I read <password/>.", "I read <password/>."),
        ("", ""),
    ] {
        let said = said(whole, false);
        assert_eq!((said.words.as_str(), said.passed.as_deref()), (words, None), "{whole:?}");
    }
}

#[test]
fn a_sign_that_comes_in_does_not_show_by_its_first_letters() {
    for part in ["", "<", "<pa", "<pass/", "`<pas", "< PASS", "&lt;pa", "```\n<pass/>\n"] {
        let said = said(part, true);
        assert_eq!((said.words.as_str(), said.passed.as_deref()), ("", None), "{part:?}");
    }
    assert_eq!(said("One line.\n<p", true).words, "One line.");
    assert_eq!(said("a <b", true).words, "a <b");
    assert_eq!(said("It ends with <p", false).words, "It ends with <p", "a message that ends so ends so");
}

/// One line for a whole group, in names where there is room and in counts where there is not.
#[test]
fn one_line_says_what_everybody_does() {
    let of = |name: &str, over: Value| {
        let mut over = over;
        over["memberId"] = json!(name);
        turn(name, &over)
    };
    let at_it = |names: &[&str]| names.iter().map(|name| of(name, json!({}))).collect::<Vec<_>>();
    let words = |works: &[Turn], reads: &[Turn], waits: &[Turn]| {
        let [works, reads, waits] = [works, reads, waits].map(|turns| turns.iter().collect::<Vec<_>>());
        let AtWorkWords { full, counts, brief, named } = at_work_words(&works, &reads, &waits);
        [full, counts, brief, named]
    };
    assert_eq!(
        words(&at_it(&["Raka", "Bima"]), &at_it(&["Nina"]), &at_it(&["Mia", "Leo"])),
        [
            "Raka and Bima are working, Nina is reading, 2 waiting",
            "2 working, 1 reading, 2 waiting",
            "3 at work, 2 waiting",
            "Raka and Bima are working, Nina is reading, Mia and Leo are waiting",
        ]
    );
    assert_eq!(
        words(&[], &at_it(&["Nina", "Raka", "Mia", "Bima"]), &[]),
        ["Nina, Raka, Mia and Bima are reading", "4 reading", "4 at work", "Nina, Raka, Mia and Bima are reading"]
    );
    // Somebody with two messages to read is one of them all the same.
    assert_eq!(words(&at_it(&["Raka", "Raka"]), &[], &[])[1], "1 working");
    // Who reads once the computer has a place for it waits until then.
    let later = [of("Nina", json!({"state": "queued", "waitsFor": "host"}))];
    assert_eq!(
        words(&at_it(&["Raka"]), &later, &[])[..2],
        ["Raka is working, Nina reads it when another job is done", "1 working, 1 waiting"]
    );
}
