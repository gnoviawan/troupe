//! "+" in every message box of the crew: "Use a skill" and "Ask a teammate" write words that the
//! person can change, and send nothing. "Add an app…" opens the page for it.

use model::crew_skills::Status;
use rune::{Runtime, Tx};

use crate::composer::Host;
use crate::crew::skills_to_use;
use crate::crew_groups_tests::{live, says, update};
use crate::tests::{present, runtime_with, tap, tap_settled};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const BOX: &str = "composer-chat-crew-bima";
const GROUP: &str = "crew-group-box-shop-team";
const ASKS: &str = "Use your skill \"Monthly invoices\". ";

/// The scene as it is before "+" is pressed, with what Bima and Mia know.
fn drawn(scene: fn(&mut State), size: (f32, f32)) -> Runtime<State> {
    let mut s = live(scene);
    skills_to_use(&mut s);
    runtime_with(s, size)
}

fn bimas() -> Host {
    Host::Chat("crew-bima".into())
}

fn written(rt: &Runtime<State>) -> &str {
    rt.state.draft(&bimas()).map_or("", |draft| &draft.edit.text)
}

/// The group's message as Send would send it.
fn message(rt: &Runtime<State>) -> (String, Vec<String>) {
    let group = rt.state.crew.groups.iter().find(|group| group.id == "shop-team").expect("Shop team");
    rt.state.group_message(group)
}

#[test]
fn a_pick_writes_the_words_into_a_teammates_box_and_sends_nothing() {
    let mut rt = drawn(crew::chat_learned_scene, DESKTOP);
    tap_settled(&mut rt, &format!("{BOX}-add"));
    assert!(says(&rt, "Attach a file") && says(&rt, "Use a skill") && !says(&rt, "Packing list for wholesale orders"));
    tap_settled(&mut rt, &format!("{BOX}-add-menu-item1"));
    assert!(says(&rt, "Packing list for wholesale orders") && says(&rt, "When a cafe orders more than ten bags"));
    assert!(!says(&rt, "Late payers"), "it is off");
    assert!(!says(&rt, "Count the till"), "Shop team has it for itself");
    tap(&mut rt, &format!("{BOX}-skills-item0"));
    assert_eq!(written(&rt), ASKS, "it waits in the box");
    assert!(!present(&rt, &format!("{BOX}-add-menu-menu")) && !present(&rt, &format!("{BOX}-skills-menu")));
}

/// The box is drawn with every key that is typed.
#[test]
fn the_rows_are_made_while_the_submenu_is_open() {
    let mut s = live(crew::group_chat_scene);
    skills_to_use(&mut s);
    let shop = Host::Group("shop-team".into());
    for host in [bimas(), shop] {
        s.draft_mut(&host).add_open = true;
        let closed = s.box_skills(&host);
        assert!(closed.any && closed.rows.is_empty(), "{host:?}");
        assert!(s.composer_skill(&host, "skills", &mut Tx::default()));
        assert!(!s.box_skills(&host).rows.is_empty(), "{host:?}");
        assert!(s.composer_skill(&host, "skills-close", &mut Tx::default()));
        assert!(s.box_skills(&host).rows.is_empty(), "{host:?}");
    }
}

#[test]
fn the_words_go_after_what_is_written_and_only_once() {
    let mut rt = drawn(crew::chat_learned_scene, DESKTOP);
    update(&mut rt, |s| {
        s.draft_mut(&bimas()).edit.insert("November is complete now.");
        for _ in 0..2 {
            s.composer_skill(&bimas(), "skill:bima/invoices", &mut Tx::default());
        }
    });
    assert_eq!(written(&rt), format!("November is complete now.\n{ASKS}"));
}

#[test]
fn a_teammates_chat_in_code_has_it_beside_the_tools() {
    let mut rt = drawn(crew::code_chat_learned_scene, DESKTOP);
    tap_settled(&mut rt, &format!("{BOX}-add"));
    assert!(says(&rt, "Troupe tools"));
    tap_settled(&mut rt, &format!("{BOX}-add-menu-item5"));
    tap(&mut rt, &format!("{BOX}-skills-item0"));
    assert_eq!(written(&rt), ASKS);
}

#[test]
fn a_phone_has_it_in_the_add_sheet() {
    for scene in [crew::chat_learned_scene, crew::code_chat_learned_scene] {
        let mut rt = drawn(scene, PHONE);
        update(&mut rt, |s| s.open_add_sheet(&bimas()));
        rt.settle_all();
        rt.frame(2.0);
        tap_settled(&mut rt, "add-skills");
        assert!(says(&rt, "Packing list for wholesale orders") && !says(&rt, "Count the till"));
        tap(&mut rt, "add-skill-bima-invoices");
        assert_eq!(written(&rt), ASKS);
        assert!(!rt.state.overlays.is_open(crate::composer_sheet::ADD_SHEET));
    }
}

#[test]
fn a_group_asks_the_one_whose_skill_it_is() {
    for scene in [crew::group_chat_scene, crew::code_group_scene] {
        let mut rt = drawn(scene, DESKTOP);
        tap_settled(&mut rt, "crew-group-add");
        tap_settled(&mut rt, &format!("{GROUP}-add-menu-item1"));
        assert!(says(&rt, "Count the till") && says(&rt, "Answer a complaint"), "theirs, and Mia's");
        // Mia's name, her skill, Bima's name, and his.
        tap(&mut rt, &format!("{GROUP}-skills-item3"));
        let (words, mentions) = message(&rt);
        assert_eq!((words.trim_end(), mentions), ("@Bima use your skill \"Monthly invoices\".", vec!["bima".to_owned()]));
    }
}

/// The same state, as the sheet was open when the window was made wide.
#[test]
fn a_wide_window_has_the_menu_and_no_sheet() {
    let all: [(fn(&mut State), &str); 4] = [
        (crew::box_skills_scene, BOX),
        (crew::code_box_skills_scene, BOX),
        (crew::group_box_skills_scene, GROUP),
        (crew::code_group_box_skills_scene, GROUP),
    ];
    for (scene, menu) in all {
        for (size, wide) in [(PHONE, false), (DESKTOP, true)] {
            let mut rt = runtime_with(live(scene), size);
            rt.settle_all();
            rt.frame(2.0);
            assert_eq!(present(&rt, "add-skill-bima-invoices"), !wide, "the sheet at {size:?}");
            assert_eq!(present(&rt, &format!("{menu}-skills-menu")), wide, "the menu at {size:?}");
        }
    }
}

/// Two with 20 skills each, on a window that shows about a third of them.
#[test]
fn a_long_list_of_a_group_stays_in_the_window() {
    let mut rt = runtime_with(live(crew::group_box_skills_many_scene), DESKTOP);
    rt.settle_all();
    rt.frame(2.0);
    let menu = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("crew-group-box-shop-team-skills-menu")).expect("the submenu");
    let [_, top, _, height] = menu.rect;
    assert!(top >= 0.0 && top + height <= DESKTOP.1, "{top} and {height} tall");
    // Two names, and what each of them has.
    assert!(present(&rt, &format!("{GROUP}-skills-item41")), "the last one is there to be scrolled to");
}

#[test]
fn a_group_can_ask_two_for_a_skill_with_the_same_name() {
    let mut rt = drawn(crew::group_chat_scene, DESKTOP);
    let shop = Host::Group("shop-team".into());
    update(&mut rt, |s| {
        let list = &mut s.crew_ui.skills.list;
        let copy = list.skill("bima", "invoices").cloned().expect("Bima's");
        list.put_skill("mia", copy);
        for _ in 0..2 {
            for skill in ["skill:mia/replies", "skill:bima/invoices", "skill:mia/invoices"] {
                s.composer_skill(&shop, skill, &mut Tx::default());
            }
        }
    });
    let (words, mentions) = message(&rt);
    let asked = [("Mia", "Answer a complaint"), ("Bima", "Monthly invoices"), ("Mia", "Monthly invoices")];
    let asked = asked.map(|(name, skill)| format!("@{name} use your skill \"{skill}\"."));
    assert_eq!(words.trim_end(), asked.join(" "), "each once");
    assert!(mentions.contains(&"mia".to_owned()) && mentions.contains(&"bima".to_owned()));
}

#[test]
fn a_phone_shows_whose_each_skill_of_a_group_is() {
    let mut rt = drawn(crew::group_chat_scene, PHONE);
    update(&mut rt, |s| s.open_add_sheet(&Host::Group("shop-team".into())));
    rt.settle_all();
    rt.frame(2.0);
    tap_settled(&mut rt, "add-skills");
    assert!(says(&rt, "Mia") && says(&rt, "Bima") && says(&rt, "Count the till"));
    tap(&mut rt, "add-skill-mia-replies");
    assert_eq!(message(&rt).1, ["mia"]);
}

#[test]
fn without_a_skill_to_use_there_is_no_row_for_it() {
    let chat: fn(&mut State) = crew::chat_learned_scene;
    for status in [Status::Loading, Status::Failed, Status::Unsupported] {
        for (scene, add) in [(chat, format!("{BOX}-add")), (crew::group_chat_scene, "crew-group-add".to_owned())] {
            let mut rt = drawn(scene, DESKTOP);
            update(&mut rt, |s| s.crew_ui.skills.list.status = status);
            tap_settled(&mut rt, &add);
            assert!(says(&rt, "Attach a file") && !says(&rt, "Use a skill"), "{status:?}");
        }
        let mut rt = drawn(crew::chat_learned_scene, PHONE);
        update(&mut rt, |s| {
            s.crew_ui.skills.list.status = status;
            s.open_add_sheet(&bimas());
        });
        assert!(says(&rt, "Photos") && !present(&rt, "add-skills"), "{status:?}");
    }
}

/// Bima may hand work to these.
fn may_ask(rt: &mut Runtime<State>, who: &[&str]) {
    update(rt, |s| {
        let bima = s.crew.members.iter_mut().find(|m| m.id == "bima").expect("Bima");
        bima.rest.insert("canAsk".into(), serde_json::json!(who));
    });
}

#[test]
fn a_name_goes_where_the_caret_is_and_what_is_written_stays() {
    let mut rt = drawn(crew::chat_learned_scene, DESKTOP);
    may_ask(&mut rt, &["raka", "mia"]);
    update(&mut rt, |s| {
        let edit = &mut s.draft_mut(&bimas()).edit;
        edit.insert("Before you send it, for the photos");
        edit.set_caret("Before you send it,".len());
    });
    tap_settled(&mut rt, &format!("{BOX}-add"));
    tap_settled(&mut rt, &format!("{BOX}-add-menu-item2"));
    assert!(says(&rt, "Raka") && says(&rt, "Instagram") && !present(&rt, &format!("{BOX}-people-item2")), "only the two");
    tap(&mut rt, &format!("{BOX}-people-item0"));
    assert_eq!(written(&rt), "Before you send it, @Raka for the photos");
    assert!(!present(&rt, &format!("{BOX}-add-menu-menu")) && !present(&rt, &format!("{BOX}-people-menu")));
}

/// The computer refuses what a teammate hands to somebody who is not switched on for them.
#[test]
fn a_teammate_who_may_ask_nobody_has_no_row_for_it() {
    let mut rt = drawn(crew::chat_learned_scene, DESKTOP);
    tap_settled(&mut rt, &format!("{BOX}-add"));
    assert!(says(&rt, "Use a skill") && !says(&rt, "Ask a teammate"));
}

#[test]
fn a_group_asks_its_own_people() {
    let mut rt = drawn(crew::group_chat_scene, DESKTOP);
    tap_settled(&mut rt, "crew-group-add");
    assert!(!says(&rt, "Add an app…"), "an app belongs to a teammate");
    tap_settled(&mut rt, &format!("{GROUP}-add-menu-item2"));
    let people = rt.state.crew.groups.iter().find(|group| group.id == "shop-team").expect("Shop team").members.clone();
    assert!(!people.contains(&"leo".to_owned()) && !present(&rt, &format!("{GROUP}-people-item{}", people.len())));
    let at = people.iter().position(|id| id == "raka").expect("Raka");
    tap(&mut rt, &format!("{GROUP}-people-item{at}"));
    let (words, mentions) = message(&rt);
    assert_eq!((words.trim_end(), mentions), ("@Raka", vec!["raka".to_owned()]));
}

/// One list at a time, whichever was open before.
#[test]
fn the_list_of_people_takes_the_place_of_the_skills() {
    let mut s = live(crew::group_chat_scene);
    skills_to_use(&mut s);
    let shop = Host::Group("shop-team".into());
    for (what, skills, people) in [("skills", true, false), ("ask", false, true), ("skills-hover", true, false), ("skills-close", false, false)] {
        assert!(s.composer_skill(&shop, what, &mut Tx::default()));
        let list = s.box_skills(&shop);
        assert_eq!((list.open, list.people.open), (skills, people), "{what}");
        assert_eq!((list.rows.is_empty(), list.people.rows.is_empty()), (!skills, !people), "{what}");
    }
}

#[test]
fn add_an_app_opens_the_abilities_of_this_teammate() {
    let mut rt = drawn(crew::chat_learned_scene, DESKTOP);
    update(&mut rt, |s| s.draft_mut(&bimas()).edit.insert("November is complete now."));
    tap_settled(&mut rt, &format!("{BOX}-add"));
    tap_settled(&mut rt, &format!("{BOX}-add-menu-item3"));
    assert!(present(&rt, "crew-about-teammates"), "Abilities");
    assert_eq!(rt.state.about_member_id().as_deref(), Some("bima"));
    assert_eq!(written(&rt), "November is complete now.");
}

#[test]
fn a_device_that_may_only_look_adds_no_app() {
    let mut rt = drawn(crew::chat_learned_scene, DESKTOP);
    update(&mut rt, |s| s.crew.read_only = true);
    assert!(!rt.state.box_skills(&bimas()).adds_app);
}

#[test]
fn a_phone_has_the_people_and_the_app_in_the_add_sheet() {
    let mut rt = drawn(crew::chat_learned_scene, PHONE);
    may_ask(&mut rt, &["raka"]);
    update(&mut rt, |s| s.open_add_sheet(&bimas()));
    rt.settle_all();
    rt.frame(2.0);
    tap_settled(&mut rt, "add-people");
    assert!(present(&rt, "add-person-raka") && !present(&rt, "add-person-mia"));
    tap(&mut rt, "add-person-raka");
    assert_eq!(written(&rt), "@Raka ");
    assert!(!rt.state.overlays.is_open(crate::composer_sheet::ADD_SHEET));
}

#[test]
fn a_phone_opens_the_abilities_from_the_add_sheet() {
    let mut rt = drawn(crew::chat_learned_scene, PHONE);
    update(&mut rt, |s| s.open_add_sheet(&bimas()));
    rt.settle_all();
    rt.frame(2.0);
    tap_settled(&mut rt, "add-app");
    assert!(present(&rt, "crew-about-teammates"), "Abilities");
    assert!(!rt.state.overlays.is_open(crate::composer_sheet::ADD_SHEET));
}
