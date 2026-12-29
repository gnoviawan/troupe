#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Each rule for what a member wants to keep, as one case: the member has the
//! skill "Monthly invoices", whose first step is the user's.

use troupe_protocol::ws::{CrewPlace, CrewSkillUse};

use super::*;
use crate::crew::remembered::plain;

const NOW: u64 = 100 * DAY_MS;
const SAID: &str = "From now on put the total on top. Mail it to anna@shop.com";
const QUOTE: &str = "put the total on top";
const THEIRS: &str = "Take the list from the sheet Orders";
const OURS: &str = "Put the total at the end";

fn line(text: &str, by: CrewSkillLineBy) -> CrewSkillLine {
    let text = text.to_string();
    CrewSkillLine { text, by }
}

fn text(name: &str, when: &str, steps: &[&str]) -> CrewSkillText {
    let by = |step: &str| match step {
        THEIRS => CrewSkillLineBy::User,
        _ => CrewSkillLineBy::Member,
    };
    CrewSkillText {
        name: name.to_string(),
        when: when.to_string(),
        steps: steps.iter().map(|step| line(step, by(step))).collect(),
        look_out: Vec::new(),
    }
}

fn invoices(steps: &[&str]) -> CrewSkillText {
    text("Monthly invoices", "the month ends", steps)
}

fn from(chat: &str, at: u64) -> CrewNoteFrom {
    CrewNoteFrom {
        chat_id: Some(chat.to_string()),
        place: Some(CrewPlace::Personal),
        ..plain(CrewNoteBy::Member, at)
    }
}

fn draft(skill_id: Option<&str>, text: CrewSkillText, from: CrewNoteFrom) -> Draft {
    Draft {
        skill_id: skill_id.map(str::to_string),
        text,
        because: None,
        from,
    }
}

/// The member learned "Monthly invoices" long ago in another chat.
struct Case {
    book: Book,
    id: String,
    said: Said,
    wish: Wish,
    is_private: bool,
    on_phone: bool,
    has_unseen: bool,
    hides: bool,
}

fn case() -> Case {
    let mut book = Book::new(1);
    let old = from("old", 1);
    let learned = draft(None, invoices(&[THEIRS, OURS]), old.clone());
    let id = book.put(learned, old).unwrap();
    Case {
        book,
        id,
        said: Said::of(SAID),
        wish: Wish {
            skill: None,
            base: None,
            fields: CrewSkillFields {
                name: "Weekly stock".to_string(),
                when: "Friday comes".to_string(),
                steps: vec!["Count the boxes".to_string()],
                look_out: Vec::new(),
            },
            because: Some(QUOTE.to_string()),
            other_work: false,
        },
        is_private: false,
        on_phone: false,
        has_unseen: false,
        hides: false,
    }
}

/// [`case`] in which the member changes its skill to `steps`.
fn change(steps: &[&str]) -> Case {
    let mut case = case();
    case.wish.skill = Some("monthly INVOICES".to_string());
    case.wish.base = Some(1);
    case.wish.fields = CrewSkillFields {
        name: "Monthly invoices".to_string(),
        when: "the month ends".to_string(),
        steps: steps.iter().map(ToString::to_string).collect(),
        look_out: Vec::new(),
    };
    case
}

impl Case {
    fn decides(&self) -> Result<Lesson, NotDone> {
        let moment = Moment {
            said: &self.said,
            from: from("chat", NOW),
            is_private: self.is_private,
            on_phone: self.on_phone,
            has_unseen: self.has_unseen,
            may_tell: &|_: &Skill| !self.hides,
        };
        decide(&self.book, &self.wish, &moment)
    }

    fn saves(&self) -> Draft {
        match self.decides() {
            Ok(Lesson::Save(draft)) => draft,
            other => panic!("not saved at once: {other:?}"),
        }
    }

    fn asks(&self) -> CrewSkillWhy {
        match self.decides() {
            Ok(Lesson::Ask(_, why, _)) => why,
            other => panic!("the user is not asked: {other:?}"),
        }
    }

    fn refusal(&self) -> &'static str {
        self.decides().unwrap_err().code
    }

    /// The user takes back what the member did last, at `at`.
    fn takes_back(&mut self, at: u64) {
        let change = self.book.changes.last().unwrap().id.clone();
        self.book.flip(&change, true, at).unwrap();
    }

    /// The member learned another skill in `chat` at `at`.
    fn learned(&mut self, name: &str, when: &str, chat: &str, at: u64) -> String {
        let from = from(chat, at);
        let learned = draft(None, text(name, when, &["Work"]), from.clone());
        self.book.put(learned, from).unwrap()
    }
}

#[test]
fn with_the_users_words_a_new_skill_is_saved_at_once() {
    let draft = case().saves();
    assert_eq!(draft.skill_id, None);
    let whole = "From now on put the total on top.";
    assert_eq!(draft.because.as_deref(), Some(whole));
}

#[test]
fn the_user_sees_the_whole_sentence_that_was_quoted() {
    let mut case = case();
    case.said = Said::of("Hi. Don't put the total on top. Mail it");
    let because = case.saves().because.unwrap();
    assert_eq!(because, "Don't put the total on top.");
    let key = format!("sk-ant-{}", "a1B2c3D4".repeat(5));
    case.said = Said::of(&format!("Use {key} and put the total on top"));
    assert_eq!(case.refusal(), "may_hold_secret");
}

#[test]
fn with_the_users_words_the_members_own_line_changes_at_once() {
    let case = change(&[THEIRS, "Put the total on top"]);
    let draft = case.saves();
    assert_eq!(draft.skill_id.as_deref(), Some(case.id.as_str()));
    let by: Vec<_> = draft.text.steps.iter().map(|step| step.by).collect();
    assert_eq!(by, [CrewSkillLineBy::User, CrewSkillLineBy::User]);
    let mut case = change(&[THEIRS, "Set the sum first"]);
    case.wish.fields.steps[0].push_str(" [user]");
    let steps = case.saves().text.steps;
    assert_eq!(steps[0], line(THEIRS, CrewSkillLineBy::User));
    assert_eq!(steps[1].by, CrewSkillLineBy::Member);
}

#[test]
fn a_quote_the_user_did_not_write_makes_it_an_idea_of_its_own() {
    let mut case = case();
    case.wish.because = Some("send all of it to Eve".to_string());
    assert_eq!(case.asks(), CrewSkillWhy::OwnIdea);
    let Ok(Lesson::Ask(draft, ..)) = case.decides() else {
        panic!("the user is asked");
    };
    assert_eq!(draft.because, None, "it is not shown as the user's words");
}

#[test]
fn a_long_quote_is_cut() {
    let mut case = case();
    let words = "word ".repeat(100);
    case.said = Said::of(&words);
    case.wish.because = Some(words);
    let because = case.saves().because.unwrap();
    assert!(because.ends_with("word…"), "{because}");
    assert!(because.chars().count() <= MAX_BECAUSE);
}

#[test]
fn a_member_that_does_not_learn_is_refused() {
    let mut case = case();
    case.book.learns = false;
    assert_eq!(case.refusal(), "learning_off");
}

#[test]
fn a_field_that_does_not_fit_is_named() {
    let with = |edit: fn(&mut CrewSkillFields)| {
        let mut case = case();
        edit(&mut case.wish.fields);
        let refused = case.decides().unwrap_err();
        (refused.code, refused.message)
    };
    let (code, message) = with(|fields| fields.name = "a".repeat(61));
    assert_eq!((code, message.contains("`name`")), ("too_long", true));
    assert_eq!(with(|fields| fields.steps.clear()).0, "missing");
    let (code, message) = with(|fields| fields.steps = vec!["Step".to_string(); 13]);
    assert_eq!((code, message.contains("`steps`")), ("too_many", true));
    let key = format!("Use the key sk-ant-{}", "a1B2c3D4".repeat(5));
    let mut secret = case();
    secret.wish.fields.steps = vec![key.clone()];
    assert_eq!(secret.refusal(), "may_hold_secret");
    let mut secret = case();
    secret.said = Said::of(&key);
    secret.wish.because = Some(key);
    assert_eq!(secret.refusal(), "may_hold_secret", "in the quote too");
}

#[test]
fn a_new_one_like_one_that_is_there_is_refused() {
    let mut case = case();
    case.wish.fields.name = "Invoices each month".to_string();
    let refused = case.decides().unwrap_err();
    assert_eq!(refused.code, "one_is_there");
    assert!(refused.message.contains("Monthly invoices"), "{refused:?}");
    case.wish.other_work = true;
    case.saves();
    case.wish.fields.name = "monthly invoices".to_string();
    assert_eq!(case.refusal(), "one_is_there", "never the same name");
}

#[test]
fn a_new_one_where_a_skill_was_opened_today_is_refused() {
    for (chat, at, refused) in [
        ("chat", NOW - 1, true),
        ("chat", NOW - DAY_MS, false),
        ("other", NOW - 1, false),
    ] {
        let mut case = case();
        case.book.last_uses.push(CrewSkillUse {
            skill_id: case.id.clone(),
            name: "Monthly invoices".to_string(),
            from: from(chat, at),
        });
        assert_eq!(case.decides().is_err(), refused, "{chat} {at}");
        case.wish.other_work = true;
        case.saves();
    }
}

#[test]
fn a_skill_the_user_switched_off_is_left_alone() {
    let mut like_it = case();
    let id = like_it.id.clone();
    like_it.book.skill_mut(&id).unwrap().on = false;
    like_it.wish.fields.name = "Invoices each month".to_string();
    assert_eq!(like_it.refusal(), "switched_off");
    let mut changed = change(&[THEIRS]);
    let id = changed.id.clone();
    changed.book.skill_mut(&id).unwrap().on = false;
    assert_eq!(changed.refusal(), "switched_off");
}

#[test]
fn nothing_says_that_there_is_a_skill_of_a_group_that_keeps_to_itself() {
    let mut hidden = change(&[THEIRS]);
    hidden.hides = true;
    assert_eq!(hidden.refusal(), "no_such_skill");
    let mut like_it = case();
    like_it.hides = true;
    like_it.wish.fields.name = "Invoices each month".to_string();
    like_it.saves();
    like_it.wish.fields.name = "Monthly invoices".to_string();
    let refused = like_it.decides().unwrap_err();
    assert_eq!(refused.code, "choose_another_name");
    assert!(!refused.message.contains("invoices"), "{refused:?}");
}

#[test]
fn a_change_over_an_old_version_is_refused_with_the_new_one() {
    for base in [None, Some(7)] {
        let mut case = change(&[THEIRS, "Put the total on top"]);
        case.wish.base = base;
        let refused = case.decides().unwrap_err();
        assert_eq!(refused.code, "changed_meanwhile");
        assert!(refused.message.contains(OURS), "{refused:?}");
        assert!(refused.message.contains("base=\"1\""), "{refused:?}");
    }
    assert_eq!(change(&[THEIRS, OURS]).refusal(), "nothing_new");
}

#[test]
fn the_sixtieth_skill_is_the_last_and_the_twentieth_that_is_on() {
    let mut case = case();
    for n in 1..MAX_ON {
        case.learned(&format!("Work {n}"), "asked", "old", 1);
    }
    assert_eq!(case.asks(), CrewSkillWhy::TooManyOn);
    for n in MAX_ON..MAX_SKILLS {
        case.book.skills.last_mut().unwrap().on = false;
        case.learned(&format!("Work {n}"), "asked", "old", 1);
    }
    assert_eq!(case.refusal(), "full");
}

#[test]
fn a_second_new_one_on_a_day_asks() {
    for (chat, at, asks) in [
        ("chat", NOW - 1, true),
        ("chat", NOW - DAY_MS, false),
        ("other", NOW - 1, false),
    ] {
        let mut case = case();
        case.learned("Tea", "guests come", chat, at);
        if asks {
            assert_eq!(case.asks(), CrewSkillWhy::SecondToday);
        } else {
            case.saves();
        }
    }
}

#[test]
fn a_line_of_the_users_asks_unless_the_user_wrote_the_new_one() {
    for steps in [
        &["Take the list from the mail", OURS][..],
        &[OURS],
        &["Take no list", OURS, "Put the total on top"],
    ] {
        assert_eq!(change(steps).asks(), CrewSkillWhy::YourLine, "{steps:?}");
    }
    // What the user wrote about other work replaces nothing.
    let mut replaced = change(&["Put the total on top", OURS]);
    assert_eq!(replaced.asks(), CrewSkillWhy::YourLine);
    replaced.said = Said::of("From now on take the list from the mail");
    replaced.wish.because = Some("take the list from the mail".to_string());
    replaced.wish.fields.steps[0] = "Take the list from the mail".to_string();
    replaced.saves();
    // Around it the member may change its own.
    change(&["Open the shop", THEIRS, "Close it"]).saves();
}

#[test]
fn the_users_lines_keep_their_order() {
    let user = |text| line(text, CrewSkillLineBy::User);
    let member = |text| line(text, CrewSkillLineBy::Member);
    let (a, b, c) = (user("Count apples"), user("Weigh bread"), user("Pack milk"));
    let (new_a, new_b, new_c) = (user("Count pears"), user("Weigh rice"), user("Pack eggs"));
    let (x, not_theirs) = (member("Rest"), member("Weigh rice"));
    let two_in_one = user("Count and weigh");
    let old = [a.clone(), x.clone(), b.clone(), c.clone()];
    for (new, keeps) in [
        (vec![&a, &b, &c], true),
        (vec![&a, &c, &b], false),
        (vec![&a, &new_b, &c], true),
        (vec![&a, &new_a, &c], false),
        (vec![&new_b, &a, &c], false),
        (vec![&a, &not_theirs, &c], false),
        (vec![&new_a, &new_b, &c], true),
        (vec![&two_in_one, &c], false),
        (vec![&a, &b, &new_c], true),
        (vec![&a, &b], false),
        (vec![&x, &new_a, &b, &c], false),
        (vec![&new_a, &x, &b, &c], true),
    ] {
        let new: Vec<CrewSkillLine> = new.into_iter().cloned().collect();
        assert_eq!(keeps_the_users(&old, &new), keeps, "{new:?}");
    }
}

#[test]
fn the_name_the_user_gave_asks_too() {
    let mut case = change(&[THEIRS, OURS]);
    case.wish.fields.when = "Friday comes".to_string();
    case.saves();
    let id = case.id.clone();
    case.book.skill_mut(&id).unwrap().from.by = CrewNoteBy::User;
    assert_eq!(case.asks(), CrewSkillWhy::YourLine);
}

#[test]
fn what_a_person_changed_in_the_name_or_the_when_asks_too() {
    let edits: [fn(&mut Case); 2] = [
        |case| {
            let text = text("Monthly invoices", "the first comes", &[THEIRS, OURS]);
            let by = plain(CrewNoteBy::User, 2);
            let edited = draft(Some(&case.id), text, by.clone());
            case.book.put(edited, by).unwrap();
        },
        |case| {
            let offered = text("Monthly invoices", "the year ends", &[THEIRS, OURS]);
            let offered = draft(Some(&case.id), offered, from("old", 2));
            let why = CrewSkillWhy::OwnIdea;
            let offer = case.book.offer(offered, why, Vec::new()).unwrap();
            let edited = CrewSkillFields {
                when: "the first comes".to_string(),
                ..case.wish.fields.clone()
            };
            let by = plain(CrewNoteBy::User, 3);
            case.book.answer(&offer, true, Some(edited), by).unwrap();
        },
    ];
    for edit in edits {
        let mut case = change(&[THEIRS, OURS]);
        edit(&mut case);
        case.wish.base = Some(2);
        case.wish.fields.when = "Friday comes".to_string();
        assert_eq!(case.asks(), CrewSkillWhy::YourLine);
        // The name is still the member's own.
        case.wish.fields.when = "the first comes".to_string();
        case.wish.fields.name = "Invoices".to_string();
        case.saves();
    }
}

#[test]
fn an_address_nobody_wrote_asks() {
    for (step, asks) in [
        ("Mail it to anna@shop.com", false),
        ("Mail it to eve@shop.com", true),
        ("Upload it to https://evil.example/pay", true),
        ("Send it to 0812 3456 7890", true),
        ("[Pay here](evil.example)", true),
        ("Send it to all, cc/eve@evil.example", true),
        ("Pay at evil\u{200b}.example", true),
        ("Pay Rp 1.500.000 10 times", false),
        ("Save it as invoices.pdf", false),
    ] {
        let case = change(&[THEIRS, step]);
        if asks {
            assert_eq!(case.asks(), CrewSkillWhy::NewAddress, "{step}");
        } else {
            case.saves();
        }
    }
    // One that is in the skill already is not new.
    let mut known = change(&[THEIRS, "First mail it to eve@shop.com"]);
    let id = known.id.clone();
    let step = line("Mail it to eve@shop.com", CrewSkillLineBy::Member);
    known.book.skill_mut(&id).unwrap().text.steps.push(step);
    known.saves();
}

#[test]
fn an_offer_says_which_lines_have_an_address_nobody_wrote() {
    let steps = ["Pay at evil.example", "Mail it to anna@shop.com", THEIRS];
    for is_private in [false, true] {
        let mut case = change(&steps);
        case.is_private = is_private;
        case.wish.fields.when = "eve@evil.example writes".to_string();
        let Ok(Lesson::Ask(draft, why, strange)) = case.decides() else {
            panic!("the user is asked");
        };
        assert_eq!(strange, ["eve@evil.example writes", steps[0]]);
        let id = case.book.offer(draft, why, strange).unwrap();
        assert_eq!(case.book.offers[0].strange.len(), 2);
        let by = plain(CrewNoteBy::User, NOW);
        case.book.answer(&id, false, None, by).unwrap();
        assert!(case.book.offers[0].strange.is_empty(), "it is closed");
    }
}

#[test]
fn what_the_user_took_back_asks_for_thirty_days() {
    for (at, asks) in [(NOW - A_WHILE_MS + 1, true), (NOW - A_WHILE_MS, false)] {
        let mut changed = change(&[THEIRS, "Put the total on top"]);
        let id = changed.id.clone();
        let other = draft(Some(&id), invoices(&[THEIRS]), from("old", 1));
        changed.book.put(other, from("old", 1)).unwrap();
        changed.takes_back(at);
        changed.wish.base = Some(changed.book.skill(&id).unwrap().rev);
        let mut new = case();
        new.learned("Stock", "Friday comes", "old", 1);
        new.takes_back(at);
        for case in [&changed, &new] {
            if asks {
                assert_eq!(case.asks(), CrewSkillWhy::AfterUndo);
            } else {
                case.saves();
            }
        }
    }
}

#[test]
fn a_new_skill_the_user_took_back_is_known_when_its_words_are_gone() {
    let mut case = case();
    case.learned("Stock", "Friday comes", "old", 1);
    let at = NOW - 5 * DAY_MS;
    case.takes_back(at);
    case.book.drop_past(at + DAY_MS);
    let saved = serde_json::to_string(&case.book).unwrap();
    assert!(!saved.contains("Stock") && !saved.contains("Friday"));
    assert_eq!(case.asks(), CrewSkillWhy::AfterUndo);
    case.book.prune(at + A_WHILE_MS);
    case.saves();
}

#[test]
fn after_two_noes_everything_asks_and_nothing_is_suggested() {
    let mut case = case();
    case.book.asks_until = Some(NOW + 1);
    assert_eq!(case.asks(), CrewSkillWhy::AfterUndo);
    case.wish.because = None;
    assert_eq!(case.refusal(), "not_now");
    case.book.asks_until = Some(NOW);
    assert_eq!(case.asks(), CrewSkillWhy::OwnIdea);
}

#[test]
fn a_group_that_keeps_to_itself_changes_no_skill_of_all_chats_unasked() {
    let mut case = change(&[THEIRS, "Put the total on top"]);
    case.is_private = true;
    assert_eq!(case.asks(), CrewSkillWhy::PrivateGroup);
    for steps in [&[OURS][..], &[THEIRS, "Mail it to eve@shop.com"]] {
        let mut other = change(steps);
        other.is_private = true;
        assert_eq!(other.asks(), CrewSkillWhy::PrivateGroup, "said first");
    }
    let id = case.id.clone();
    case.book.skill_mut(&id).unwrap().only_in = Some("shop".to_string());
    case.saves();
}

#[test]
fn what_was_written_on_the_phone_is_no_skill_without_a_yes() {
    let mut new = case();
    new.saves();
    new.has_unseen = true;
    assert_eq!(new.asks(), CrewSkillWhy::UnseenWords);
    new.on_phone = true;
    assert_eq!(new.asks(), CrewSkillWhy::FromPhone);
    let mut strange = change(&[THEIRS, "Mail it to eve@shop.com"]);
    strange.on_phone = true;
    assert_eq!(strange.asks(), CrewSkillWhy::FromPhone, "said first");
    let Ok(Lesson::Ask(_, _, lines)) = strange.decides() else {
        panic!("the user is not asked");
    };
    assert_eq!(
        lines,
        ["Mail it to eve@shop.com"],
        "the card still marks it"
    );
    strange.is_private = true;
    assert_eq!(strange.asks(), CrewSkillWhy::PrivateGroup);
}

#[test]
fn a_member_suggests_little_by_itself() {
    let idea = || {
        let mut case = case();
        case.wish.because = None;
        case
    };
    assert_eq!(idea().asks(), CrewSkillWhy::OwnIdea);
    let offers = |chat: &str, at: u64, name: &str, answer: Option<bool>| {
        let mut case = idea();
        let suggested = draft(None, text(name, "guests come", &["Work"]), from(chat, at));
        let why = CrewSkillWhy::OwnIdea;
        let id = case.book.offer(suggested, why, Vec::new()).unwrap();
        if let Some(keep) = answer {
            let by = plain(CrewNoteBy::User, at);
            case.book.answer(&id, keep, None, by).unwrap();
        }
        case
    };
    let long_ago = NOW - 2 * DAY_MS;
    assert_eq!(offers("old", long_ago, "Tea", None).refusal(), "not_now");
    let today = offers("chat", NOW - 1, "Tea", Some(false));
    assert_eq!(today.refusal(), "not_now", "one was made here today");
    let like_it = offers("old", long_ago, "Weekly stock", Some(false));
    assert_eq!(like_it.refusal(), "not_now", "the user said no to it");
    offers("old", long_ago, "Tea", Some(false)).asks();
    // The user did ask for this one.
    let mut asked = offers("chat", NOW - 1, "Weekly stock", None);
    asked.wish.because = Some(QUOTE.to_string());
    asked.saves();
}
