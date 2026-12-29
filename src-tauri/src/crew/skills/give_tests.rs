#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A person gives a skill of Ana's to others.

use serde_json::json;
use troupe_protocol::ws::{
    CrewMemberSkills, CrewNoteBy, CrewPlace, CrewSkill, CrewSkillDetail, CrewSkillFields,
    CrewSkillLine, CrewSkillLineBy, CrewSkillPayload, CrewSkillSetPayload, CrewSkillUndoPayload,
    CrewSkillWritePayload, CrewSkills,
};

use super::*;
use crate::crew::remembered::plain;
use crate::crew::skills::{Lesson, MAX_ON};
use crate::crew::store::now_ms;
use crate::crew::{test_member, CrewGroupEdit};

const NAME: &str = "Friday invoices";

struct Crew {
    dir: tempfile::TempDir,
    store: CrewStore,
}

fn crew() -> Crew {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    for id in ["ana", "ben", "eva"] {
        store.upsert_member(test_member(id), None).unwrap();
    }
    Crew { dir, store }
}

impl Crew {
    /// A person writes a skill, or changes `over`.
    fn writes(&self, member: &str, over: Option<&CrewSkill>, name: &str, step: &str) -> CrewSkill {
        let written = self.store.write_skill(CrewSkillWritePayload {
            member_id: member.to_string(),
            skill_id: over.map(|skill| skill.id.clone()),
            base: over.map(|skill| skill.rev),
            fields: CrewSkillFields {
                name: name.to_string(),
                when: "the week ends".to_string(),
                steps: vec![step.to_string()],
                look_out: Vec::new(),
            },
        });
        written.unwrap().skill
    }

    /// The member learns it in `place`, in its own words.
    fn learns(&self, member: &str, step: &str, place: CrewPlace) -> String {
        let step = CrewSkillLine {
            text: step.to_string(),
            by: CrewSkillLineBy::Member,
        };
        let draft = Draft {
            skill_id: None,
            text: CrewSkillText {
                name: NAME.to_string(),
                when: "the week ends".to_string(),
                steps: vec![step],
                look_out: Vec::new(),
            },
            because: Some("do it like this from now on".to_string()),
            from: troupe_protocol::ws::CrewNoteFrom {
                place: Some(place),
                ..plain(CrewNoteBy::Member, now_ms())
            },
        };
        let lesson = Lesson::Save(draft);
        let learned = self.store.learn(member, |_| Ok::<_, SkillError>(lesson));
        learned.unwrap()
    }

    fn gives(
        &self,
        skill: &str,
        to: &[&str],
        on_same: Option<CrewSkillOnSame>,
    ) -> Result<Vec<CrewSkillGift>, SkillError> {
        let given = self.store.give_skill(&CrewSkillGivePayload {
            member_id: "ana".to_string(),
            skill_id: skill.to_string(),
            to: to.iter().map(ToString::to_string).collect(),
            on_same,
        });
        given.map(|given| given.gifts)
    }

    fn all(&self) -> CrewSkills {
        serde_json::from_value(self.store.skills.value()).unwrap()
    }

    fn skills(&self, member: &str) -> Vec<CrewSkill> {
        let is_theirs = |one: &CrewMemberSkills| one.member_id == member;
        let theirs = self.all().members.into_iter().find(is_theirs);
        theirs.map_or_else(Vec::new, |one| one.skills)
    }

    fn names(&self, member: &str) -> Vec<String> {
        let skills = self.skills(member).into_iter();
        skills.map(|skill| skill.name).collect()
    }

    fn reads(&self, member: &str, skill: &str) -> CrewSkillDetail {
        let asked = CrewSkillPayload {
            member_id: member.to_string(),
            skill_id: skill.to_string(),
        };
        self.store.skill(&asked).unwrap()
    }

    fn step(&self, member: &str, skill: &str) -> String {
        self.reads(member, skill).text.steps.remove(0).text
    }

    fn group(&self, member: &str) {
        let group = json!({
            "id": "shop", "name": "Shop", "members": [member], "keepsToItself": true,
        });
        let group: CrewGroupEdit = serde_json::from_value(group).unwrap();
        self.store.upsert_group(group).unwrap();
    }
}

fn in_shop() -> CrewPlace {
    CrewPlace::Group {
        id: "shop".to_string(),
    }
}

fn why(refused: SkillError) -> CrewSkillRefusal {
    match refused {
        SkillError::Refused(refused) => refused.reason,
        other => panic!("not a refusal of the skill: {other:?}"),
    }
}

#[test]
fn each_copy_is_its_members_own_from_then_on() {
    let mut crew = crew();
    let skill = crew.learns("ana", "Open the list", CrewPlace::Personal);
    let gifts = crew.gives(&skill, &["ben", "eva"], None).unwrap();
    assert!(gifts
        .iter()
        .all(|gift| gift.state == CrewSkillGiftState::Given));

    let bens = crew.skills("ben").remove(0);
    assert_eq!(gifts[0].skill_id.as_ref(), Some(&bens.id));
    assert_ne!(bens.id, skill);
    assert!(bens.on && bens.only_in.is_none());
    assert_eq!(bens.given_by.as_deref(), Some("ana"));
    assert_eq!(bens.from.by, CrewNoteBy::User, "only a person gives");
    let copy = crew.reads("ben", &bens.id);
    assert_eq!(
        copy.text,
        crew.reads("ana", &skill).text,
        "also whose line it is"
    );

    let anas = crew.skills("ana").remove(0);
    crew.writes("ana", Some(&anas), NAME, "Ana's way");
    crew.writes("ben", Some(&bens), NAME, "Ben's way");
    assert_eq!(crew.step("ana", &skill), "Ana's way");
    assert_eq!(crew.step("ben", &bens.id), "Ben's way");
    let evas = crew.skills("eva").remove(0).id;
    assert_eq!(crew.step("eva", &evas), "Open the list");

    crew.store.let_go("ana").unwrap();
    crew.store = CrewStore::open(crew.dir.path());
    assert_eq!(crew.step("ben", &bens.id), "Ben's way");
    assert_eq!(crew.skills("eva")[0].given_by.as_deref(), Some("ana"));
}

#[test]
fn a_skill_of_a_group_that_keeps_to_itself_is_not_given() {
    let crew = crew();
    crew.group("ana");
    let skill = crew.learns("ana", "Open the list", in_shop());
    let refused = crew.gives(&skill, &["ben"], None).unwrap_err();
    assert_eq!(refused.code(), "VALIDATION_ERROR");
    assert_eq!(why(refused), CrewSkillRefusal::OnlyInGroup);
    assert!(crew.skills("ben").is_empty());

    let everywhere = CrewSkillSetPayload {
        member_id: "ana".to_string(),
        skill_id: Some(skill.clone()),
        on: None,
        everywhere: Some(true),
        learns: None,
    };
    crew.store.set_skill(&everywhere).unwrap();
    crew.gives(&skill, &["ben"], None).unwrap();
    assert_eq!(crew.names("ben"), [NAME]);
}

#[test]
fn a_skill_with_that_name_stays_until_the_person_picks() {
    let crew = crew();
    let anas = crew.writes("ana", None, NAME, "Ana's way").id;
    let bens = crew.writes("ben", None, "friday INVOICES", "Ben's way");
    let gifts = crew.gives(&anas, &["ben", "eva"], None).unwrap();
    assert_eq!(gifts[0].state, CrewSkillGiftState::SameName);
    assert_eq!(gifts[0].skill_id.as_ref(), Some(&bens.id));
    assert_eq!(gifts[1].state, CrewSkillGiftState::Given);
    assert_eq!(crew.skills("ben"), [bens], "nothing is written over");

    let both = Some(CrewSkillOnSame::Both);
    let first = crew.gives(&anas, &["ben"], both).unwrap();
    let copy = "Friday invoices (from Member ana)";
    assert_eq!(crew.names("ben"), ["friday INVOICES", copy]);
    let again = crew.gives(&anas, &["ben"], both).unwrap();
    assert_eq!(again, first, "the same request sent twice gives one copy");

    let now = crew.skills("ana").remove(0);
    crew.writes("ana", Some(&now), NAME, "A new way");
    crew.gives(&anas, &["ben"], both).unwrap();
    let second = "Friday invoices (from Member ana 2)";
    assert_eq!(crew.names("ben"), ["friday INVOICES", copy, second]);
}

#[test]
fn the_name_of_a_second_one_has_room_for_the_giver() {
    let crew = crew();
    let name = "Monthly invoices for all the cafes and shops in the old town";
    let anas = crew.writes("ana", None, name, "Ana's way").id;
    crew.writes("ben", None, name, "Ben's way");
    let both = Some(CrewSkillOnSame::Both);
    let gifts = crew.gives(&anas, &["ben"], both).unwrap();
    assert_eq!(gifts[0].state, CrewSkillGiftState::Given);
    let copy = crew.names("ben").remove(1);
    let short = "Monthly invoices for all the cafes and sho (from Member ana)";
    assert_eq!(copy, short);
}

#[test]
fn what_took_the_place_of_another_can_be_undone() {
    let crew = crew();
    let anas = crew.writes("ana", None, NAME, "Ana's way").id;
    let bens = crew.learns("ben", "Ben's way", CrewPlace::Personal);
    let before = crew.reads("ben", &bens);
    let replace = Some(CrewSkillOnSame::Replace);
    let gifts = crew.gives(&anas, &["ben"], replace).unwrap();
    assert_eq!(gifts[0].skill_id.as_ref(), Some(&bens));
    let after = crew.reads("ben", &bens);
    assert_eq!(after.text.steps[0].text, "Ana's way");
    assert_eq!(after.skill.given_by.as_deref(), Some("ana"));
    assert_eq!(after.because, None, "it was said of the other words");
    assert_eq!(after.earlier[0].text, before.text);

    let change = gifts[0].change_id.clone().unwrap();
    let flip = |undone: bool| {
        let change_id = change.clone();
        let asked = CrewSkillUndoPayload { change_id, undone };
        crew.store.undo_skill(&asked).unwrap();
        crew.reads("ben", &bens)
    };
    let back = flip(true);
    assert_eq!(back.text, before.text);
    assert_eq!(back.because, before.because);
    assert_eq!(back.skill.given_by, None);
    assert_eq!(back.skill.from, before.skill.from);
    assert_eq!(flip(false).skill.given_by.as_deref(), Some("ana"));

    let again = crew.gives(&anas, &["ben", "eva"], replace).unwrap();
    let changes: Vec<_> = again.iter().map(|gift| &gift.change_id).collect();
    assert_eq!(changes, [&None, &None], "nothing went for these");
}

#[test]
fn a_gift_says_whether_it_is_followed() {
    let crew = crew();
    let anas = crew.writes("ana", None, NAME, "Ana's way").id;
    let bens = crew.writes("ben", None, NAME, "Ben's way").id;
    let off = CrewSkillSetPayload {
        member_id: "ben".to_string(),
        skill_id: Some(bens),
        on: Some(false),
        everywhere: None,
        learns: None,
    };
    crew.store.set_skill(&off).unwrap();
    let asked = crew.gives(&anas, &["ben", "eva"], None).unwrap();
    assert_eq!((asked[0].on, asked[1].on), (None, Some(true)));

    let replace = Some(CrewSkillOnSame::Replace);
    for came in ["over one that is off", "they have these words"] {
        let gift = crew.gives(&anas, &["ben"], replace).unwrap().remove(0);
        assert_eq!(gift.state, CrewSkillGiftState::Given, "{came}");
        assert_eq!(gift.on, Some(false), "{came}");
    }
}

#[test]
fn a_gift_does_not_take_the_place_of_a_groups_skill() {
    let crew = crew();
    let anas = crew.writes("ana", None, NAME, "Ana's way").id;
    crew.group("ben");
    let bens = crew.learns("ben", "The shop's way", in_shop());
    let replace = Some(CrewSkillOnSame::Replace);
    let gift = crew.gives(&anas, &["ben"], replace).unwrap().remove(0);
    assert_eq!(gift.state, CrewSkillGiftState::Refused);
    assert_eq!(gift.reason, Some(CrewSkillRefusal::OnlyInGroup));
    assert_eq!(crew.step("ben", &bens), "The shop's way");

    let both = Some(CrewSkillOnSame::Both);
    crew.gives(&anas, &["ben"], both).unwrap();
    let copy = crew.skills("ben").remove(1);
    assert_eq!(copy.only_in, None);
}

#[test]
fn one_who_cannot_have_it_keeps_nobody_else_from_it() {
    let crew = crew();
    let skill = crew.writes("ana", None, NAME, "Ana's way").id;
    for at in 0..MAX_ON {
        crew.writes("ben", None, &format!("Work {at}"), "Ben's way");
    }
    let gifts = crew.gives(&skill, &["ben", "nobody", "eva"], None).unwrap();
    let came: Vec<_> = gifts.iter().map(|gift| (gift.state, gift.reason)).collect();
    let refused = |why| (CrewSkillGiftState::Refused, Some(why));
    assert_eq!(
        came,
        [
            refused(CrewSkillRefusal::TooManyOn),
            refused(CrewSkillRefusal::MemberIsGone),
            (CrewSkillGiftState::Given, None),
        ]
    );
    assert_eq!(crew.skills("ben").len(), MAX_ON);
    assert_eq!(crew.names("eva"), [NAME]);
}
