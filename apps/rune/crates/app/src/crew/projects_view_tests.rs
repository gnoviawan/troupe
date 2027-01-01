//! The projects of the crew as a person meets them: their page, the sheet, and their places on Today,
//! on About, in Code and in first run.

use rune::Runtime;

use super::tests::{keeps, press_notice, sent, with};
use super::*;
use crate::crew::apps::SettingsPage;
use crate::crew_groups_tests::{live, update};
use crate::crew_initiative_tests::{rect, text_of};
use crate::crew_routines_tests::answer;
use crate::new_project::PICKER;
use crate::tests::{present, runtime_with, tap, tap_settled};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);
/// High enough that nothing is under the fold.
const TALL: (f32, f32) = (390.0, 3000.0);
const SMALL: (f32, f32) = (320.0, 3000.0);

fn show(scene: fn(&mut State), size: (f32, f32)) -> Runtime<State> {
    let mut rt = runtime_with(live(scene), size);
    rt.settle_all();
    rt.frame(0.1);
    rt
}

fn says(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.opacity > 0.0 && e.text.as_deref() == Some(words))
}

/// How often the words are on the screen.
fn times(rt: &Runtime<State>, words: &str) -> usize {
    rt.elements().iter().filter(|e| !e.exiting && e.text.as_deref() == Some(words)).count()
}

#[test]
fn a_row_has_the_name_the_folder_and_what_goes_on() {
    for size in [DESKTOP, PHONE, SMALL] {
        let rt = show(scenes::scene, size);
        for words in ["kopi-arunika-web", "2 chats at work", "label-printer", "1 chat needs you · 1 at work", "stock-sync", "Nothing right now"] {
            assert_eq!(times(&rt, words), 1, "{words} at {size:?}");
        }
        assert!(says(&rt, "Code/label-printer"), "{size:?}");
        assert_eq!(text_of(&rt, "crew-projects-means").as_deref(), Some("Your crew can read there, and asks you before it changes a file."));
        let cut: Vec<_> = rt.elements().into_iter().filter(|e| !e.exiting && e.text_cut).map(|e| e.text).collect();
        assert!(cut.is_empty(), "{size:?}: {cut:?}");
    }
}

#[test]
fn a_row_is_named_with_what_goes_on_there() {
    let rt = show(scenes::scene, DESKTOP);
    let names: Vec<String> = rt.elements().into_iter().filter(|e| e.key.as_deref().is_some_and(|key| key.starts_with("crew-project-open-"))).filter_map(|e| e.label).collect();
    for name in ["Open label-printer in Code. 1 chat needs you · 1 at work", "Open stock-sync in Code. Nothing right now"] {
        assert!(names.iter().any(|known| known == name), "{name}: {names:?}");
    }
}

#[test]
fn a_finger_has_room_for_each_press() {
    let rt = show(scenes::scene, SMALL);
    for key in ["crew-project-open-shop", "crew-project-take-shop", sheet::ADD] {
        let at = rect(&rt, key);
        assert!(at[2] >= 43.5 && at[3] >= 43.5 && at[0] >= 0.0 && at[0] + at[2] <= SMALL.0, "{key}: {at:?}");
    }
}

#[test]
fn a_row_goes_at_once_and_undo_brings_it_back() {
    for size in [DESKTOP, PHONE] {
        let mut rt = runtime_with(with(&["shop", "labels"]), size);
        rt.settle_all();
        tap(&mut rt, "crew-project-take-shop");
        assert!(!present(&rt, "crew-project-shop") && present(&rt, "crew-project-labels"), "{size:?}");
        update(&mut rt, |s| keeps(s, &["labels"]));
        assert!(says(&rt, "Your crew no longer knows kopi-arunika-web") && says(&rt, "Undo"), "{size:?}");
        update(&mut rt, press_notice);
        assert!(present(&rt, "crew-project-shop"), "{size:?}");
    }
}

#[test]
fn a_press_opens_the_project_in_code_at_the_chat_that_waits() {
    let mut rt = show(scenes::scene, DESKTOP);
    tap(&mut rt, "crew-project-open-labels");
    assert_eq!(rt.state.crew.mode, model::crew::WorkspaceMode::Code);
    assert!(rt.state.settings_window().is_none());
}

#[test]
fn nothing_picked_is_said_and_one_press_opens_the_sheet() {
    for size in [DESKTOP, PHONE] {
        let mut rt = show(scenes::none_scene, size);
        assert!(present(&rt, "crew-projects-none") && !present(&rt, "crew-projects-means"), "{size:?}");
        tap_settled(&mut rt, sheet::ADD);
        assert!(says(&rt, "Pick projects") || says(&rt, "Add projects"), "{size:?}");
        tap(&mut rt, "crew-projects-pick-shop");
        tap(&mut rt, "crew-projects-pick-labels");
        assert!(says(&rt, "Add 2 projects"), "{size:?}");
        tap(&mut rt, "crew-projects-add-go");
        assert_eq!(sent(&rt.state), [json!(["shop", "labels"])], "{size:?}");
        assert_eq!(times(&rt, "Adding…"), 2, "{size:?}");
        update(&mut rt, |s| keeps(s, &["shop", "labels"]));
        assert!(says(&rt, "2 chats at work") && !says(&rt, "Adding…"), "{size:?}");
    }
}

#[test]
fn what_is_gone_is_said_and_can_be_taken_away() {
    let rt = show(scenes::gone_scene, DESKTOP);
    for words in [UNNAMED, "Not in Troupe any more", "Archived in Code"] {
        assert!(says(&rt, words), "{words}");
    }
    assert!(present(&rt, "crew-project-take-old") && present(&rt, "crew-project-take-menu"));
    let opens = |key: &str| rt.elements().iter().any(|e| e.key.as_deref() == Some(key) && e.role == "button");
    assert!(opens("crew-project-open-shop") && !opens("crew-project-open-old") && !opens("crew-project-open-menu"), "no dead press");
}

#[test]
fn twelve_are_enough_and_a_watching_device_adds_none() {
    for size in [DESKTOP, TALL] {
        let rt = show(scenes::full_scene, size);
        assert!(present(&rt, "crew-projects-full") && !present(&rt, sheet::ADD), "{size:?}");

        let mut rt = show(scenes::cannot_scene, size);
        assert!(says(&rt, CANNOT_APPROVE) && !present(&rt, sheet::ADD) && present(&rt, "crew-project-take-shop"), "{size:?}");
        update(&mut rt, |s| s.device_trust.list.current_device_access = Some(DeviceAccess::ViewOnly));
        assert!(says(&rt, ONLY_WATCHES) && !present(&rt, "crew-project-take-shop"), "{size:?}");
    }
}

#[test]
fn an_older_computer_says_so_and_offers_nothing_anywhere() {
    for size in [DESKTOP, TALL] {
        let rt = show(scenes::older_scene, size);
        assert!(present(&rt, "crew-projects-older") && !present(&rt, sheet::ADD), "{size:?}");
        let places: [(fn(&mut State), &str); 3] =
            [(scenes::today_scene, "crew-today-projects"), (scenes::code_home_scene, "code-crew-projects"), (scenes::first_run_scene, "crew-first-projects-card")];
        for (scene, key) in places {
            let mut rt = show(scene, size);
            assert!(present(&rt, key), "{key} at {size:?}");
            update(&mut rt, |s| s.crew.takes.projects = model::crew_projects::CrewProjects::default());
            assert!(!present(&rt, key), "{key} at {size:?}");
        }
    }
    let mut rt = show(scenes::scene, DESKTOP);
    assert!(present(&rt, "crew-settings-nav-projects"));
    update(&mut rt, |s| {
        s.crew.takes.projects.taken = false;
        s.crew_apps.page = SettingsPage::Approvals;
    });
    assert!(!present(&rt, "crew-settings-nav-projects"), "no way to a page that does nothing");
}

#[test]
fn todays_offer_goes_for_good_with_one_press() {
    for size in [(1440.0, 1600.0), TALL] {
        let mut rt = show(scenes::today_offer_scene, size);
        tap(&mut rt, "crew-today-projects-later");
        assert!(!present(&rt, "crew-today-projects") && rt.state.crew.record().projects_put_away, "{size:?}");

        let mut rt = show(scenes::today_offer_scene, size);
        update(&mut rt, |s| s.session.projects.store.projects.clear());
        assert!(!present(&rt, "crew-today-projects"), "there is nothing to pick");
    }
}

#[test]
fn today_shows_three_and_leads_to_the_page() {
    for size in [(1440.0, 1600.0), TALL] {
        let mut rt = show(scenes::today_scene, size);
        assert!(present(&rt, "crew-today-project-stock") && !present(&rt, "crew-today-project-menu"), "{size:?}");
        tap(&mut rt, "crew-today-projects-all");
        assert!(present(&rt, "crew-projects-page"), "{size:?}");
        assert!(present(&rt, "crew-project-menu"), "{size:?}");
    }
}

#[test]
fn codes_page_leads_there_too() {
    let mut rt = show(scenes::code_home_scene, (1440.0, 1600.0));
    tap(&mut rt, "crew-today-projects-all");
    assert!(present(&rt, "crew-projects-page"));
}

#[test]
fn about_shows_what_everyone_knows_without_a_way_to_take_it_away() {
    for (scene, size) in [(scenes::about_scene as fn(&mut State), (1440.0, 1600.0)), (scenes::about_scene, TALL), (scenes::code_about_scene, (1440.0, 1600.0))] {
        let mut rt = show(scene, size);
        for key in ["crew-about-work-shop", "crew-about-work-labels", "crew-about-work-menu"] {
            assert_eq!(rt.elements().iter().filter(|e| e.key.as_deref() == Some(key)).count(), 1, "{key} at {size:?}");
        }
        let marked = if size == TALL { "Everyone\nCode/label-printer" } else { "Everyone · Code/label-printer" };
        assert!(says(&rt, marked) && says(&rt, "Code/menu-board"), "{size:?}");
        tap_settled(&mut rt, "crew-about-where-more-labels");
        let to_all = rt.state.app_words("Open Projects");
        assert!(!says(&rt, "Take away") && says(&rt, &to_all), "{size:?}");
        let mut rt = show(scene, size);
        tap_settled(&mut rt, "crew-about-where-more-menu");
        assert!(says(&rt, "Take away"), "{size:?}");
    }
}

#[test]
fn a_teammates_own_project_is_added_in_crew() {
    for size in [(1440.0, 1600.0), TALL] {
        let mut rt = show(scenes::about_scene, size);
        tap_settled(&mut rt, "crew-about-project-add");
        assert!(says(&rt, "stock-sync"), "{size:?}");
        assert_eq!(times(&rt, "label-printer"), 1, "what everyone knows is not offered, {size:?}");
        update(&mut rt, |s| s.toggle_member_list("mia", "worksIn", "stock", true));
        let last = crate::crew_about_tests::upserts(&rt.state).pop().expect("a change");
        assert_eq!(last["member"]["worksIn"], json!(["menu", "labels", "stock"]));
    }
}

#[test]
fn first_run_has_one_line_that_can_be_passed_by() {
    for size in [(1440.0, 1600.0), TALL] {
        let mut rt = show(scenes::first_run_none_scene, size);
        assert!(present(&rt, "crew-apps-open"), "the way on does not wait for it");
        tap_settled(&mut rt, "crew-first-projects-pick");
        tap(&mut rt, "crew-projects-pick-menu");
        tap(&mut rt, "crew-projects-add-go");
        assert_eq!(sent(&rt.state), [json!(["menu"])], "{size:?}");
        assert!(says(&rt, "Menu board"), "{size:?}");

        let mut rt = show(scenes::first_run_none_scene, size);
        update(&mut rt, |s| s.session.projects.store.projects.clear());
        assert!(!present(&rt, "crew-first-projects-card"), "Code has none");
    }
}

#[test]
fn a_folder_that_is_no_project_gets_a_row_with_its_tick() {
    let places: [(fn(&mut State), &str); 2] = [(scenes::none_scene, sheet::ADD), (scenes::first_run_none_scene, "crew-first-projects-pick")];
    for (scene, open) in places {
        for size in [DESKTOP, TALL] {
            let mut rt = show(scene, size);
            rt.state.session.composer.selector.acp_catalog = Some(json!({ "host": { "os": "linux" } }));
            tap_settled(&mut rt, open);
            tap_settled(&mut rt, "crew-projects-add-folder");
            assert!(rt.state.overlays.is_open(PICKER), "{size:?}");
            update(&mut rt, |s| {
                let session = s.new_project.picker.load("/srv/price-lists");
                s.folder_picker_listed(session, "/srv/price-lists", Ok(json!([])));
            });
            assert!(says(&rt, "A folder for your crew"), "{size:?}");
            tap_settled(&mut rt, "picker-select");
            assert!(says(&rt, "price-lists") && says(&rt, "Add 1 project"), "{size:?}");
        }
    }
}

#[test]
fn a_refusal_moves_nothing_and_the_row_goes() {
    let mut rt = runtime_with(with(&["shop"]), DESKTOP);
    rt.settle_all();
    let before = rect(&rt, sheet::ADD);
    update(&mut rt, |s| {
        s.pick_crew_projects();
        s.tick_project("menu");
        s.add_picked_projects();
    });
    assert!(says(&rt, "Adding…"));
    update(&mut rt, |s| answer(s, "crew_projects_set", Err(("CREW_WRITE_FAILED", "disk"))));
    rt.settle_all();
    assert!(!present(&rt, "crew-project-menu") && says(&rt, "Menu board wasn't added"));
    let after = rect(&rt, sheet::ADD);
    assert!(before.iter().zip(after).all(|(was, is)| (was - is).abs() < 1.0), "{before:?} is {after:?}");
}
