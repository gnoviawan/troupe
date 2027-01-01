#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The skills of a member, through the commands a person has and the way in for
//! what a member learns.

use std::sync::Arc;

use troupe_protocol::ws::{
    CrewPlace, CrewSkillChangeKind, CrewSkillFields, CrewSkillLine, CrewSkillLineBy,
    CrewSkillOfferState, CrewSkillText,
};

use super::*;
use crate::crew::home::LET_GO_DIR;
use crate::crew::{test_member, CrewGroupEdit};
use crate::web::watch::WatchKind;
use crate::web::ws::{outbound_channel, Outbound};
use crate::web::WsRelaySink;

#[path = "skills_files_tests.rs"]
mod files;

const FILE: &str = "skills/friday-invoices/SKILL.md";

struct Ana {
    dir: tempfile::TempDir,
    store: CrewStore,
}

fn ana() -> Ana {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    store.upsert_member(test_member("ana"), None).unwrap();
    Ana { dir, store }
}

fn fields(name: &str, steps: &[&str]) -> CrewSkillFields {
    CrewSkillFields {
        name: name.to_string(),
        when: "the week ends".to_string(),
        steps: steps.iter().map(ToString::to_string).collect(),
        look_out: vec!["Never send one twice".to_string()],
    }
}

/// What the member wants to keep: every line is its own.
fn draft(skill_id: Option<&str>, steps: &[&str], place: CrewPlace) -> Draft {
    let own = |text: &&str| CrewSkillLine {
        text: (*text).to_string(),
        by: CrewSkillLineBy::Member,
    };
    Draft {
        skill_id: skill_id.map(str::to_string),
        text: CrewSkillText {
            name: "Friday invoices".to_string(),
            when: "the week ends".to_string(),
            steps: steps.iter().map(own).collect(),
            look_out: Vec::new(),
        },
        because: Some("Do it like this from now on".to_string()),
        from: CrewNoteFrom {
            place: Some(place),
            ..plain(CrewNoteBy::Member, now_ms())
        },
    }
}

impl Ana {
    fn restarts(&mut self) {
        self.store = CrewStore::open(self.dir.path());
    }

    fn writes_new(&self, name: &str, steps: &[&str]) -> Result<CrewSkillDetail, SkillError> {
        self.store.write_skill(CrewSkillWritePayload {
            member_id: "ana".to_string(),
            skill_id: None,
            base: None,
            fields: fields(name, steps),
        })
    }

    /// The id of a new skill for Friday invoices.
    fn is_taught(&self, step: &str) -> String {
        self.writes_new("Friday invoices", &[step])
            .unwrap()
            .skill
            .id
    }

    fn writes_over(
        &self,
        id: &str,
        base: u64,
        steps: &[&str],
    ) -> Result<CrewSkillDetail, SkillError> {
        self.store.write_skill(CrewSkillWritePayload {
            member_id: "ana".to_string(),
            skill_id: Some(id.to_string()),
            base: Some(base),
            fields: fields("Friday invoices", steps),
        })
    }

    fn learns(&self, lesson: Lesson) -> String {
        let learned = self.store.learn("ana", |_| Ok::<_, SkillError>(lesson));
        learned.unwrap()
    }

    fn asked(id: &str) -> CrewSkillPayload {
        CrewSkillPayload {
            member_id: "ana".to_string(),
            skill_id: id.to_string(),
        }
    }

    fn reads(&self, id: &str) -> CrewSkillDetail {
        self.store.skill(&Self::asked(id)).unwrap()
    }

    fn steps(&self, id: &str) -> Vec<String> {
        let steps = self.reads(id).text.steps;
        steps.into_iter().map(|line| line.text).collect()
    }

    fn sets(&self, id: &str, on: Option<bool>, everywhere: Option<bool>) -> Result<(), SkillError> {
        let asked = CrewSkillSetPayload {
            member_id: "ana".to_string(),
            skill_id: Some(id.to_string()),
            on,
            everywhere,
            learns: None,
        };
        self.store.set_skill(&asked).map(|_| ())
    }

    fn answers(&self, offer: &str, keep: bool) -> Result<CrewSkillOffer, SkillError> {
        self.answers_with(offer, keep, None)
    }

    fn answers_with(
        &self,
        offer: &str,
        keep: bool,
        fields: Option<CrewSkillFields>,
    ) -> Result<CrewSkillOffer, SkillError> {
        self.store.answer_skill_offer(CrewSkillAnswerPayload {
            member_id: "ana".to_string(),
            offer_id: offer.to_string(),
            keep,
            fields,
        })
    }

    /// Answers for the file as it is now.
    fn takes_file(&self, id: &str, take: bool) -> Result<CrewSkillDetail, SkillError> {
        self.takes_seen(id, take, self.reads(id).file_hash)
    }

    fn takes_seen(
        &self,
        id: &str,
        take: bool,
        seen: Option<String>,
    ) -> Result<CrewSkillDetail, SkillError> {
        self.store.answer_skill_file(&CrewSkillFilePayload {
            member_id: "ana".to_string(),
            skill_id: id.to_string(),
            take,
            seen,
        })
    }

    fn undoes(&self, change: &str, undone: bool) -> Result<CrewSkillChange, SkillError> {
        self.store.undo_skill(&CrewSkillUndoPayload {
            change_id: change.to_string(),
            undone,
        })
    }

    fn all(&self) -> CrewSkills {
        serde_json::from_value(self.store.skills.value()).unwrap()
    }

    fn skills(&self) -> CrewMemberSkills {
        self.all().members.remove(0)
    }

    fn newest_change(&self) -> CrewSkillChange {
        self.all().changes.pop().unwrap()
    }

    fn book(&self) -> Book {
        self.store.skills.books.lock()["ana"].book.clone()
    }

    fn group(&self, keeps_to_itself: bool) {
        let group = json!({
            "id": "shop", "name": "Shop", "members": ["ana"], "keepsToItself": keeps_to_itself,
        });
        let group: CrewGroupEdit = serde_json::from_value(group).unwrap();
        self.store.upsert_group(group).unwrap();
    }

    fn home(&self) -> PathBuf {
        let id = MemberId::parse("ana").unwrap();
        self.store.homes().home_dir(&id)
    }

    fn file(&self) -> PathBuf {
        self.home().join(FILE)
    }

    fn record(&self) -> PathBuf {
        self.dir.path().join(DIR_NAME).join("ana.json")
    }

    fn saved(&self) -> Value {
        serde_json::from_str(&read(&self.record())).unwrap()
    }

    fn saves(&self, mut record: Value, but: impl FnOnce(&mut Value)) {
        but(&mut record);
        std::fs::write(self.record(), record.to_string()).unwrap();
    }
}

fn why<T: std::fmt::Debug>(refused: Result<T, SkillError>) -> CrewSkillRefused {
    match refused.unwrap_err() {
        SkillError::Refused(refused) => *refused,
        other => panic!("not a refusal of the skill: {other:?}"),
    }
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap()
}

#[test]
fn a_new_skill_has_a_readable_file_and_outlives_a_restart() {
    let mut ana = ana();
    let made = ana
        .writes_new(" Friday invoices ", &["Open the list", "", "Send them"])
        .unwrap();
    assert!(made.skill.on);
    assert_eq!(made.skill.path, "skills/friday-invoices");
    assert_eq!(ana.skills().read_only, None);
    assert_eq!(
        read(&ana.file()),
        "---\nname: friday-invoices\n\
         description: 'Friday invoices. Use when: the week ends'\n---\n\n\
         # Friday invoices\n\nUse when: the week ends\n\n\
         ## Steps\n\n1. Open the list\n2. Send them\n\n\
         ## Look out for\n\n- Never send one twice\n"
    );
    ana.restarts();
    assert_eq!(ana.reads(&made.skill.id), made);
}

#[test]
fn a_line_that_stays_keeps_its_owner() {
    let ana = ana();
    let own = draft(None, &["Open the list", "Send them"], CrewPlace::Personal);
    let id = ana.learns(Lesson::Save(own));
    let steps = ["Send them", "Open the list", "Tell me"];
    let owners: Vec<_> = ana
        .writes_over(&id, 1, &steps)
        .unwrap()
        .text
        .steps
        .into_iter()
        .map(|line| line.by)
        .collect();
    let (member, user) = (CrewSkillLineBy::Member, CrewSkillLineBy::User);
    assert_eq!(owners, [member, member, user]);
}

#[test]
fn of_two_writers_over_one_base_the_second_gets_what_is_saved() {
    let ana = ana();
    let id = ana.is_taught("Old");
    let first = ana.writes_over(&id, 1, &["First"]).unwrap();
    assert_eq!(first.skill.rev, 2);
    assert_eq!(first.earlier[0].text.steps[0].text, "Old");

    let second = ana.writes_over(&id, 1, &["Second"]);
    assert_eq!(second.as_ref().unwrap_err().code(), "REVISION_CONFLICT");
    let refused = why(second);
    assert_eq!(refused.reason, CrewSkillRefusal::ChangedSince);
    assert_eq!(refused.current.unwrap(), first);

    let again = ana.writes_over(&id, 1, &["First"]).unwrap();
    assert_eq!(again, first, "the same change sent twice is one change");
}

#[test]
fn each_kind_of_change_goes_back_and_forth() {
    let mut ana = ana();
    let own = draft(None, &["Old"], CrewPlace::Personal);
    let id = ana.learns(Lesson::Save(own));
    let learned = ana.newest_change();
    assert_eq!(learned.kind, CrewSkillChangeKind::Learned);
    assert_eq!(learned.added, ["Old"]);

    let undone = ana.undoes(&learned.id, true).unwrap();
    assert!(undone.undone && undone.can_undo && undone.rev > learned.rev);
    assert!(ana.skills().skills.is_empty());
    assert!(!ana.file().exists());
    ana.restarts();
    ana.undoes(&learned.id, false).unwrap();
    assert_eq!(ana.steps(&id), ["Old"]);
    assert!(ana.file().exists());

    let base = ana.reads(&id).skill.rev;
    ana.writes_over(&id, base, &["New"]).unwrap();
    let changed = ana.newest_change();
    assert_eq!(changed.kind, CrewSkillChangeKind::Changed);
    ana.undoes(&changed.id, true).unwrap();
    assert_eq!(ana.steps(&id), ["Old"]);
    ana.undoes(&changed.id, false).unwrap();
    assert_eq!(ana.steps(&id), ["New"]);

    let deleted = ana.store.delete_skill(&Ana::asked(&id)).unwrap();
    assert!(!ana.file().exists());
    let again = ana.store.delete_skill(&Ana::asked(&id)).unwrap();
    assert_eq!(again.id, deleted.id, "deleting twice is one change");
    ana.undoes(&deleted.id, true).unwrap();
    assert_eq!(ana.steps(&id), ["New"]);
    assert!(read(&ana.file()).contains("1. New"));
}

#[test]
fn an_undo_after_a_later_change_does_nothing() {
    let ana = ana();
    let id = ana.is_taught("One");
    ana.writes_over(&id, 1, &["Two"]).unwrap();
    let earlier = ana.newest_change();
    ana.writes_over(&id, 2, &["Three"]).unwrap();

    let refused = why(ana.undoes(&earlier.id, true));
    assert_eq!(refused.reason, CrewSkillRefusal::ChangedSince);
    assert_eq!(ana.steps(&id), ["Three"]);
    let can: Vec<_> = ana.all().changes.iter().map(|c| c.can_undo).collect();
    assert_eq!(can, [false, false, true]);
}

#[test]
fn two_noes_in_a_row_make_the_member_ask_for_a_while() {
    let ana = ana();
    let own = || draft(None, &["Old"], CrewPlace::Personal);
    let offer = ana.learns(Lesson::Ask(own(), CrewSkillWhy::OwnIdea, Vec::new()));
    ana.answers(&offer, false).unwrap();
    assert_eq!((ana.book().noes, ana.book().asks_until), (1, None));
    ana.learns(Lesson::Save(own()));
    ana.undoes(&ana.newest_change().id, true).unwrap();
    assert!(ana.book().asks_until.unwrap() > now_ms());

    let offer = ana.learns(Lesson::Ask(own(), CrewSkillWhy::AfterUndo, Vec::new()));
    ana.answers(&offer, true).unwrap();
    assert_eq!((ana.book().noes, ana.book().asks_until), (0, None));

    ana.undoes(&ana.newest_change().id, true).unwrap();
    assert_eq!(ana.book().noes, 1, "an undo of what was kept is a no too");
    ana.writes_new("Mail", &["One"]).unwrap();
    ana.undoes(&ana.newest_change().id, true).unwrap();
    assert_eq!(ana.book().noes, 1, "what a person wrote says nothing of it");
}

#[test]
fn a_person_switches_whether_the_member_learns() {
    let mut ana = ana();
    let mut asked = CrewSkillSetPayload {
        member_id: "ana".to_string(),
        skill_id: None,
        on: None,
        everywhere: None,
        learns: Some(false),
    };
    assert!(!ana.store.set_skill(&asked).unwrap().learns);
    ana.restarts();
    assert!(!ana.skills().learns);
    asked.on = Some(true);
    let two = ana.store.set_skill(&asked).unwrap_err();
    assert_eq!(two.code(), "VALIDATION_ERROR");
}

#[test]
fn an_undo_of_a_rename_brings_the_name_back() {
    let ana = ana();
    let id = ana.is_taught("One");
    let renamed = ana.store.write_skill(CrewSkillWritePayload {
        member_id: "ana".to_string(),
        skill_id: Some(id.clone()),
        base: Some(1),
        fields: fields("Invoices", &["One"]),
    });
    let renamed = renamed.unwrap().skill;
    assert_eq!(renamed.path, "skills/friday-invoices", "the folder stays");
    let change = ana.newest_change();
    assert_eq!(change.added, ["Invoices"]);

    let other = ana.writes_new("Friday invoices", &["One"]).unwrap().skill;
    ana.undoes(&change.id, true).unwrap_err();
    assert_eq!(ana.reads(&id).skill.name, "Invoices");
    ana.store.delete_skill(&Ana::asked(&other.id)).unwrap();
    ana.undoes(&change.id, true).unwrap();
    assert_eq!(ana.reads(&id).skill.name, "Friday invoices");
}

#[test]
fn letting_a_member_go_drops_its_record_and_parks_its_files() {
    let mut ana = ana();
    ana.writes_new("Friday invoices", &["One"]).unwrap();
    let record = read(&ana.record());
    ana.store.let_go("ana").unwrap();
    assert!(!ana.record().exists());
    assert!(ana.all().members.is_empty() && ana.all().changes.is_empty());
    let parked = ana.store.homes().parked_names().unwrap().remove(0);
    let parked = ana.store.homes().root().join(LET_GO_DIR).join(parked);
    assert!(read(&parked.join(FILE)).contains("1. One"));

    // The host stopped before the record was gone.
    std::fs::write(ana.record(), record).unwrap();
    ana.restarts();
    assert!(!ana.record().exists());
}

#[test]
fn a_skill_counts_only_in_the_group_that_keeps_to_itself() {
    let ana = ana();
    let only_in = || ana.skills().skills[0].only_in.clone();
    ana.group(false);
    let place = CrewPlace::Group {
        id: "shop".to_string(),
    };
    let id = ana.learns(Lesson::Save(draft(None, &["One"], place)));
    assert_eq!(only_in(), None);
    ana.group(true);
    assert_eq!(only_in().as_deref(), Some("shop"));
    ana.group(false);
    assert_eq!(only_in(), None);
    ana.group(true);

    ana.store.delete_group("shop").unwrap();
    let skill = ana.skills().skills.remove(0);
    assert!(!skill.on && skill.only_in.is_some());
    let refused = why(ana.sets(&id, Some(true), None));
    assert_eq!(refused.reason, CrewSkillRefusal::GroupIsGone);

    ana.sets(&id, None, Some(true)).unwrap();
    ana.sets(&id, Some(true), None).unwrap();
    assert_eq!(only_in(), None);
    assert!(ana.skills().skills[0].on);
}

#[test]
fn an_offer_from_a_private_group_that_is_gone_is_kept_off() {
    let ana = ana();
    ana.group(true);
    let place = CrewPlace::Group {
        id: "shop".to_string(),
    };
    let own = draft(None, &["One"], place);
    let offer = ana.learns(Lesson::Ask(own, CrewSkillWhy::PrivateGroup, Vec::new()));
    ana.store.delete_group("shop").unwrap();
    ana.answers(&offer, true).unwrap();
    let skill = ana.skills().skills.remove(0);
    assert!(!skill.on && skill.only_in.is_some());
}

#[test]
fn a_later_group_with_the_name_gets_no_skill_of_the_deleted_one() {
    let shop = || CrewPlace::Group {
        id: "shop".to_string(),
    };
    for is_private in [false, true] {
        let mut ana = ana();
        ana.group(true);
        ana.learns(Lesson::Save(draft(None, &["One"], shop())));
        let mut stock = draft(None, &["Two"], shop());
        stock.text.name = "Stock".to_string();
        let offer = ana.learns(Lesson::Ask(stock, CrewSkillWhy::PrivateGroup, Vec::new()));
        ana.store.delete_group("shop").unwrap();
        ana.group(is_private);
        ana.answers(&offer, true).unwrap();
        ana.restarts();
        let all = ana.all();
        assert_eq!(all.members[0].skills.len(), 2);
        for skill in &all.members[0].skills {
            let group = skill.only_in.as_deref();
            assert!(!skill.on && group.is_some_and(|group| group != "shop"));
            let refused = why(ana.sets(&skill.id, Some(true), None));
            assert_eq!(refused.reason, CrewSkillRefusal::GroupIsGone);
        }
        let offers = all.members[0].offers.iter().map(|offer| &offer.from);
        let mut told = offers.chain(all.changes.iter().map(|change| &change.from));
        assert!(told.all(|from| from.place != Some(shop())));
    }
}

#[test]
fn a_skill_of_a_deleted_open_group_counts_everywhere_also_with_a_later_one() {
    let mut ana = ana();
    ana.group(false);
    let shop = CrewPlace::Group {
        id: "shop".to_string(),
    };
    ana.learns(Lesson::Save(draft(None, &["One"], shop)));
    ana.store.delete_group("shop").unwrap();
    ana.group(true);
    ana.restarts();
    let skill = ana.skills().skills.remove(0);
    assert!(skill.on && skill.only_in.is_none());
}

#[test]
fn a_group_that_closes_leaves_a_skill_that_counts_everywhere() {
    let ana = ana();
    ana.group(true);
    let place = CrewPlace::Group {
        id: "shop".to_string(),
    };
    let id = ana.learns(Lesson::Save(draft(None, &["One"], place)));
    ana.sets(&id, None, Some(true)).unwrap();
    ana.group(false);
    ana.group(true);
    ana.store.delete_group("shop").unwrap();
    let skill = ana.skills().skills.remove(0);
    assert!(skill.on && skill.only_in.is_none());
}

#[test]
fn an_offer_is_kept_once() {
    let ana = ana();
    let own = draft(None, &["One"], CrewPlace::Personal);
    let offer = ana.learns(Lesson::Ask(own, CrewSkillWhy::OwnIdea, Vec::new()));
    let open = ana.skills().offers.remove(0);
    assert_eq!(open.state, CrewSkillOfferState::Open);
    assert_eq!(open.added, ["One"]);
    assert!(ana.skills().skills.is_empty());

    let kept = ana.answers(&offer, true).unwrap();
    assert_eq!(kept.state, CrewSkillOfferState::Kept);
    assert!(kept.added.is_empty(), "its words are in the text");
    let skill = ana.skills().skills.remove(0);
    assert_eq!(kept.skill_id.as_ref(), Some(&skill.id));
    assert_eq!(skill.from.by, CrewNoteBy::Member);
    assert_eq!(ana.newest_change().from.by, CrewNoteBy::User);

    assert_eq!(ana.answers(&offer, true).unwrap(), kept);
    let refused = why(ana.answers(&offer, false));
    assert_eq!(refused.reason, CrewSkillRefusal::OfferClosed);
    assert_eq!(ana.skills().skills.len(), 1);
}

#[test]
fn an_offer_is_kept_as_the_person_changed_it() {
    let ana = ana();
    let own = draft(None, &["One", "Two"], CrewPlace::Personal);
    let offer = ana.learns(Lesson::Ask(own, CrewSkillWhy::OwnIdea, Vec::new()));
    let changed = fields("Invoices", &["One", "Three"]);
    let kept = ana.answers_with(&offer, true, Some(changed)).unwrap();
    let text = ana.reads(&kept.skill_id.unwrap()).text;
    assert_eq!(text.name, "Invoices");
    let steps: Vec<_> = text.steps.iter().map(|s| (s.text.as_str(), s.by)).collect();
    let (member, user) = (CrewSkillLineBy::Member, CrewSkillLineBy::User);
    assert_eq!(steps, [("One", member), ("Three", user)]);
}

#[test]
fn an_address_in_a_line_of_the_member_is_not_the_users_when_they_change_the_line() {
    let ana = ana();
    let has = |address: &str| {
        let list = ana.store.known_addresses(address, None).unwrap();
        list.to_string().contains(address)
    };
    let step = |day: &str| format!("Send it to agus@kopilain.example on {day}");
    let own = draft(None, &[&step("Friday")], CrewPlace::Personal);
    let offer = ana.learns(Lesson::Ask(own, CrewSkillWhy::OwnIdea, Vec::new()));
    let changed = fields(
        "Invoices",
        &[&step("Monday"), "Ask sari@pasar.example first"],
    );
    let kept = ana.answers_with(&offer, true, Some(changed)).unwrap();
    assert!(!has("agus@kopilain.example"), "in an offer");
    assert!(has("sari@pasar.example"));

    let skill = ana.reads(&kept.skill_id.unwrap()).skill;
    ana.writes_over(&skill.id, skill.rev, &[&step("Sunday")])
        .unwrap();
    assert!(!has("agus@kopilain.example"), "in a skill");
}

#[test]
fn an_offer_that_waits_stays_however_many_come_after_it() {
    let mut book = Book::new(1);
    let offers = |book: &mut Book, name: &str| {
        let mut own = draft(None, &["One"], CrewPlace::Personal);
        own.text.name = name.to_string();
        let why = CrewSkillWhy::OwnIdea;
        book.offer(own, why, Vec::new()).unwrap()
    };
    let waits = offers(&mut book, "Friday invoices");
    for n in 0..60 {
        let closed = offers(&mut book, &format!("Work {n}"));
        book.answer(&closed, false, None, by_user()).unwrap();
        book.prune(now_ms());
    }
    assert_eq!((book.offers.len(), &book.offers[0].id), (50, &waits));
}

#[test]
fn an_offer_goes_when_its_skill_changes() {
    let ana = ana();
    let id = ana.is_taught("One");
    let over = draft(Some(&id), &["Two"], CrewPlace::Personal);
    let offer = ana.learns(Lesson::Ask(over, CrewSkillWhy::YourLine, Vec::new()));
    let open = ana.skills().offers.remove(0);
    assert_eq!((open.added.len(), open.removed.len()), (1, 2));
    ana.writes_over(&id, 1, &["Three"]).unwrap();
    assert_eq!(ana.skills().offers[0].state, CrewSkillOfferState::Gone);
    let refused = why(ana.answers(&offer, true));
    assert_eq!(refused.reason, CrewSkillRefusal::OfferClosed);
    assert_eq!(ana.steps(&id), ["Three"]);
}

#[test]
fn what_a_skill_may_not_hold_is_refused_with_its_field() {
    use CrewSkillRefusal::{MayHoldSecret, Missing, NameTaken, NotOneLine, TooLong, TooMany};
    let ana = ana();
    let taken = ana
        .writes_new("Friday invoices", &["One"])
        .unwrap()
        .skill
        .id;
    let long = "x".repeat(241);
    for (name, steps, field, reason) in [
        ("  ", vec!["One"], "name", Missing),
        ("Mail", vec![" "], "steps", Missing),
        ("Mail", vec![long.as_str()], "steps", TooLong),
        ("Mail", vec!["One"; 13], "steps", TooMany),
        ("Mail", vec!["One\nTwo"], "steps", NotOneLine),
        ("Mail", vec!["password=hunter2"], "steps", MayHoldSecret),
        ("FRIDAY invoices", vec!["One"], "name", NameTaken),
    ] {
        let refused = why(ana.writes_new(name, &steps));
        assert_eq!(refused.reason, reason);
        assert_eq!(refused.field.as_deref(), Some(field), "{reason:?}");
        let by = (reason == NameTaken).then_some(&taken);
        assert_eq!(refused.skill_id.as_ref(), by);
    }
    assert_eq!(ana.skills().skills.len(), 1);
}

#[test]
fn only_so_many_skills_are_on() {
    let ana = ana();
    for at in 0..MAX_ON {
        ana.writes_new(&format!("Work {at}"), &["One"]).unwrap();
    }
    let refused = why(ana.writes_new("One more", &["One"]));
    assert_eq!(refused.reason, CrewSkillRefusal::TooManyOn);

    let first = ana.skills().skills[0].id.clone();
    ana.sets(&first, Some(false), None).unwrap();
    ana.writes_new("One more", &["One"]).unwrap();
    let refused = why(ana.sets(&first, Some(true), None));
    assert_eq!(refused.reason, CrewSkillRefusal::TooManyOn);
}

#[test]
fn an_older_change_is_told_and_cannot_be_taken_back() {
    let ana = ana();
    let id = ana.is_taught("0");
    for at in 1..=20 {
        ana.writes_over(&id, at, &[at.to_string().as_str()])
            .unwrap();
    }
    let changes = ana.all().changes;
    assert_eq!(changes.len(), 21);
    assert!(changes[0].added.is_empty() && !changes[0].can_undo);
    assert_eq!(changes[1].added, ["1"]);
    assert!(changes[20].can_undo);
    assert_eq!(ana.reads(&id).earlier.len(), 5);
}

#[tokio::test]
async fn watchers_get_every_change_whole_and_no_refusal() {
    let ana = ana();
    let relay = Arc::new(WsRelaySink::new());
    crate::crew::attach_watch(&ana.store, Arc::clone(&relay));
    let (out, mut rx) = outbound_channel(16, 15);
    let state = || ana.store.skills.value();
    relay
        .watches()
        .subscribe(WatchKind::Crew, SKILLS_SCOPE, &out, state)
        .expect("subscribe");
    let Ok(Outbound::Watch(state)) = rx.try_recv() else {
        panic!("the state frame comes first");
    };
    assert_eq!(state.state_value().unwrap()["members"], json!([]));

    ana.writes_new("Friday invoices", &["One"]).unwrap();
    let Ok(Outbound::Watch(delta)) = rx.try_recv() else {
        panic!("one delta per change");
    };
    assert_eq!(delta.delta_value().unwrap(), &ana.store.skills.value());
    ana.writes_new("Friday invoices", &["One"]).unwrap_err();
    assert!(rx.try_recv().is_err(), "a refused change is not told");
}
