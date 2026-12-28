//! Crew's pages in Code: every press stays in Code, or says that it leaves and leads back.

use model::crew::{CrewPage, WorkspaceMode};
use model::workspace::CrewTab;
use rune::{Runtime, TextEdit};

use crate::crew::code_hire::Start;
use crate::crew::code_tabs::Shown;
use crate::tests::{present, runtime_with, tap, tap_settled};
use crate::{crew, State};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);

fn scene(draw: fn(&mut State)) -> State {
    let mut s = State::default();
    draw(&mut s);
    s
}

fn says(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

fn info(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    let found = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting);
    found.unwrap_or_else(|| panic!("no element keyed {key}"))
}

fn about(s: &State) -> Option<String> {
    match s.code_crew_in_front()? {
        Shown::Page(CrewTab::About { member }) => Some(member.clone()),
        _ => None,
    }
}

#[test]
fn about_a_teammate_opens_beside_their_chat_and_back_shows_the_chat() {
    for size in [DESKTOP, PHONE] {
        let mut rt = runtime_with(scene(crew::code_working_scene), size);
        assert!(says(&rt, "About Mia") && !says(&rt, "Open in Crew"));
        tap_settled(&mut rt, "code-crew-card-about-button");
        assert_eq!(rt.state.crew.mode, WorkspaceMode::Code, "{size:?}");
        assert_eq!(about(&rt.state).as_deref(), Some("mia"), "{size:?}");
        if size == PHONE {
            tap(&mut rt, "crew-about-back");
        } else {
            assert_eq!(
                info(&rt, "tab-crew-about").label.as_deref(),
                Some("About Mia")
            );
            tap(&mut rt, "tab-close-crew-about");
        }
        assert_eq!(about(&rt.state), None);
        assert!(present(&rt, "code-crew-card-mia"), "{size:?}");
    }
}

#[test]
fn a_teammate_who_left_takes_their_about_tab_along() {
    let mut s = scene(crew::code_about_scene);
    assert_eq!(about(&s).as_deref(), Some("mia"));
    s.crew_watched(serde_json::json!({"members": []}));
    assert_eq!(about(&s), None);
    assert_eq!(s.crew.mode, WorkspaceMode::Code);
}

#[test]
fn a_teammates_chat_in_code_is_named_after_them_and_says_what_they_do() {
    let rt = runtime_with(scene(crew::code_working_scene), DESKTOP);
    let tab = info(&rt, "tab-chat-crew-mia").label.unwrap_or_default();
    assert!(tab.starts_with("Mia"), "{tab}");
    assert!(says(&rt, "Mia is working") && !says(&rt, "Working…"));

    let rt = runtime_with(scene(crew::code_working_scene), PHONE);
    let job = info(&rt, "phone-member-job").text;
    assert_eq!(
        job.as_deref(),
        rt.state
            .crew
            .members
            .iter()
            .find(|m| m.id == "mia")
            .map(|m| m.job.as_str())
    );
    assert!(present(&rt, "phone-member-face") && !present(&rt, "phone-project-line"));
}

#[test]
fn the_folded_section_still_says_how_many_things_need_you() {
    let mut rt = runtime_with(scene(crew::code_folded_scene), DESKTOP);
    assert!(!present(&rt, "crew-member-leo"), "the rows are folded away");
    assert_eq!(
        info(&rt, "code-crew-count").label.as_deref(),
        Some("3 things need you")
    );
    rt.update_if(|s, _| {
        s.crew.code_rail_collapsed = false;
        true
    });
    rt.settle_all();
    rt.frame(0.1);
    assert!(present(&rt, "crew-member-leo") && !present(&rt, "code-crew-count"));
}

#[test]
fn the_plus_of_crew_stands_over_the_one_of_quick_chats() {
    let rt = runtime_with(scene(crew::code_groups_scene), DESKTOP);
    let middle = |key: &str| {
        let [x, _, w, _] = info(&rt, key).rect;
        x + w / 2.0
    };
    let (crew, chats) = (middle("code-crew-add"), middle("rail-new-quick-chat"));
    assert!((crew - chats).abs() <= 1.0, "{crew} and {chats}");
}

#[test]
fn crews_settings_opened_from_code_lead_back_to_it() {
    let mut rt = runtime_with(scene(crew::code_home_scene), (1440.0, 1800.0));
    tap_settled(&mut rt, "code-crew-settings");
    assert_eq!(
        (rt.state.crew.mode, &rt.state.crew.crew_page),
        (WorkspaceMode::Crew, &CrewPage::Settings)
    );
    assert_eq!(
        info(&rt, "crew-settings-back").label.as_deref(),
        Some("Back to Code")
    );
    tap_settled(&mut rt, "crew-settings-back");
    assert_eq!(rt.state.crew.mode, WorkspaceMode::Code);
    assert_eq!(
        rt.state.code_crew_in_front(),
        Some(Shown::Page(&CrewTab::Home)),
        "where Settings was pressed"
    );

    // Opened inside Crew, it leads back there.
    let mut s = rt.state;
    s.switch_workspace(WorkspaceMode::Crew);
    s.open_crew_page(CrewPage::Today);
    s.open_crew_page(CrewPage::Settings);
    let rt = runtime_with(s, DESKTOP);
    assert_eq!(
        info(&rt, "crew-settings-back").label.as_deref(),
        Some("Back to Crew")
    );
}

#[test]
fn a_hire_in_code_and_one_in_crew_keep_their_own_words() {
    let name = |s: &State| {
        s.crew_ui
            .editor
            .as_ref()
            .map(|e| (e.name.text.clone(), e.in_code))
    };
    let typed = |s: &mut State, words: &str| {
        s.crew_ui.editor.as_mut().expect("the form").name = TextEdit::new(words)
    };
    let mut s = scene(crew::code_home_scene);
    s.open_code_hire(Start::Job);
    typed(&mut s, "Sari");
    s.switch_workspace(WorkspaceMode::Crew);
    assert_eq!(name(&s), None, "Crew asks nothing about a hire of Code");
    s.edit_crew_member(None);
    typed(&mut s, "Tono");
    s.switch_workspace(WorkspaceMode::Code);
    s.crew_code_tick();
    assert_eq!(name(&s), Some(("Sari".to_owned(), true)));
    s.switch_workspace(WorkspaceMode::Crew);
    assert_eq!(name(&s), Some(("Tono".to_owned(), false)));
}

#[test]
fn the_scenes_of_the_tabs_draw_on_a_desktop_and_a_phone() {
    let scenes: [(fn(&mut State), &str); 5] = [
        (crew::code_about_scene, "crew-about-tab-job"),
        (crew::code_activity_scene, "crew-activity"),
        (crew::code_working_scene, "code-crew-card-mia"),
        (crew::code_home_scene, "code-crew-table"),
        (crew::code_hire_profile_scene, "crew-hire-dialog"),
    ];
    for size in [DESKTOP, PHONE] {
        for (draw, key) in scenes {
            let rt = runtime_with(scene(draw), size);
            assert!(!rt.state.in_crew());
            assert!(present(&rt, key), "{key} at {size:?}");
        }
    }
}
