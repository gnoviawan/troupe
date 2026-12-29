//! The table of "for whom a message is", line by line.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use serde_json::json;

use super::*;

const HOUR: i64 = 60 * 60 * 1000;

/// Mia and Leo, and a second Mia for the orders; the group "Shop team" with Mia
/// as its lead, "Market" without one, and "Family", which keeps to itself. Raka
/// was let go.
fn crew() -> CrewState {
    crew_of(json!([
        member("mia", "Mia", "Customer care"),
        member("leo", "Leo", "Books"),
        member("bima", "Bima", ""),
    ]))
}

fn member(id: &str, name: &str, title: &str) -> serde_json::Value {
    json!({ "id": id, "name": name, "title": title, "brain": { "agentId": "agent" } })
}

fn crew_of(members: serde_json::Value) -> CrewState {
    let ids: Vec<_> = members
        .as_array()
        .unwrap()
        .iter()
        .map(|member| member["id"].clone())
        .collect();
    let mut crew = CrewState {
        members: serde_json::from_value(members).unwrap(),
        ..CrewState::default()
    };
    crew.groups = serde_json::from_value(json!([
        { "id": "shop", "name": "Shop team", "members": ids, "lead": "mia" },
        { "id": "market", "name": "Market", "members": ids },
        { "id": "family", "name": "Family", "members": ids, "lead": "mia", "keepsToItself": true },
        { "id": "old", "name": "Old shop", "members": ids, "lead": "mia", "archived": true },
    ]))
    .unwrap();
    crew.retained_chats = serde_json::from_value(json!([
        { "chatId": "c", "memberId": "raka", "name": "Raka" },
    ]))
    .unwrap();
    crew
}

fn typed(typed: &str) -> Asked<'_> {
    Asked {
        typed,
        at: 100 * HOUR,
        ..Asked::default()
    }
}

/// The key of the one who gets it.
fn one(asked: &Asked<'_>, crew: &CrewState) -> String {
    match whom(asked, crew) {
        Whom::One(to) => to.key(),
        other => panic!("{:?} goes to {other:?}", asked.typed),
    }
}

fn asks(asked: &Asked<'_>, crew: &CrewState) -> Vec<(String, String)> {
    match whom(asked, crew) {
        Whom::Ask(choices) => choices
            .into_iter()
            .map(|choice| (choice.words, choice.to.key()))
            .collect(),
        other => panic!("{:?} goes to {other:?}", asked.typed),
    }
}

fn nobody(asked: &Asked<'_>, crew: &CrewState) -> Nobody {
    match whom(asked, crew) {
        Whom::None(nobody) => nobody,
        other => panic!("{:?} goes to {other:?}", asked.typed),
    }
}

fn pairs(all: &[(&str, &str)]) -> Vec<(String, String)> {
    let pair = |(words, to): &(&str, &str)| (words.to_string(), to.to_string());
    all.iter().map(pair).collect()
}

#[test]
fn an_answer_goes_to_whom_the_message_was_about_whatever_name_it_has() {
    let answers = |key: &str| Asked {
        answers: Some(To::of_key(key)),
        ..typed("Leo, and the price?")
    };
    assert_eq!(one(&answers("mia"), &crew()), "mia");
    assert_eq!(one(&answers("#shop/leo"), &crew()), "#shop/leo");
    assert_eq!(one(&answers("#shop"), &crew()), "#shop");
    let raka = Nobody::Left(Some("Raka".to_string()));
    assert_eq!(nobody(&answers("raka"), &crew()), raka);
    assert_eq!(nobody(&answers("#shop/raka"), &crew()), raka);
    assert_eq!(nobody(&answers("#gone"), &crew()), Nobody::GroupIsGone);
    let family = Nobody::KeepsToItself("Family".to_string());
    assert_eq!(nobody(&answers("#family/mia"), &crew()), family);
}

#[test]
fn a_name_at_the_beginning_picks_and_no_name_further_on() {
    for text in [
        "Mia, did he answer?",
        "mia did he",
        "@Mia: hi",
        "  MIA",
        "Mia\nhi",
    ] {
        assert_eq!(one(&typed(text), &crew()), "mia", "{text}");
    }
    for text in [
        "Ask Mia",
        "Mia's order?",
        "Miami is far",
        "Mia-Rose called",
        "hello",
        "",
    ] {
        assert_eq!(asks(&typed(text), &crew()).len(), 3, "{text}");
    }
}

#[test]
fn a_group_gets_it_for_whom_it_names_or_for_its_lead() {
    for (text, to) in [
        ("Shop team, how was it?", "#shop"),
        ("shop team: Leo, how was it?", "#shop/leo"),
        ("Shop team, Leo, how was it?", "#shop/leo"),
        ("@Shop team @Leo and Bima, look", "#shop/leo,bima"),
        ("Shop team how is Leo", "#shop"),
        ("Market Mia, prices please", "#market/mia"),
    ] {
        assert_eq!(one(&typed(text), &crew()), to, "{text}");
    }
    let choices = [
        ("Mia", "#market/mia"),
        ("Leo", "#market/leo"),
        ("Bima", "#market/bima"),
    ];
    let asked = asks(&typed("Market, prices please"), &crew());
    assert_eq!(asked, pairs(&choices), "a group without a lead");
}

#[test]
fn a_group_that_keeps_to_itself_is_never_found() {
    let refused = nobody(&typed("Family, dinner?"), &crew());
    assert_eq!(refused, Nobody::KeepsToItself("Family".to_string()));
    // Neither is an archived one, nor one of the name of a teammate.
    assert_eq!(asks(&typed("Old shop, hello"), &crew()).len(), 3);
    let mut same = crew();
    same.groups[2].name = "Leo".to_string();
    assert_eq!(one(&typed("Leo, dinner?"), &same), "leo");
    let words = format!("{:?}", asks(&typed("dinner?"), &crew()));
    assert!(!words.contains("Family"), "{words}");
}

#[test]
fn two_of_one_name_are_asked_about_with_their_titles() {
    let crew = crew_of(json!([
        member("mia", "Mia", "Customer care"),
        member("mia-2", "mia", "Orders"),
        member("leo", "Leo", "Books"),
    ]));
    let both = [("Mia (Customer care)", "mia"), ("mia (Orders)", "mia-2")];
    assert_eq!(asks(&typed("Mia, hello"), &crew), pairs(&both));
    let in_group = [
        ("Mia (Customer care)", "#shop/mia"),
        ("mia (Orders)", "#shop/mia-2"),
    ];
    let asked = asks(&typed("Shop team, Mia, hello"), &crew);
    assert_eq!(asked, pairs(&in_group));
}

#[test]
fn the_longest_name_is_meant() {
    let mut crew = crew();
    crew.members[1].name = "Mia Rose".to_string();
    crew.groups[1].name = "Mia Rose team".to_string();
    assert_eq!(one(&typed("Mia Rose, hi"), &crew), "leo");
    assert_eq!(one(&typed("Mia, hi"), &crew), "mia");
    assert_eq!(asks(&typed("Mia Rose team, hi"), &crew).len(), 3);
}

#[test]
fn somebody_who_left_is_said_to_have_left() {
    let left = Nobody::Left(Some("Raka".to_string()));
    assert_eq!(nobody(&typed("Raka, hello"), &crew()), left);
}

#[test]
fn the_only_teammate_gets_what_names_nobody() {
    let only = crew_of(json!([member("mia", "Mia", "")]));
    assert_eq!(one(&typed("what came in today?"), &only), "mia");
    let none = CrewState::default();
    assert_eq!(nobody(&typed("hello?"), &none), Nobody::NoCrew);
}

#[test]
fn the_last_talk_goes_on_for_12_hours_unless_somebody_else_wrote() {
    let after = |hours: i64, since: &[&str]| Asked {
        last: Some((To::of_key("leo"), (100 - hours) * HOUR)),
        since: since.iter().map(|key| To::of_key(key)).collect(),
        ..typed("and the price?")
    };
    assert_eq!(one(&after(11, &[]), &crew()), "leo");
    assert_eq!(one(&after(11, &["leo"]), &crew()), "leo", "the answer");
    assert_eq!(asks(&after(12, &[]), &crew()).len(), 3);
    assert_eq!(asks(&after(1, &["leo", "mia"]), &crew()).len(), 3);
    // Whoever is written to only later is not the last one yet.
    assert_eq!(asks(&after(-1, &[]), &crew()).len(), 3);
    // Leo in the group is another talk than Leo.
    assert_eq!(asks(&after(1, &["#shop/leo"]), &crew()).len(), 3);

    let gone = Asked {
        last: Some((To::of_key("raka"), 99 * HOUR)),
        ..typed("and the price?")
    };
    assert_eq!(asks(&gone, &crew()).len(), 3, "somebody who left");
    let group = Asked {
        last: Some((To::of_key("#shop"), 99 * HOUR)),
        since: vec![To::of_key("#shop/mia")],
        ..typed("and the price?")
    };
    assert_eq!(one(&group, &crew()), "#shop");
}

#[test]
fn at_most_six_are_asked_about() {
    let many = (1..=8).map(|at| member(&format!("m{at}"), &format!("Name {at}"), ""));
    let crew = crew_of(many.collect());
    assert_eq!(asks(&typed("hello"), &crew).len(), 6);
}

#[test]
fn only_a_name_is_an_answer_to_the_question_for_whom() {
    for text in ["Mia", " @mia! ", "Shop team."] {
        assert!(is_only_a_name(text, &crew()), "{text}");
    }
    for text in ["Mia, hello", "hello", "", "Shop team Mia"] {
        assert!(!is_only_a_name(text, &crew()), "{text}");
    }
}

#[test]
fn who_gets_it_is_kept_and_read_again() {
    for key in ["mia", "#shop", "#shop/mia,leo"] {
        assert_eq!(To::of_key(key).key(), key);
    }
}
