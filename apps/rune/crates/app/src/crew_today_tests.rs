//! Today as a person reads it: who, what first, where things stand and what a press does.

use rune::Runtime;

use crate::crew_initiative_tests::{rect, text_of};
use crate::tests::{present, runtime_with, tap, tap_settled};
use crate::{State, crew};
use model::crew::CrewPage;

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 1400.0);

fn open(scene: fn(&mut State), size: (f32, f32)) -> Runtime<State> {
    let mut s = State::default();
    scene(&mut s);
    runtime_with(s, size)
}

fn says(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

#[test]
fn each_row_says_who_and_what_and_never_a_chats_title() {
    for size in [DESKTOP, PHONE] {
        let rt = open(crew::today_busy_scene, size);
        for words in [
            "Sari has a question",
            "Should the newsletter go out before or after the weekend promo?",
            "Raka needs your answer in Shop team",
            "Bima is working on Count what is left of the Gayo beans",
            "Leo is working",
            "2 things need you",
        ] {
            assert!(says(&rt, words), "{words} at {size:?}");
        }
        assert!(!rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|t| t.contains("Agent Chat"))));
        assert!(!present(&rt, "crew-today-row-a-project-chat"));
        let date = text_of(&rt, "crew-today-date").expect("the date");
        assert!(date.ends_with(" · 2 working · 6 done today"), "{date}");
    }
}

#[test]
fn answer_opens_the_chat_that_asks() {
    let mut rt = open(crew::today_busy_scene, DESKTOP);
    tap(&mut rt, "crew-today-answer-crew-sari");
    assert_eq!(rt.state.crew.crew_page, CrewPage::Member { id: "sari".into() });
    let mut rt = open(crew::today_busy_scene, PHONE);
    tap(&mut rt, "crew-today-row-shop-raka");
    assert_eq!(rt.state.crew.crew_page, CrewPage::Group { id: "shop-team".into() });
}

#[test]
fn a_phone_starts_with_what_needs_you_and_has_no_box() {
    let rt = open(crew::today_busy_scene, PHONE);
    let blocks = ["crew-today-headline", "crew-waiting", "crew-today-working-now", "crew-today-coming-up", "crew-today-done"];
    let tops = blocks.map(|key| rect(&rt, key)[1]);
    assert!(tops.is_sorted_by(|a, b| a < b), "{tops:?}");
    assert!(!present(&rt, "crew-today-ask"));
    let row = rect(&rt, "crew-today-row-crew-bima");
    assert_eq!(row[0] + 8.0, rect(&rt, "crew-today-working-now")[0], "only the fill under a finger stands out");
}

#[test]
fn both_columns_start_level_and_a_narrow_window_has_one() {
    let rt = open(crew::today_busy_scene, DESKTOP);
    let (main, side) = (rect(&rt, "crew-today-ask-box"), rect(&rt, "crew-today-routines"));
    assert_eq!(main[1], side[1]);
    assert!(side[0] >= main[0] + main[2] + 40.0, "{main:?} {side:?}");
    let rt = open(crew::today_busy_scene, (1024.0, 900.0));
    let (main, side) = (rect(&rt, "crew-today-main"), rect(&rt, "crew-today-routines"));
    assert!(side[1] >= main[1] + main[3], "{main:?} {side:?}");
}

#[test]
fn a_paused_crew_is_said_in_the_page_and_not_paused_again() {
    let rt = open(crew::today_paused_scene, DESKTOP);
    let (banner, head) = (rect(&rt, "crew-record-banner"), rect(&rt, "crew-today-headline"));
    assert_eq!(banner[0], head[0], "in line with the page");
    assert!(banner[2] <= 640.0 && banner[1] < head[1], "{banner:?} {head:?}");
    assert!(!present(&rt, "crew-pause-all-open"));
    assert!(!present(&open(crew::today_paused_scene, PHONE), "crew-today-more"));
    assert!(!present(&open(crew::zero_scene, DESKTOP), "crew-pause-all-open"), "there is nobody to pause");
}

#[test]
fn a_phone_pauses_the_crew_from_the_menu_beside_the_headline() {
    let mut rt = open(crew::today_busy_scene, PHONE);
    tap_settled(&mut rt, "crew-today-more");
    tap_settled(&mut rt, "crew-today-menu-item0");
    assert!(rt.state.crew_ui.pause_all, "the question comes first");
    assert!(!present(&rt, "crew-today-menu-menu"), "and the menu is gone");
}

#[test]
fn a_quiet_day_greets_and_offers_something_to_do() {
    for size in [DESKTOP, PHONE] {
        let mut rt = open(crew::today_quiet_scene, size);
        let head = text_of(&rt, "crew-today-headline").expect("the headline");
        assert!(["Good morning", "Good afternoon", "Good evening"].contains(&head.as_str()), "{head}");
        assert!(text_of(&rt, "crew-today-date").is_some_and(|date| date.ends_with(" · nobody needs you")));
        assert!(present(&rt, "crew-today-try-0") && says(&rt, "Nothing scheduled yet."));
        tap(&mut rt, "crew-today-add-routine");
        assert!(rt.state.crew_ui.routines.dialog.is_some());
    }
}

#[test]
fn everything_done_and_every_routine_are_one_press_away() {
    let mut rt = open(crew::today_busy_scene, DESKTOP);
    assert!(says(&rt, "4 times"), "one line for the same thing");
    tap(&mut rt, "crew-today-all-routines");
    assert_eq!(rt.state.crew.crew_page, CrewPage::Schedule);
    assert!(rt.state.crew_ui.feeds.all_routines);
    let mut rt = open(crew::today_all_scene, DESKTOP);
    tap(&mut rt, "crew-today-done-more");
    assert_eq!(rt.state.crew.crew_page, CrewPage::Activity);
}

#[test]
fn ten_new_teammates_are_three_rows_and_a_way_to_the_rest() {
    for size in [DESKTOP, PHONE] {
        let mut rt = open(crew::today_hello_scene, size);
        assert!(present(&rt, "crew-today-hello-maha") && !present(&rt, "crew-today-hello-raka"));
        assert!(says(&rt, "Show 7 more"));
        tap(&mut rt, "crew-today-hello-more");
        assert!(present(&rt, "crew-today-hello-edo") && !present(&rt, "crew-today-hello-more"));
    }
    let rt = open(crew::today_hello_scene, PHONE);
    let line = |words: &str| {
        let all = rt.elements();
        let row = rect(&rt, "crew-today-hello-row-leo");
        let inside = |y: f32| y >= row[1] && y < row[1] + row[3];
        all.iter().find(|e| e.text.as_deref() == Some(words) && inside(e.rect[1])).expect("words in Leo's row").rect
    };
    assert!(line("Inbox")[1] >= line("Leo")[1] + 20.0, "the job has its own line");
}

#[test]
fn the_words_go_to_whoever_is_picked_under_the_field() {
    let mut rt = open(crew::today_first_day_scene, DESKTOP);
    rt.update(|s, _| s.crew_ui.intro.ask = rune::TextEdit::new("@Leo ask for the photos"));
    rt.frame(0.1);
    assert!(says(&rt, "Goes to Leo"), "a name in the words counts");
    tap_settled(&mut rt, "crew-today-ask-who");
    assert!(says(&rt, "Whoever fits") && says(&rt, "Nina passes it on"));
    // Whoever fits, a line, Nina, Leo, Raka.
    tap_settled(&mut rt, "crew-today-ask-menu-item4");
    assert!(!present(&rt, "crew-today-ask-menu-menu"));
    assert!(says(&rt, "Goes to Raka"));
    assert_eq!(rt.state.crew_ui.intro.ask.text, "Leo ask for the photos", "the words do not say otherwise");
    tap(&mut rt, "crew-today-ask-send");
    assert_eq!(rt.state.crew.crew_page, CrewPage::Member { id: "raka".into() });
}

#[test]
fn an_empty_crew_has_one_way_to_begin_and_the_jobs_under_it() {
    let rt = open(crew::zero_scene, DESKTOP);
    assert!(says(&rt, "Or pick a job") && !says(&rt, "Hire your first teammate"));
    let (tile, ask) = (rect(&rt, "crew-zero-job-Writer"), rect(&rt, "crew-zero-ask"));
    assert_eq!(tile[0] + 8.0, ask[0], "the faces start where the box does");
}

/// `docs/design/crew.md`, "One word for each thing".
#[test]
fn today_says_without_asking_and_never_on_its_own() {
    let scenes = [
        crew::today_busy_scene,
        crew::today_hello_scene,
        crew::ideas_scene,
        crew::ideas_edit_scene,
        crew::looking_around_scene,
        crew::offers_scene,
        crew::offers_answered_scene,
        crew::done_alone_scene,
        crew::done_menu_scene,
        crew::zero_scene,
    ];
    let never = ["its own", "their own", "just do it", "waiting on you", "bytes", "helper", " they "];
    for (n, scene) in scenes.into_iter().enumerate() {
        for size in [DESKTOP, PHONE] {
            let rt = open(scene, size);
            // The rail is another page's.
            let page = rect(&rt, "crew-today");
            for e in rt.elements().iter().filter(|e| !e.exiting && e.rect[0] >= page[0]) {
                let words = [e.text.as_deref(), e.label.as_deref()].into_iter().flatten().collect::<Vec<_>>().join(" ").to_lowercase();
                assert!(!never.iter().any(|word| words.contains(word)), "scene {n} at {size:?}: {words}");
            }
        }
    }
}
