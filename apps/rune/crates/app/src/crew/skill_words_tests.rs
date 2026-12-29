use serde_json::{Value, json};
use troupe_protocol::ws::{CrewSkill, CrewSkillOffer, CrewSkillWhy};

use super::{first_big, offered, only_there, under, used, waits, why_asked};
use crate::State;
use crate::crew::local_time::day_and_year;
use crate::crew::{about_skills_scene, skill_offer, skill_row};
use crate::crew_groups_tests::live;

const DAY: i64 = 86_400_000;
const NEW: i64 = 5;
const OLD: i64 = 140;

fn now() -> i64 {
    crate::ids::now_ms() as i64
}

/// A skill of the person's from `added` days ago, used `uses` times, and last `last` days ago.
fn skill(added: i64, uses: u64, last: Option<i64>, fields: &Value) -> CrewSkill {
    let ago = |days: i64| now() - days * DAY;
    let mut all = json!({"from": {"by": "user", "at": ago(added)}, "uses": uses, "lastUsedAt": last.map(ago)});
    for (key, field) in fields.as_object().expect("fields") {
        all[key] = field.clone();
    }
    serde_json::from_value(skill_row("prices", "New price list", "The price changes", &all)).expect("a skill")
}

/// The day so many days ago, as the line has it.
fn on(days: i64) -> String {
    day_and_year(now() - days * DAY, now())
}

#[test]
fn the_line_says_who_made_it_and_one_thing_about_its_use() {
    let s = live(about_skills_scene);
    let (new, old, two) = (on(NEW), on(OLD), on(2));
    // Added, uses, last use, on: what Simple says, and what Detailed says about the use.
    let cases = [
        (NEW, 0, None, true, String::new(), "not used yet".to_owned()),
        (OLD, 0, None, true, "Not used yet".to_owned(), "not used yet".to_owned()),
        (OLD, 0, None, false, String::new(), "not used yet".to_owned()),
        (OLD, 1, Some(2), true, String::new(), "used once".to_owned()),
        (OLD, 4, Some(2), true, String::new(), "used 4 times".to_owned()),
        (OLD, 4, Some(OLD - 1), true, format!("Not used since {}", on(OLD - 1)), format!("used 4 times, last on {}", on(OLD - 1))),
        (OLD, 1, Some(OLD - 1), true, format!("Not used since {}", on(OLD - 1)), format!("used once, on {}", on(OLD - 1))),
        (OLD, 4, Some(OLD - 1), false, String::new(), "used 4 times".to_owned()),
        (OLD, 4, None, true, String::new(), "used 4 times".to_owned()),
    ];
    for (added, uses, last, is_on, simple, detailed) in cases {
        let skill = skill(added, uses, last, &json!({"on": is_on}));
        let made = if added == NEW { &new } else { &old };
        assert_eq!(under(&s, &skill, false, now()), simple, "{uses} uses, last {last:?}, on {is_on}");
        assert_eq!(
            under(&s, &skill, true, now()),
            format!("Added by you \u{b7} {made} \u{b7} {detailed} \u{b7} skills/new-price-list"),
            "{uses} uses, last {last:?}, on {is_on}"
        );
    }
    let recent = skill(OLD, 4, Some(2), &json!({}));
    assert_eq!(first_big(&used(&recent, now())), format!("Used 4 times, last on {two}"));
}

/// Whatever stands first has the capital, and nothing after it but a name.
#[test]
fn only_the_first_word_of_the_line_is_big() {
    let s = live(about_skills_scene);
    let mia = skill(NEW, 0, None, &json!({"givenBy": "mia"}));
    assert_eq!(under(&s, &mia, false, now()), format!("From Mia \u{b7} {}", on(NEW)));
    let board = |uses: u64, last: Option<i64>| skill(OLD, uses, last, &json!({"onlyIn": "board-team"}));
    assert_eq!(under(&s, &board(0, None), false, now()), "Only for Board team \u{b7} not used yet");
    assert_eq!(under(&s, &board(2, Some(1)), true, now()), "Only for Board team \u{b7} used 2 times \u{b7} skills/new-price-list");
    let gone = skill(NEW, 0, None, &json!({"onlyIn": "gone"}));
    assert_eq!(under(&s, &gone, false, now()), "Learned in a group that is gone");
}

/// The host lists the newest uses of everybody too. They are for the answers they were in, and the row
/// says the same with them.
#[test]
fn the_list_of_last_uses_changes_nothing_in_the_row() {
    let line = |uses: Value| {
        let mut s: State = live(about_skills_scene);
        let skill = skill(OLD, 1, Some(2), &json!({}));
        let mut frame = crate::crew::skill_frame(&[serde_json::to_value(&skill).expect("a skill")], &[]);
        frame["members"][0]["lastUses"] = uses;
        s.crew_skills_watched(&frame);
        under(&s, s.crew_ui.skills.list.skill("bima", "prices").expect("the skill"), true, now())
    };
    let from = json!({"by": "member", "at": now() - 2 * DAY, "chatId": "crew-bima", "turnId": "u1", "place": {"kind": "personal"}});
    let filled = line(json!([{"skillId": "prices", "name": "New price list", "from": from}]));
    assert_eq!(filled, line(json!([])));
    assert!(filled.contains("used once"));
}

fn asks(fields: &Value) -> CrewSkillOffer {
    serde_json::from_value(skill_offer("offer-9", fields)).expect("a suggestion")
}

#[test]
fn every_reason_to_ask_is_said_in_words() {
    let s = live(about_skills_scene);
    for (why, words) in [
        ("yourLine", "It changes or takes out a line of yours."),
        ("afterUndo", "You took back or turned down something like it before."),
        ("fromPhone", "You wrote it in Telegram, so it waits for your yes here."),
        ("unseenWords", "Bima asked because you hadn't seen what was written in Telegram."),
        ("secondToday", "It is the second new skill from one chat in a day."),
        ("ownIdea", "It is Bima's own idea."),
    ] {
        assert_eq!(offered(&s, "bima", &asks(&json!({"why": why}))), format!("Bima wants to change this skill. {words}"));
    }
    let strange = asks(&json!({"why": "newAddress", "strange": ["Pay at evil.example"]}));
    assert_eq!(offered(&s, "bima", &strange), "Bima wants to change this skill. An address or a number in it is not from you.");
    // A word of a newer host has none here, and it is no reason to show it bare.
    for why in ["tooManyOn", "somethingNew"] {
        assert_eq!(offered(&s, "bima", &asks(&json!({"why": why}))), "Bima wants to change this skill");
    }
}

/// A change of a skill that counts everywhere, learned in Board team.
fn from_the_board(why: &str) -> CrewSkillOffer {
    let from = json!({"by": "member", "at": now(), "chatId": "board-bima", "turnId": "u1", "place": {"kind": "group", "id": "board-team"}});
    asks(&json!({"why": why, "from": from}))
}

const EVERY_CHAT: &str = "This comes from Board team, which keeps to itself. Keep it and Bima uses it in every chat.";

#[test]
fn words_of_a_group_that_keeps_to_itself_say_that_they_will_count_in_every_chat() {
    let mut s = live(about_skills_scene);
    assert_eq!(why_asked(&s, "bima", &from_the_board("privateGroup")), [EVERY_CHAT]);
    s.crew.groups.clear();
    let gone = "This comes from a group that keeps to itself. Keep it and Bima uses it in every chat.";
    assert_eq!(why_asked(&s, "bima", &from_the_board("privateGroup")), [gone]);
}

#[test]
fn another_reason_does_not_hide_that_they_will_count_in_every_chat() {
    let s = live(about_skills_scene);
    assert_eq!(why_asked(&s, "bima", &from_the_board("yourLine")), [EVERY_CHAT, "It changes or takes out a line of yours."]);
    let mut strange = from_the_board("privateGroup");
    strange.strange = vec!["Pay at evil.example".to_owned()];
    assert!(offered(&s, "bima", &strange).ends_with(&format!("{EVERY_CHAT} An address or a number in it is not from you.")));
    // They stay in the group when the skill does.
    let mut stays = from_the_board("yourLine");
    stays.skill_id = Some("numbers".to_owned());
    assert_eq!(why_asked(&s, "bima", &stays), ["It changes or takes out a line of yours."]);
}

#[test]
fn a_new_skill_from_a_group_that_keeps_to_itself_says_that_it_counts_only_there() {
    let mut s = live(about_skills_scene);
    let mut new = from_the_board("privateGroup");
    new.skill_id = None;
    assert_eq!(why_asked(&s, "bima", &new), ["This comes from Board team, which keeps to itself. Keep it and Bima uses it only there."]);
    assert_eq!(only_there(&s, &new).as_deref(), Some("only for Board team"));
    // In a group that shares, a new skill counts everywhere.
    s.crew.groups[0].rest.clear();
    new.why = CrewSkillWhy::SecondToday;
    assert_eq!((why_asked(&s, "bima", &new).len(), only_there(&s, &new)), (1, None));
}

#[test]
fn a_suggestion_without_the_words_of_the_person_is_the_teammates_own_idea() {
    let s = live(about_skills_scene);
    let own = asks(&json!({"because": null, "why": "yourLine"}));
    assert_eq!(why_asked(&s, "bima", &own), ["It is Bima's own idea.", "It changes or takes out a line of yours."]);
}

#[test]
fn a_new_skill_that_finds_no_room_says_so_while_there_is_none() {
    let mut s = live(about_skills_scene);
    let new = asks(&json!({"skillId": null, "why": "tooManyOn"}));
    let say = |s: &mut State, on: usize| {
        let skills: Vec<Value> = (0..20).map(|n| skill_row(&format!("s{n}"), &format!("Skill {n}"), "It rains", &json!({"on": n < on}))).collect();
        s.crew_skills_watched(&crate::crew::skill_frame(&skills, &[]));
        why_asked(s, "bima", &new)
    };
    assert_eq!(say(&mut s, 20), ["Bima follows 20 skills already. Switch one off before you keep it."]);
    assert!(say(&mut s, 19).is_empty());
}

#[test]
fn a_skill_that_waits_for_two_reasons_says_both() {
    let s = live(about_skills_scene);
    let changed = skill(NEW, 0, None, &json!({"fileChanged": true}));
    let file = "Its file was changed on your computer";
    assert_eq!(waits(&s, "bima", &changed, None), [file]);
    let both = waits(&s, "bima", &changed, Some(&asks(&json!({"why": "ownIdea"}))));
    assert_eq!(both, ["Bima wants to change this skill. It is Bima's own idea.", file]);
    assert!(waits(&s, "bima", &skill(NEW, 0, None, &json!({})), None).is_empty());
}

#[test]
fn a_skill_made_anew_from_its_file_is_not_called_unused() {
    let anew = |days: i64| json!({"from": {"by": "unclear", "at": now() - days * DAY}});
    let lost = skill(NEW, 0, None, &anew(NEW));
    assert_eq!(used(&lost, now()), "how often it was used isn't known");
    let s = live(about_skills_scene);
    assert!(under(&s, &lost, true, now()).contains("ow often it was used isn't known"));
    assert_eq!(under(&s, &skill(OLD, 0, None, &anew(OLD)), false, now()), "", "and it is no reason to throw it out");
    assert_eq!(used(&skill(NEW, 0, None, &json!({})), now()), "not used yet");
}
