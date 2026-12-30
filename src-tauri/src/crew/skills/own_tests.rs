#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A member opens and saves its own skills from the chats it works in.

use std::sync::Arc;

use agent_client_protocol::schema::v1::{ContentBlock, TextContent};
use serde_json::json;
use troupe_crew_words::sent_by_app::ANOTHER_WAY;
use troupe_protocol::ws::{
    written_by_ai, CrewMemberSkills, CrewPlace, CrewSkillFields, CrewSkillOfferState,
    CrewSkillPayload, CrewSkillSetPayload, CrewSkillUndoPayload, CrewSkillWhy, CrewSkills,
};

use super::*;
use crate::crew::model::MemberId;
use crate::crew::remembered::WAY_BACK_MS;
use crate::crew::skills::proof::Answering;
use crate::crew::skills::typed;
use crate::crew::store::now_ms;
use crate::crew::{test_member, CrewGroupEdit};

const OWN: &str = "chat-ana";
const SHOP: &str = "chat-shop";
const SAID: &str = "From now on put the total on top";
const NAME: &str = "Monthly invoices";

struct Ana {
    store: Arc<CrewStore>,
    dir: tempfile::TempDir,
}

/// Ana works in her own chat and in one for the group "shop".
fn ana() -> Ana {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(CrewStore::open(dir.path()));
    let view = store.upsert_member(test_member("ana"), None).unwrap();
    let hire = view.state.member("ana").unwrap().created_at;
    let id = MemberId::parse("ana").unwrap();
    store.set_member_chat(&id, hire, Some(OWN)).unwrap();
    let ana = Ana { store, dir };
    ana.group(false);
    ana.store.chat_in_group("ana", "shop", SHOP);
    ana
}

fn wish(name: &str) -> Wish {
    Wish {
        skill: None,
        base: None,
        fields: CrewSkillFields {
            name: name.to_string(),
            when: "the month ends".to_string(),
            steps: vec!["Take the list".to_string()],
            look_out: Vec::new(),
        },
        because: Some("put the total on top".to_string()),
        other_work: false,
    }
}

impl Ana {
    fn group(&self, keeps_to_itself: bool) {
        let group = json!({
            "id": "shop", "name": "Shop", "members": ["ana"], "keepsToItself": keeps_to_itself,
        });
        let group: CrewGroupEdit = serde_json::from_value(group).unwrap();
        self.store.upsert_group(group).unwrap();
    }

    /// The user writes [`SAID`] in `chat`, and she answers until this ends.
    fn answers(&self, chat: &str) -> Answering {
        let turn = uuid::Uuid::new_v4().to_string();
        self.store.answers(chat, Some(&turn), None, Some(SAID))
    }

    fn learns(&self, chat: &str, wish: &Wish) -> Result<Learned, &'static str> {
        let learned = self.store.learn_own_skill(chat, wish);
        learned.map_err(|refused| refused.code)
    }

    fn opens(&self, chat: &str, name: Option<&str>) -> Result<String, &'static str> {
        let opened = self.store.open_own_skill(chat, name);
        opened.map_err(|refused| refused.code)
    }

    fn all(&self) -> CrewSkills {
        serde_json::from_value(self.store.skills.value()).unwrap()
    }

    fn skills(&self) -> CrewMemberSkills {
        self.all().members.remove(0)
    }

    fn sets(&self, on: Option<bool>, everywhere: Option<bool>, learns: Option<bool>) {
        let skill_id = learns.is_none().then(|| self.skills().skills[0].id.clone());
        let asked = CrewSkillSetPayload {
            member_id: "ana".to_string(),
            skill_id,
            on,
            everywhere,
            learns,
        };
        self.store.set_skill(&asked).unwrap();
    }

    fn told(&self, place: &Place) -> Option<String> {
        let hire = self.store.state().member("ana").unwrap().created_at;
        self.store.skills_told("ana", hire, place).0
    }

    /// All that is saved of her skills, in the record and in the files.
    fn is_saved(&self, words: &str) -> bool {
        let record = self.dir.path().join("crew-skills").join("ana.json");
        let id = MemberId::parse("ana").unwrap();
        let file = self.store.homes().home_dir(&id);
        let file = file.join("skills/monthly-invoices/SKILL.md");
        [record, file]
            .iter()
            .any(|path| std::fs::read_to_string(path).is_ok_and(|text| text.contains(words)))
    }
}

#[test]
fn what_she_learned_says_where_and_from_which_words() {
    let ana = ana();
    let answering = ana.answers(OWN);
    assert_eq!(ana.learns(OWN, &wish(NAME)), Ok(Learned::Saved));
    answering.end();
    let learned = ana.all().changes.remove(0);
    assert_eq!(learned.because.as_deref(), Some(SAID));
    assert_eq!(learned.from.chat_id.as_deref(), Some(OWN));
    assert_eq!(learned.from.place, Some(CrewPlace::Personal));
    assert_eq!(ana.skills().skills[0].name, NAME);
}

#[test]
fn only_a_member_that_answers_can_save_or_open_one() {
    let ana = ana();
    assert_eq!(ana.learns("other", &wish(NAME)), Err("not_a_member_chat"));
    assert_eq!(ana.opens("other", None), Err("not_a_member_chat"));
    assert_eq!(ana.learns(OWN, &wish(NAME)), Err("no_turn"));
    assert_eq!(ana.opens(OWN, None), Err("no_turn"));
}

#[test]
fn one_message_makes_one_skill_and_a_refusal_does_not_count() {
    let ana = ana();
    let _answering = ana.answers(OWN);
    assert_eq!(ana.learns(OWN, &wish("")), Err("missing"));
    assert_eq!(ana.learns(OWN, &wish(NAME)), Ok(Learned::Saved));
    let mut other = wish("Stock on Friday");
    other.fields.when = "the week begins".to_string();
    assert_eq!(ana.learns(OWN, &other), Err("one_per_message"));
    let more = [ContentBlock::Text(TextContent::new(
        "Count the stock like this too",
    ))];
    ana.store.user_adds(OWN, &more);
    assert_eq!(ana.learns(OWN, &other), Ok(Learned::Waits));
}

#[test]
fn an_idea_of_her_own_waits_for_the_user() {
    let ana = ana();
    let answering = ana.answers(OWN);
    let mut idea = wish(NAME);
    idea.because = None;
    assert_eq!(ana.learns(OWN, &idea), Ok(Learned::Waits));
    answering.end();
    let skills = ana.skills();
    assert!(skills.skills.is_empty());
    assert_eq!(skills.offers[0].why, CrewSkillWhy::OwnIdea);
    // The user asks for the same work, so the idea is in nobody's way.
    let _answering = ana.answers(OWN);
    assert_eq!(ana.learns(OWN, &wish(NAME)), Ok(Learned::Saved));
    assert_eq!(ana.skills().offers[0].state, CrewSkillOfferState::Gone);
}

/// "Go on" after the host stopped her, or a button that an AI drew: the user
/// pressed it, and wrote none of the words. The same when it reaches her in the
/// middle of an answer.
#[test]
fn what_a_button_sends_is_nobodys_wish_to_learn() {
    let go_on = [ContentBlock::Text(TextContent::new(ANOTHER_WAY))];
    let drawn = [serde_json::from_value(written_by_ai(SAID)).unwrap()];
    for (sent, quote) in [
        (&go_on, ANOTHER_WAY),
        (&go_on, "try another way"),
        (&go_on, "go on, but"),
        (&drawn, SAID),
        (&drawn, "put the total on top"),
    ] {
        for is_added in [false, true] {
            let ana = ana();
            let said = (!is_added).then(|| typed(sent));
            let _answering = ana.store.answers(OWN, Some("t1"), None, said.as_deref());
            if is_added {
                ana.store.user_adds(OWN, sent);
            }
            let mut wish = wish(NAME);
            wish.because = Some(quote.to_string());
            assert_eq!(ana.learns(OWN, &wish), Ok(Learned::Waits), "{quote}");
            let skills = ana.skills();
            assert!(skills.skills.is_empty());
            assert_eq!(skills.offers[0].why, CrewSkillWhy::OwnIdea);
        }
    }
}

#[test]
fn a_skill_is_opened_by_its_name_and_counted_once_for_each_answer() {
    let ana = ana();
    let answering = ana.answers(OWN);
    assert_eq!(ana.opens(OWN, None).unwrap(), "You have no skills yet.");
    ana.learns(OWN, &wish(NAME)).unwrap();
    let list = ana.opens(OWN, Some(" ")).unwrap();
    assert_eq!(list, "- Monthly invoices. Use when: the month ends");
    assert_eq!(ana.skills().skills[0].uses, 0, "the list is no use of one");
    for _ in 0..2 {
        let text = ana.opens(OWN, Some("monthly invoices")).unwrap();
        assert!(text.contains("1. Take the list"), "{text}");
    }
    answering.end();
    assert_eq!(ana.opens(OWN, Some("Tea")), Err("no_turn"));

    let _answering = ana.answers(SHOP);
    assert_eq!(ana.opens(SHOP, Some("Tea")), Err("no_such_skill"));
    ana.opens(SHOP, Some(NAME)).unwrap();
    let skills = ana.skills();
    assert_eq!(skills.skills[0].uses, 2);
    assert!(skills.skills[0].last_used_at.is_some());
    let places = skills.last_uses.into_iter().map(|used| used.from.place);
    let shop = CrewPlace::Group {
        id: "shop".to_string(),
    };
    let places: Vec<_> = places.flatten().collect();
    assert_eq!(places, [CrewPlace::Personal, shop]);
}

#[test]
fn what_is_switched_off_is_not_told_and_not_opened() {
    let ana = ana();
    let _answering = ana.answers(OWN);
    ana.learns(OWN, &wish(NAME)).unwrap();
    ana.sets(Some(false), None, None);
    assert_eq!(ana.opens(OWN, Some(NAME)), Err("switched_off"));
    assert!(!ana.told(&Place::Personal).unwrap().contains(NAME));
    ana.sets(None, None, Some(false));
    assert_eq!(ana.told(&Place::Personal), None);
    let _answering = ana.answers(OWN);
    assert_eq!(ana.learns(OWN, &wish("Tea")), Err("learning_off"));
}

/// Notes and skills go by one rule: [`CrewStore::may_tell`].
#[test]
fn what_she_learned_in_a_group_that_keeps_to_itself_is_told_only_there() {
    let ana = ana();
    ana.group(true);
    let shop = Place::Group {
        id: "shop".to_string(),
    };
    let answering = ana.answers(SHOP);
    ana.learns(SHOP, &wish(NAME)).unwrap();
    answering.end();
    let is_told = |place: &Place| ana.told(place).unwrap().contains(NAME);
    let _here = ana.answers(SHOP);
    let _there = ana.answers(OWN);
    let places = || {
        let opened = ana.opens(OWN, Some(NAME)).is_ok();
        assert_eq!(is_told(&Place::Personal), opened);
        assert!(is_told(&shop) && ana.opens(SHOP, Some(NAME)).is_ok());
        opened
    };
    assert!(!places());
    assert_eq!(ana.opens(OWN, Some(NAME)), Err("no_such_skill"));
    assert_eq!(ana.skills().skills[0].only_in.as_deref(), Some("shop"));

    ana.group(false);
    assert!(places(), "the group is open now");
    ana.group(true);
    assert!(!places());
    ana.sets(None, Some(true), None);
    assert!(places(), "a person said so");
}

#[test]
fn a_use_in_a_deleted_group_is_none_in_a_later_one() {
    let ana = ana();
    let answering = ana.answers(SHOP);
    ana.learns(SHOP, &wish(NAME)).unwrap();
    ana.opens(SHOP, Some(NAME)).unwrap();
    answering.end();
    let used_in = || ana.skills().last_uses[0].from.place.clone().unwrap();
    assert_eq!(used_in().group(), Some("shop"));
    ana.store.delete_group("shop").unwrap();
    ana.group(false);
    assert!(used_in().group().is_some_and(|group| group != "shop"));
}

#[test]
fn a_change_from_there_of_a_skill_of_all_chats_asks() {
    let ana = ana();
    let answering = ana.answers(OWN);
    ana.learns(OWN, &wish(NAME)).unwrap();
    answering.end();
    ana.group(true);
    let _answering = ana.answers(SHOP);
    let mut change = wish(NAME);
    change.skill = Some(NAME.to_string());
    change.base = Some(1);
    change.fields.steps = vec![SAID.to_string()];
    assert_eq!(ana.learns(SHOP, &change), Ok(Learned::Waits));
    assert_eq!(ana.skills().offers[0].why, CrewSkillWhy::PrivateGroup);
}

#[test]
fn the_words_of_a_skill_that_a_person_took_out_go_after_a_day() {
    let ana = ana();
    let undo = |undone: bool| {
        let change_id = ana.all().changes.remove(0).id;
        let asked = CrewSkillUndoPayload { change_id, undone };
        ana.store.undo_skill(&asked).unwrap();
    };
    let delete = || {
        let skill_id = ana.skills().skills[0].id.clone();
        let member_id = "ana".to_string();
        let asked = CrewSkillPayload {
            member_id,
            skill_id,
        };
        ana.store.delete_skill(&asked).unwrap();
    };
    // What was taken back is not learned again without a question.
    for is_undo in [false, true] {
        let answering = ana.answers(OWN);
        ana.learns(OWN, &wish(NAME)).unwrap();
        ana.opens(OWN, Some(NAME)).unwrap();
        answering.end();
        if is_undo {
            undo(true);
        } else {
            delete();
        }
        let now = now_ms();
        assert!(!ana.store.skills.has_past(now));
        assert!(ana.is_saved("Take the list"), "it can be put back");
        let later = now + WAY_BACK_MS;
        assert!(ana.store.skills.has_past(later));
        ana.store.drop_past_skills(later);
        assert!(!ana.store.skills.has_past(later));
        for words in ["Take the list", NAME, "put the total on top"] {
            assert!(!ana.is_saved(words), "{words}");
        }
        assert!(ana.all().changes.is_empty() && ana.skills().last_uses.is_empty());
    }
}

#[test]
fn a_skill_that_is_back_keeps_its_words() {
    let ana = ana();
    let answering = ana.answers(OWN);
    ana.learns(OWN, &wish(NAME)).unwrap();
    answering.end();
    let change_id = ana.all().changes.remove(0).id;
    for undone in [true, false] {
        let change_id = change_id.clone();
        let asked = CrewSkillUndoPayload { change_id, undone };
        ana.store.undo_skill(&asked).unwrap();
    }
    let later = now_ms() + 2 * WAY_BACK_MS;
    assert!(!ana.store.skills.has_past(later));
    ana.store.drop_past_skills(later);
    assert!(ana.is_saved("Take the list"));
}

#[test]
fn what_cannot_be_dropped_is_tried_again_an_hour_later() {
    let ana = ana();
    let answering = ana.answers(OWN);
    ana.learns(OWN, &wish(NAME)).unwrap();
    answering.end();
    let change_id = ana.all().changes.remove(0).id;
    let asked = CrewSkillUndoPayload {
        change_id,
        undone: true,
    };
    ana.store.undo_skill(&asked).unwrap();
    let past = now_ms() + WAY_BACK_MS;
    let has_past = || ana.store.skills.has_past(past);

    // Nothing can be saved where a file has the name of the folder.
    let (dir, aside) = (
        ana.dir.path().join("crew-skills"),
        ana.dir.path().join("aside"),
    );
    std::fs::rename(&dir, &aside).unwrap();
    std::fs::write(&dir, "").unwrap();
    ana.store.drop_past_skills(past);
    assert!(has_past());
    std::fs::remove_file(&dir).unwrap();
    std::fs::rename(&aside, &dir).unwrap();
    ana.store.drop_past_skills(past + 30_000);
    assert!(has_past(), "not every time the counts are saved");
    ana.store.drop_past_skills(past + 60 * 60 * 1000);
    assert!(!has_past());
}
