use serde_json::{Value, json};
use troupe_protocol::ws::{CrewSkill, CrewSkillChange, CrewSkillOfferState, WsError};

use super::{Skills, Status};

const FIXTURES: &str = include_str!("../../../../../crates/troupe-protocol/fixtures/handwritten.json");
const TURN: &str = "crew-5b0c7c1e-4a3f-4a56-8f0e-2f3f0c1f7a11";

/// The first frame of the scope as the contract has it.
fn frame() -> Value {
    let all: Vec<Value> = serde_json::from_str(FIXTURES).expect("fixtures");
    let state = all.into_iter().find(|one| one["name"] == "crew.skills.state").expect("the state");
    state["frame"]["state"].clone()
}

fn known() -> Skills {
    let mut out = Skills::default();
    out.replace(&frame());
    out
}

fn refused(code: &str) -> WsError {
    WsError { code: code.into(), message: String::new(), details: None }
}

#[test]
fn a_teammate_the_host_does_not_name_has_no_skills_and_learns() {
    let skills = known();
    assert_eq!(skills.list("ana").iter().map(|skill| skill.name.as_str()).collect::<Vec<_>>(), ["Monthly invoices", "Shop window"]);
    assert!(skills.list("ben").is_empty());
    assert_eq!(skills.learns("ben"), Some(true));
}

#[test]
fn nothing_is_said_of_a_list_that_is_not_there_yet() {
    let mut skills = Skills::default();
    assert_eq!((skills.status, skills.learns("ana")), (Status::Loading, None));
    skills.refuse(&refused("internal"));
    assert_eq!((skills.status, skills.learns("ana")), (Status::Failed, None));
    skills.replace(&frame());
    assert_eq!(skills.status, Status::Ready);
}

#[test]
fn an_older_host_has_no_skills_whichever_way_it_says_so() {
    let mut skills = known();
    skills.replace(&json!({"members": [], "groups": []}));
    assert_eq!((skills.status, skills.list("ana").len()), (Status::Unsupported, 0));
    let mut skills = Skills::default();
    skills.refuse(&refused("unsupported"));
    assert_eq!(skills.status, Status::Unsupported);
}

#[test]
fn a_host_that_cannot_answer_now_takes_nothing_away() {
    let mut skills = known();
    skills.refuse(&refused("internal"));
    assert_eq!((skills.status, skills.list("ana").len()), (Status::Ready, 2));
}

#[test]
fn only_an_open_suggestion_waits() {
    let skills = known();
    assert_eq!(skills.waiting("ana").map(|offer| offer.id.as_str()).collect::<Vec<_>>(), ["offer-1"]);
    let mut answered = skills.offer("ana", "offer-1").expect("the suggestion").clone();
    answered.state = CrewSkillOfferState::Kept;
    let mut skills = skills;
    skills.put_offer("ana", answered);
    assert_eq!(skills.waiting("ana").count(), 0);
}

#[test]
fn what_a_turn_changed_suggested_and_followed_stands_under_it() {
    let skills = known();
    let changes = |turn| skills.changes_of("chat-ana", turn, |_| false).into_iter().map(|one| one.id.as_str()).collect::<Vec<_>>();
    assert_eq!(changes(TURN), ["change-1", "change-2"]);
    assert!(changes("another").is_empty());
    assert_eq!(skills.uses_of("chat-ana", TURN, |_| false)[0].name, "Monthly invoices");
    assert!(skills.followed_in("chat-ana") && !skills.followed_in("chat-ben"));
    let offers = skills.offers_of("chat-ana", TURN, |_| false);
    assert_eq!(offers.iter().map(|(member, offer)| (*member, offer.id.as_str())).collect::<Vec<_>>(), [("ana", "offer-0")]);
}

#[test]
fn a_frame_that_was_on_its_way_does_not_take_an_undo_back() {
    let mut skills = known();
    let mut undone: CrewSkillChange = skills.change("change-2").expect("the change").clone();
    (undone.rev, undone.undone) = (9, true);
    skills.put_change(undone);
    skills.replace(&frame());
    assert!(skills.change("change-2").is_some_and(|change| change.undone));
}

#[test]
fn a_skill_that_was_answered_is_there_before_the_next_frame() {
    let mut skills = known();
    let mut new = skills.skill("ana", "skill-1").expect("the skill").clone();
    new.id = "skill-9".into();
    skills.put_skill("ben", new);
    assert_eq!(skills.list("ben").len(), 1);
    skills.drop_skill("ana", "skill-1");
    assert!(skills.skill("ana", "skill-1").is_none() && skills.skill("ana", "skill-2").is_some());
}

#[test]
fn a_skill_can_be_asked_for_where_it_counts() {
    let mut skills = known();
    let one = skills.skill("ana", "skill-1").expect("the skill").clone();
    for (id, on, only_in) in [("everywhere", true, None), ("off", false, None), ("shops", true, Some("shop".to_owned()))] {
        skills.put_skill("ben", CrewSkill { id: id.into(), on, only_in, ..one.clone() });
    }
    let usable = |group| skills.usable("ben", group).map(|skill| skill.id.as_str()).collect::<Vec<_>>();
    assert_eq!(usable(None), ["everywhere"], "their own chat");
    assert_eq!(usable(Some("launch")), ["everywhere"]);
    assert_eq!(usable(Some("shop")), ["everywhere", "shops"]);
}
