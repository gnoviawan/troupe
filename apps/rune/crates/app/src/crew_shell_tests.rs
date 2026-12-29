//! Crew's rail and phone chrome against the design: counts, section lines, tabs and headers.
use rune::Runtime;
use serde_json::json;

use crate::tests::{present, runtime_with, tap, tap_settled};
use crate::{State, crew};
use model::crew::CrewPage;

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);

fn label(rt: &Runtime<State>, key: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .and_then(|e| e.label)
}

fn x_of(rt: &Runtime<State>, words: &str) -> f32 {
    rt.elements()
        .iter()
        .find(|e| e.text.as_deref() == Some(words) && !e.exiting && e.rect[0] < 248.0)
        .unwrap_or_else(|| panic!("no text {words}"))
        .rect[0]
}

fn shows(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

fn phone(scene: fn(&mut State)) -> Runtime<State> {
    let mut s = State::default();
    scene(&mut s);
    runtime_with(s, PHONE)
}

#[test]
fn the_rail_counts_each_waiting_chat_or_request_once() {
    let mut s = State::default();
    crew::today_waiting_scene(&mut s);
    // Leo's request also marks his chat; the Code chat is not the crew's.
    s.rail
        .live
        .activity
        .replace(json!({"sessions":{"crew-leo":{"needsYou":true},"code-chat":{"needsYou":true}}}))
        .unwrap();
    let rt = runtime_with(s, DESKTOP);
    assert_eq!(
        label(&rt, "crew-nav-Today-count").as_deref(),
        Some("3 things need you")
    );
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.role == "heading" && e.text.as_deref() == Some("3 things need you")),
        "Today says the same"
    );
    for member in ["leo", "raka", "bima"] {
        assert_eq!(
            label(&rt, &format!("crew-member-{member}-count")).as_deref(),
            Some("1 thing needs you"),
            "{member}"
        );
    }
}

#[test]
fn the_rails_sections_share_one_line() {
    let mut s = State::default();
    crew::members_scene(&mut s);
    let rt = runtime_with(s, DESKTOP);
    assert_eq!(x_of(&rt, "Groups"), 18.0);
    assert_eq!(x_of(&rt, "No groups yet"), 20.0);
}

#[test]
fn the_phone_tabs_mark_the_page_and_crew_opens_the_list() {
    let mut rt = phone(crew::first_scene);
    for tab in ["Today", "Crew", "Schedule"] {
        assert!(present(&rt, &format!("crew-phone-tab-{tab}")), "{tab}");
    }
    let ink = |rt: &Runtime<State>, words: &str| {
        rt.elements()
            .into_iter()
            .find(|e| {
                e.text.as_deref() == Some(words)
                    && !e.exiting
                    && e.path.contains(&format!("crew-phone-tab-{words}"))
            })
            .and_then(|e| e.text_color)
            .expect("a tab label")
    };
    assert_ne!(ink(&rt, "Today"), ink(&rt, "Schedule"));
    tap_settled(&mut rt, "crew-phone-tab-Schedule");
    assert_eq!(rt.state.crew.crew_page, CrewPage::Schedule);
    assert_ne!(ink(&rt, "Today"), ink(&rt, "Schedule"));
    assert_eq!(ink(&rt, "Today"), ink(&rt, "Crew"));
    tap_settled(&mut rt, "crew-phone-tab-Crew");
    assert!(present(&rt, "crew-people") && present(&rt, "crew-member-mia"));
    assert!(present(&rt, "crew-phone-tabs"), "the list is a page like the others");
    assert_ne!(ink(&rt, "Crew"), ink(&rt, "Today"));
}

#[test]
fn a_phone_chat_has_one_header_and_a_way_back() {
    let mut rt = phone(crew::phone_scene);
    assert!(present(&rt, "crew-member-head"));
    assert!(!present(&rt, "crew-phone-header"), "one header, not two");
    assert!(!present(&rt, "crew-phone-tabs"), "a chat takes the screen");
    tap(&mut rt, "crew-member-back");
    assert_eq!(rt.state.crew.crew_page, CrewPage::Today);
    assert!(present(&rt, "crew-phone-header") && present(&rt, "crew-phone-tabs"));

    let rt = phone(crew::about_scene);
    assert!(present(&rt, "crew-about-bar"));
    assert!(
        !present(&rt, "crew-phone-header"),
        "About has its own header"
    );
    assert!(!present(&rt, "crew-phone-tabs"), "a way back, and no tabs");
}

#[test]
fn a_phone_shows_the_paused_banner_under_the_header() {
    let top = |rt: &Runtime<State>, key: &str| {
        rt.elements()
            .iter()
            .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
            .unwrap_or_else(|| panic!("{key} is on screen"))
            .rect[1]
    };
    let scenes: [(fn(&mut State), &str); 3] = [
        (crew::first_scene, "crew-phone-header"),
        (crew::phone_scene, "crew-member-head"),
        (crew::about_scene, "crew-about-bar"),
    ];
    for (scene, header) in scenes {
        let mut s = State::default();
        scene(&mut s);
        s.crew.paused_until = Some(crate::ids::now_ms() as u64 + 86_400_000);
        let rt = runtime_with(s, PHONE);
        assert!(
            top(&rt, "crew-record-banner") > top(&rt, header),
            "{header} comes first"
        );
    }
}

#[test]
fn a_phone_page_without_a_member_still_has_a_way_back() {
    let mut s = State::default();
    crew::members_scene(&mut s);
    s.crew.open_page(CrewPage::Member { id: "gone".into() });
    let mut rt = runtime_with(s, PHONE);
    tap(&mut rt, "crew-phone-back");
    assert_eq!(rt.state.crew.crew_page, CrewPage::Today);
}

#[test]
fn the_phone_hire_page_closes_from_its_header() {
    let mut rt = phone(crew::hire_scene);
    assert!(!present(&rt, "crew-phone-tabs"));
    tap(&mut rt, "crew-phone-hire-back");
    // Sari's name was typed.
    tap_settled(&mut rt, "crew-phone-hire-close");
    tap_settled(&mut rt, "confirm");
    assert!(rt.state.crew_ui.editor.is_none());
    assert!(present(&rt, "crew-phone-tabs"));
}

/// Every page of a phone that is no tab: a full size arrow that says where it goes, and no tabs.
#[test]
fn a_page_that_is_no_tab_has_a_way_back_and_no_tab_bar() {
    let pages: [(fn(&mut State), &str, &str); 11] = [
        (crew::activity_scene, "crew-phone-back", "Back to Today"),
        (crew::done_page_scene, "crew-done-back", "Back to Today"),
        (crew::settings_list_scene, "crew-phone-back", "Back to Today"),
        (crew::approval_settings_scene, "crew-phone-back", "Back to Settings"),
        (crew::initiative_settings_scene, "crew-phone-back", "Back to Settings"),
        (crew::apps_scene, "crew-phone-back", "Back to Settings"),
        (crew::routine_chat_scene, "crew-phone-back", "Back to Today"),
        (crew::simple_scene, "crew-member-back", "Back to Crew"),
        (crew::about_scene, "crew-about-back", "Back to Mia"),
        (crew::group_chat_scene, "crew-group-back", "Back to Crew"),
        (crew::hire_scene, "crew-phone-hire-back", "Back to the jobs"),
    ];
    for (scene, key, says) in pages {
        let rt = phone(scene);
        let back = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting);
        let back = back.unwrap_or_else(|| panic!("no {key} to {says}"));
        assert!(back.label.as_deref().is_some_and(|label| label.starts_with(says)), "{key}: {:?}", back.label);
        assert!(back.rect[2] >= 44.0 && back.rect[3] >= 44.0, "{says}: {:?}", back.rect);
        assert!(!present(&rt, "crew-phone-tabs"), "{says}: no tabs");
    }
}

/// The arrow's glyph is as far in as the page's words, and the title stands 6 px behind it.
#[test]
fn every_page_of_a_phone_has_its_title_at_the_same_place() {
    let pages: [(fn(&mut State), &str, &str); 6] = [
        (crew::about_scene, "crew-about-back", "Mia"),
        (crew::activity_scene, "crew-phone-back", "Activity"),
        (crew::done_page_scene, "crew-done-back", "Done without asking"),
        (crew::settings_list_scene, "crew-phone-back", "Settings"),
        (crew::code_about_scene, "crew-about-back", "Mia"),
        (crew::code_activity_scene, "code-crew-close", "Activity"),
    ];
    for (scene, back, title) in pages {
        let all = phone(scene).elements();
        let arrow = all.iter().find(|e| !e.exiting && e.key.as_deref() == Some(back)).unwrap_or_else(|| panic!("no {back}")).rect;
        let beside = |e: &&rune::ElementInfo| {
            let middle = e.rect[1] + e.rect[3] / 2.0;
            !e.exiting && e.text.as_deref() == Some(title) && middle > arrow[1] && middle < arrow[1] + arrow[3]
        };
        let x = all.iter().find(beside).unwrap_or_else(|| panic!("no {title} beside {back}")).rect[0];
        assert!((x - 38.0).abs() < 0.5, "{title} is at {x}");
        assert!(arrow[0] <= 16.0 - 8.0 && arrow[0] >= 0.0, "{title}: the arrow is at {arrow:?}");
    }
}

#[test]
fn the_crew_page_of_a_phone_leads_to_activity_settings_and_code() {
    let page = || {
        let mut rt = phone(crew::rail_phone_scene);
        assert!(present(&rt, "crew-hire-add") && !present(&rt, "crew-nav-Schedule"), "people and groups only");
        tap_settled(&mut rt, "crew-people-more");
        rt
    };
    let mut rt = page();
    tap(&mut rt, "crew-people-menu-item0");
    assert_eq!(rt.state.crew.crew_page, CrewPage::Activity);
    let mut rt = page();
    tap_settled(&mut rt, "crew-people-menu-item1");
    assert!(present(&rt, "crew-settings-list") && !present(&rt, "crew-settings-back"));
    tap(&mut rt, "crew-settings-nav-initiative");
    assert!(present(&rt, "crew-initiative-page"));
    let mut rt = page();
    rt.update(|s, _| s.switch_workspace(model::crew::WorkspaceMode::Code));
    assert!(!rt.state.in_crew());
}

/// A page of Settings starts 16 points under the bar of a phone, whichever it is.
#[test]
fn the_pages_of_settings_start_at_one_height_on_a_phone() {
    let pages: [(fn(&mut State), &str); 3] = [
        (crew::initiative_settings_scene, "crew-initiative-scroll"),
        (crew::approval_settings_scene, "crew-approvals-scroll"),
        (crew::apps_scene, "crew-apps-tools"),
    ];
    for (scene, page) in pages {
        let rt = phone(scene);
        let all = rt.elements();
        let under = |e: &&rune::ElementInfo| e.path.contains(page) && (e.text.is_some() || e.key.as_deref() == Some("crew-apps-tools"));
        let top = all.iter().filter(under).map(|e| e.rect[1]).fold(f32::MAX, f32::min);
        assert_eq!(top, ui::mobile::HEADER + 16.0, "{page}");
    }
}

/// On a phone a panel fills the window, so its bar and its title are those of a page.
#[test]
fn a_panel_over_a_phone_has_the_bar_of_a_page() {
    let panels: [(fn(&mut State), &str); 3] = [
        (crew::panel_scene, "crew-routine-panel-dialog"),
        (crew::apps_sheet_scene, "crew-app-sheet-dialog"),
        (crew::approval_rule_scene, "crew-rule-sheet-dialog"),
    ];
    for (scene, panel) in panels {
        for (size, tall, words) in [(PHONE, ui::mobile::HEADER, 16.0), (DESKTOP, ui::shell::TOP_ROW, 12.0)] {
            let mut s = State::default();
            scene(&mut s);
            let mut rt = runtime_with(s, size);
            rt.settle_all();
            rt.frame(0.016);
            let all = rt.elements();
            let panel_at = all.iter().find(|e| e.key.as_deref() == Some(panel)).expect(panel).rect;
            let part = |key: &str| all.iter().find(|e| e.path.contains(panel) && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key} of {panel}"));
            let title = part("title");
            assert_eq!(part("header").rect[3], tall, "{panel} at {size:?}");
            assert_eq!(title.text_style.as_ref().map(|style| style.size), Some(words), "{panel} at {size:?}");
            if size == PHONE {
                assert_eq!((panel_at[0], title.rect[0]), (0.0, 20.0), "{panel}: in line with the words under it");
            }
            // The words of a button without an edge stand in that line too.
            if panel != "crew-rule-sheet-dialog" {
                let foot = part("footer").path.clone();
                let words = all.iter().find(|e| e.path.starts_with(&foot) && e.text.is_some()).expect("the button's words");
                assert!((words.rect[0] - panel_at[0] - 20.0).abs() <= 1.0, "{panel} at {size:?}: {:?}", words.rect);
            }
        }
    }
}

#[test]
fn a_crew_without_people_says_so_on_its_page() {
    let mut rt = phone(crew::people_empty_scene);
    assert!(shows(&rt, "Nobody works here yet."));
    tap(&mut rt, "crew-people-hire");
    assert!(present(&rt, "crew-hire-dialog"));
}

#[test]
fn a_page_opened_from_code_leads_back_to_code() {
    let mut s = State::default();
    crew::from_code_scene(&mut s);
    let mut rt = runtime_with(s, DESKTOP);
    let back = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("crew-back-to-code")).expect("the button");
    assert!(back.rect[0] < 248.0 + 24.0 && back.rect[3] == 28.0, "first in the bar: {:?}", back.rect);
    tap(&mut rt, "crew-back-to-code");
    assert!(!rt.state.in_crew());

    let mut s = State::default();
    crew::schedule_scene(&mut s);
    assert!(!present(&runtime_with(s, DESKTOP), "crew-back-to-code"), "Crew's own way there has none");
}

#[test]
fn a_phone_shows_every_step_from_the_menu_of_the_chat() {
    let mut rt = phone(crew::simple_scene);
    assert!(!present(&rt, "crew-mode/0"));
    tap_settled(&mut rt, "crew-member-more");
    tap_settled(&mut rt, "crew-member-menu-item1");
    assert!(rt.state.crew.detailed && !present(&rt, "crew-member-menu-menu"));
    tap(&mut rt, "crew-member-about");
    assert!(present(&rt, "crew-about-page"), "the name opens About");
}

#[test]
fn the_paused_banner_stands_in_line_with_the_page_and_a_chat_has_one_line() {
    let until = |s: &mut State| s.crew.paused_until = Some(crate::ids::now_ms() as u64 + 86_400_000);
    let scenes: [fn(&mut State); 7] = [
        crew::schedule_scene,
        crew::activity_scene,
        crew::approval_settings_scene,
        crew::initiative_settings_scene,
        crew::apps_scene,
        crew::about_scene,
        crew::group_about_scene,
    ];
    for (at, scene) in scenes.into_iter().enumerate() {
        let mut s = State::default();
        scene(&mut s);
        until(&mut s);
        let rt = runtime_with(s, DESKTOP);
        let all = rt.elements();
        let banner = all.iter().find(|e| e.key.as_deref() == Some("crew-record-banner")).expect("the banner").rect;
        let under = all.iter().any(|e| (e.rect[0] - banner[0]).abs() < 0.5 && e.rect[1] >= banner[1] + banner[3] && e.rect[2] > 0.0);
        assert!(under, "scene {at}: nothing of the page starts at {}", banner[0]);
        assert!(banner[2] < 1000.0, "scene {at}: as wide as the page's column, not the pane");
    }
    for (size, tall) in [(DESKTOP, 36.0), (PHONE, 44.0)] {
        let mut s = State::default();
        crew::chat_paused_scene(&mut s);
        let rt = runtime_with(s, size);
        let line = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("crew-record-banner")).expect("the line").rect;
        assert_eq!(line[3], tall);
    }
}

#[test]
fn a_chat_that_takes_a_moment_shows_its_shape_only_then() {
    let mut s = State::default();
    crew::members_scene(&mut s);
    s.crew.open_page(CrewPage::Member { id: "mia".into() });
    s.crew.member_chat = model::crew::MemberChat::Opening { member_id: "mia".into(), attempt: 1 };
    let mut rt = runtime_with(s, DESKTOP);
    let at = |rt: &mut Runtime<State>, now: f64| {
        rt.update_if(|s, tx| s.crew_wait_tick(now, tx));
        rt.frame(now);
        present(rt, "crew-chat-shape")
    };
    assert!(!at(&mut rt, 10.0) && !at(&mut rt, 10.2), "a quick one shows nothing before the chat");
    assert!(!present(&rt, "crew-chat-waiting-box"));
    assert!(at(&mut rt, 10.31));
    assert_eq!(label(&rt, "crew-member-opening").as_deref(), Some("Opening Mia's chat"));
}

/// The shape stands where the conversation will, so nothing jumps to it from the corner.
#[test]
fn the_shape_of_a_chat_stands_in_its_column_over_a_box_that_is_off() {
    for (size, edge) in [(DESKTOP, 24.0), (PHONE, 16.0)] {
        let mut s = State::default();
        crew::chat_opening_scene(&mut s);
        let rt = runtime_with(s, size);
        let rect = |rt: &Runtime<State>, key: &str| {
            let found = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting);
            found.unwrap_or_else(|| panic!("no element keyed {key}")).rect
        };
        let (page, shape, waits) = (rect(&rt, "crew-member-opening"), rect(&rt, "crew-chat-shape"), rect(&rt, "crew-chat-waiting-box"));
        let column = (page[2] - 2.0 * edge).min(680.0);
        assert!((shape[2] - column).abs() < 1.0, "{shape:?} in {page:?}");
        let middle = |r: [f32; 4]| r[0] + r[2] / 2.0;
        assert!((middle(shape) - middle(page)).abs() < 1.0 && (middle(waits) - middle(page)).abs() < 1.0, "{shape:?} {waits:?}");
        assert!(shape[1] + shape[3] < waits[1] && waits[1] + waits[3] <= size.1, "{shape:?} over {waits:?}");
        assert!(shows(&rt, "Message Mia") && shows(&rt, "Goes to Mia"));
        let buttons: Vec<_> = rt.elements().into_iter().filter(|e| !e.exiting && e.role == "button" && e.path.contains("crew-chat-waiting-box")).collect();
        assert!(buttons.len() == 2 && buttons.iter().all(|e| e.disabled), "{}", buttons.len());
    }
}

#[test]
fn a_chat_that_is_not_there_says_whose_and_what_helps() {
    assert!(shows(&phone(crew::new_hire_opening_scene), "Leo is getting ready…"));
    let rt = phone(crew::chat_failed_scene);
    assert!(shows(&rt, "Leo's chat didn't open. Check that your computer is on, then try again."));
    assert!(present(&rt, "crew-member-retry"));
}

#[test]
fn a_routines_chat_says_who_works_in_it_and_why() {
    for size in [DESKTOP, PHONE] {
        let mut s = State::default();
        crew::routine_chat_scene(&mut s);
        let rt = runtime_with(s, size);
        assert!(shows(&rt, "From the routine “Morning inbox sweep”"));
        let head = rt.elements().into_iter().any(|e| e.text.as_deref() == Some("Mia") && e.path.contains("crew-chat-head"));
        assert!(head, "whose chat it is at {size:?}");
    }
    let mut s = State::default();
    crew::members_scene(&mut s);
    s.open_crew_chat("crew-mia");
    assert_eq!(s.crew.crew_page, CrewPage::Member { id: "mia".into() }, "a teammate's own chat is their page");
}
