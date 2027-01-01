//! Today as a person reads it: who, what first, where things stand and what a press does.

use client::link::Status as Link;
use client::ws::Output;
use model::crew_requests::{Approvals, Heard};
use model::crew_routines::Status;
use rune::Runtime;
use serde_json::json;
use troupe_protocol::ws::{WsError, WsWatchName};

use crate::crew::routines::RunsOf;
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
            "Bima is working on “Count what is left of the Gayo beans”",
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
fn no_line_under_the_headline_begins_with_a_mark() {
    let rt = open(crew::today_busy_scene, (320.0, 640.0));
    let all = rt.elements();
    let date = all.iter().find(|e| e.key.as_deref() == Some("crew-today-date")).and_then(|e| e.text.as_deref()).expect("the date");
    // A line breaks at a plain space, and none stands before a mark.
    assert!(date.contains('\u{b7}') && !date.contains(" \u{b7}"), "{date:?}");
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
fn a_paused_crew_has_what_the_pause_skipped_and_nothing_to_try() {
    for size in [DESKTOP, PHONE] {
        let mut rt = open(crew::today_paused_scene, size);
        assert!(says(&rt, "Skipped while paused") && !present(&rt, "crew-today-try-0"));
        assert!(!present(&rt, "crew-today-done"), "it stands where nothing was done");
        assert!(present(&rt, "crew-today-skipped-promo") && !present(&rt, "crew-today-skipped-sales"));
        tap_settled(&mut rt, "crew-today-skipped-more");
        assert!(present(&rt, "crew-today-skipped-sales") && !present(&rt, "crew-today-skipped-more"));
        tap(&mut rt, "crew-today-skipped-sweep");
        assert_eq!(rt.state.crew_ui.routines.panel.as_deref(), Some("sweep"), "a press opens the routine");
    }
    let mut s = open(crew::today_paused_scene, DESKTOP).state;
    s.crew.members.iter_mut().find(|m| m.id == "leo").expect("Leo").paused = true;
    let rt = runtime_with(s, DESKTOP);
    assert!(!present(&rt, "crew-today-skipped-sweep"), "Leo is paused for himself");
    assert!(present(&rt, "crew-today-skipped-promo") && !present(&rt, "crew-today-skipped-more"));
    let rt = open(crew::today_paused_light_scene, DESKTOP);
    assert!(rect(&rt, "crew-today-skipped")[1] < rect(&rt, "crew-today-done")[1]);
    let mut s = rt.state;
    s.crew.paused_until = None;
    assert!(!present(&runtime_with(s, DESKTOP), "crew-today-skipped"), "it goes with the pause");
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
fn nobody_who_was_talked_with_is_offered_a_hello() {
    // The host forgets that a turn ended once it was read, so after a restart only the chat's own
    // times say that somebody wrote.
    for wrote in [false, true] {
        let mut s = State::default();
        crew::today_hello_scene(&mut s);
        let chief = s.crew.members.iter_mut().find(|m| m.id == "master-crew").expect("Master Crew");
        chief.chat_id = Some("crew-chief".into());
        let hired = crate::ids::now_ms() - 60_000.0;
        let last = if wrote { hired + 30_000.0 } else { hired };
        let chat = json!({"sessionId": "crew-chief", "title": "Master Crew", "kind": "crew", "createdAt": hired, "lastActivityAt": last});
        s.session.chats.list_mut().push(serde_json::from_value(chat).expect("a chat"));
        let rt = runtime_with(s, DESKTOP);
        assert_eq!(present(&rt, "crew-today-hello-master-crew"), !wrote);
        assert_eq!(says(&rt, "Your crew is settling in"), !wrote, "the first day is over once somebody talked");
    }
}

#[test]
fn the_words_go_to_whoever_is_picked_under_the_field() {
    let mut rt = open(crew::today_first_day_scene, DESKTOP);
    rt.update(|s, _| s.crew_ui.intro.ask = rune::TextEdit::new("@Leo ask for the photos"));
    rt.frame(0.1);
    assert!(says(&rt, "Goes to Leo"), "a name in the words counts");
    tap_settled(&mut rt, "crew-today-ask-who");
    assert!(says(&rt, "Whoever fits") && says(&rt, "Master Crew passes it on"));
    // Whoever fits, a line, Master Crew, Leo, Raka.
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

/// The pictures of Today are of a page that has everything it asked for.
#[test]
fn a_scene_of_today_waits_for_nothing_unless_it_is_about_waiting() {
    let scenes: [(&str, fn(&mut State)); 11] = [
        ("busy, light", crew::today_busy_light_scene),
        ("waiting", crew::today_waiting_day_scene),
        ("first", crew::first_scene),
        ("first day", crew::today_first_day_scene),
        ("hello", crew::today_hello_scene),
        ("ideas", crew::ideas_scene),
        ("hard ideas", crew::ideas_hard_scene),
        ("looking around", crew::looking_around_scene),
        ("offers", crew::offers_scene),
        ("a routine suggested", crew::today_routine_offer_scene),
        ("done alone", crew::done_alone_scene),
    ];
    for (name, scene) in scenes {
        for size in [DESKTOP, PHONE] {
            let rt = open(scene, size);
            assert!(present(&rt, "crew-today-coming-up"), "{name} at {size:?}");
            assert!(!says(&rt, "Loading the routines…") && !says(&rt, "Loading what your crew did…"), "{name} at {size:?}");
        }
    }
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

fn update(rt: &mut Runtime<State>, change: impl FnOnce(&mut State)) {
    rt.update(|s, _| change(s));
    rt.frame(0.1);
}

/// The first ledger, with nothing in it that waits.
fn no_requests() -> Output {
    Output::WatchState { watch: WsWatchName::Crew, scope: "requests".into(), state: json!({"requests": []}) }
}

fn refusal(watch: WsWatchName, scope: &str, code: &str) -> Output {
    let error = WsError { code: code.into(), message: "no".into(), details: None };
    Output::WatchRefused { watch, scope: scope.into(), error }
}

/// A quiet day whose requests have not been read.
fn requests_unread(s: &mut State) {
    crew::today_quiet_scene(s);
    s.crew_ui.approvals = Approvals::default();
}

/// The same with the jobs that teammates go on with.
fn works_unread(s: &mut State) {
    crew::today_quiet_scene(s);
    s.crew_ui.works.heard = Heard::Nothing;
}

fn no_works() -> Output {
    Output::WatchState { watch: WsWatchName::Crew, scope: "works".into(), state: json!({"works": []}) }
}

/// The same with the chats' activity.
fn activity_unread(s: &mut State) {
    crew::today_quiet_scene(s);
    s.rail.live.heard = Heard::Nothing;
}

fn says_quiet_day(rt: &Runtime<State>) -> bool {
    let date = text_of(rt, "crew-today-date").expect("the date");
    let (nobody, or_try) = (date.contains("nobody needs you"), present(rt, "crew-today-try"));
    assert_eq!(nobody, or_try, "both or neither: {date}");
    nobody
}

#[test]
fn nobody_needs_you_is_said_only_once_the_computer_has_answered() {
    let no_activity = || Output::WatchState {
        watch: WsWatchName::ChatActivity,
        scope: String::new(),
        state: json!({"sessions": {}}),
    };
    let unread: [(fn(&mut State), fn() -> Output); 3] =
        [(requests_unread, no_requests), (activity_unread, no_activity), (works_unread, no_works)];
    for (scene, answer) in unread {
        for size in [DESKTOP, PHONE] {
            let mut rt = open(scene, size);
            assert!(!says_quiet_day(&rt), "{size:?}");
            assert!(says(&rt, "Checking what needs you…"));
            update(&mut rt, |s| s.apply(answer()));
            assert!(says_quiet_day(&rt), "{size:?}");
            assert!(!present(&rt, "crew-today-not-known"));
        }
    }
}

#[test]
fn a_computer_too_old_for_requests_has_none_that_wait() {
    let mut rt = open(requests_unread, DESKTOP);
    update(&mut rt, |s| s.apply(refusal(WsWatchName::Crew, "requests", "unsupported")));
    assert!(says_quiet_day(&rt));
    update(&mut rt, |s| s.crew_ui.approvals.relink());
    assert!(says_quiet_day(&rt), "a new link does not ask the page to wait again");
}

#[test]
fn a_refused_check_is_said_and_does_not_hold_the_page() {
    let refused: [(fn(&mut State), WsWatchName, &str); 3] = [
        (requests_unread, WsWatchName::Crew, "requests"),
        (activity_unread, WsWatchName::ChatActivity, ""),
        (works_unread, WsWatchName::Crew, "works"),
    ];
    for (scene, watch, scope) in refused {
        let mut rt = open(scene, PHONE);
        assert!(!present(&rt, "crew-today-coming-up"));
        update(&mut rt, |s| s.apply(refusal(watch, scope, "rate_limited")));
        assert!(says(&rt, "Could not check what needs you. Troupe keeps trying."));
        assert!(!says_quiet_day(&rt) && present(&rt, "crew-today-coming-up"));
    }
}

#[test]
fn what_stands_under_the_requests_comes_with_them() {
    for size in [DESKTOP, PHONE] {
        let mut rt = open(crew::ideas_scene, size);
        update(&mut rt, |s| s.crew_ui.approvals = Approvals::default());
        assert!(!present(&rt, "crew-today-ideas"), "a request would push the ideas away");
        update(&mut rt, |s| s.apply(no_requests()));
        assert!(present(&rt, "crew-today-ideas"));
    }
}

const NOTHING_PLANNED: &str = "Nothing scheduled yet.";
const NOTHING_DONE: &str = "Nothing yet. What your crew finishes shows up here.";

#[test]
fn routines_on_their_way_are_not_said_to_be_none() {
    for size in [DESKTOP, PHONE] {
        let mut rt = open(crew::today_routines_loading_scene, size);
        assert!(says(&rt, "Loading the routines…") && says(&rt, "Loading what your crew did…"));
        assert!(!says(&rt, NOTHING_PLANNED) && !says(&rt, NOTHING_DONE));
        update(&mut rt, |s| s.crew_routines_watched(&json!({"routines": []})));
        assert!(says(&rt, NOTHING_PLANNED) && !says(&rt, NOTHING_DONE), "the runs are still on their way");
        update(&mut rt, |s| s.crew_ui.routines.fill(RunsOf::Today, &json!({"runs": []})));
        assert!(says(&rt, NOTHING_DONE) && !present(&rt, "crew-today-done-loading"));
    }
}

#[test]
fn routines_that_could_not_be_read_can_be_asked_for_again() {
    for size in [DESKTOP, PHONE] {
        for again in ["crew-today-routines-failed-retry", "crew-today-done-failed-retry"] {
            let mut rt = open(crew::today_routines_failed_scene, size);
            assert!(says(&rt, "Could not read the routines.") && says(&rt, "Could not read what the routines did."));
            assert!(!says(&rt, NOTHING_PLANNED) && !says(&rt, NOTHING_DONE));
            let tall = |words: &str| {
                let all = rt.elements();
                all.iter().find(|e| !e.exiting && e.text.as_deref() == Some(words)).expect("the words").rect[3]
            };
            let (words, button) = (tall("Could not read the routines."), tall("Try again"));
            if size == PHONE {
                assert!(words >= 20.0 && button >= 20.0, "15 px words on a phone: {words} beside {button}");
            }
            tap(&mut rt, again);
            assert_eq!(rt.state.crew_ui.routines.list.status, Status::Loading, "{again} at {size:?}");
        }
    }
}

#[test]
fn crews_page_in_code_knows_no_more_than_today() {
    let mut rt = open(crew::code_home_scene, DESKTOP);
    update(&mut rt, |s| {
        s.crew_ui.approvals = Approvals::default();
        s.crew_ui.routines.list.status = Status::Loading;
    });
    assert!(says(&rt, "Checking what needs you…") && !says(&rt, "Nothing needs you right now."));
    assert!(says(&rt, "Loading the routines…") && !says(&rt, NOTHING_PLANNED));
    update(&mut rt, |s| {
        s.apply(no_requests());
        s.crew_ui.routines.list.status = Status::Error("no".into());
    });
    assert!(says(&rt, "Nothing needs you right now."));
    assert!(says(&rt, "Could not read the routines.") && !says(&rt, NOTHING_PLANNED));
    tap(&mut rt, "crew-today-routines-failed-retry");
    assert_eq!(rt.state.crew_ui.routines.list.status, Status::Loading);
}

/// The number at the end of the heading "Done today".
fn done_beside(rt: &Runtime<State>) -> Option<String> {
    let all = rt.elements();
    let head = all.iter().find(|e| !e.exiting && e.text.as_deref() == Some("Done today")).expect("the block").rect;
    let beside = |r: [f32; 4]| r[0] >= head[0] + head[2] && r[0] < head[0] + 400.0 && (r[1] - head[1]).abs() < 12.0;
    let number = |e: &&rune::ElementInfo| e.text.as_deref().is_some_and(|w| w.parse::<usize>().is_ok());
    all.iter().filter(|e| !e.exiting && beside(e.rect)).find(number).and_then(|e| e.text.clone())
}

#[test]
fn half_of_what_was_done_is_no_number() {
    for size in [DESKTOP, PHONE] {
        let mut rt = open(crew::today_runs_failed_scene, size);
        let date = |rt: &Runtime<State>| text_of(rt, "crew-today-date").expect("the date");
        assert!(says(&rt, "Could not read what the routines did.") || present(&rt, "crew-today-done-failed"), "{size:?}");
        assert!(present(&rt, "crew-today-done-t-bima"), "{size:?}: what was handed on is read");
        assert!(!date(&rt).contains("done today") && done_beside(&rt).is_none(), "{size:?}: {}", date(&rt));

        update(&mut rt, |s| s.crew_ui.routines.fill(RunsOf::Today, &json!({"runs": []})));
        let count = done_beside(&rt).expect("both are read");
        assert!(date(&rt).contains(&format!("{count} done today")), "{size:?}: {}", date(&rt));
    }
    // The other half: the runs are read, and the host has not said whether it has hand-offs.
    let mut rt = open(crew::today_busy_scene, DESKTOP);
    assert_eq!(done_beside(&rt).as_deref(), Some("6"));
    update(&mut rt, |s| s.crew_ui.hand_offs = Default::default());
    assert_eq!(done_beside(&rt), None);
    update(&mut rt, |s| s.crew_rooms_activity(&json!({"groups": []})));
    assert_eq!(done_beside(&rt).as_deref(), Some("6"));
}

/// The link drops and comes back by itself.
fn drop_and_back(s: &mut State) {
    s.apply(Output::Status(Link::Reconnecting { tries: 1, delay_s: 1.0 }));
    s.apply(Output::Status(Link::Live));
}

#[test]
fn a_lost_link_leaves_the_rows_and_what_is_said_of_them() {
    const SARI: &str = "crew-today-row-crew-sari";
    for size in [DESKTOP, PHONE] {
        let mut rt = open(crew::today_busy_scene, size);
        let date = |rt: &Runtime<State>| text_of(rt, "crew-today-date").expect("the date");
        assert!(says(&rt, "2 things need you") && present(&rt, SARI), "{size:?}");
        let before = (date(&rt), done_beside(&rt));
        assert!(before.0.contains("2 working · 6 done today"), "{size:?}: {}", before.0);

        for status in [Link::Reconnecting { tries: 1, delay_s: 1.0 }, Link::Live] {
            update(&mut rt, |s| s.apply(Output::Status(status)));
            assert!(says(&rt, "2 things need you") && present(&rt, SARI), "{size:?}: the rows it counts are still here");
            assert_eq!((date(&rt), done_beside(&rt)), before, "{size:?}");
        }
        assert!(present(&rt, SARI) && present(&rt, "crew-today-coming-up"), "{size:?}: the rows stay");
        assert!(!present(&rt, "crew-today-not-known"), "{size:?}: a line over them would push them down");

        update(&mut rt, |s| {
            s.apply(no_requests());
            s.apply(Output::WatchState {
                watch: WsWatchName::ChatActivity,
                scope: String::new(),
                state: json!({"sessions": {"crew-sari": {"busy": true, "needsYou": true}}}),
            });
        });
        assert!(says(&rt, "1 thing needs you") && !date(&rt).contains("working"), "{size:?}: {}", date(&rt));
        update(&mut rt, |s| {
            s.crew_rooms_activity(&json!({"groups": []}));
            s.crew_ui.routines.fill(RunsOf::Today, &json!({"runs": []}));
        });
        assert!(!says(&rt, NOTHING_DONE), "{size:?}: a job may have ended meanwhile");
        update(&mut rt, |s| s.apply(no_works()));
        assert!(says(&rt, NOTHING_DONE), "{size:?}");
    }
}

#[test]
fn a_quiet_day_is_not_said_from_before_the_link_came_back() {
    for size in [DESKTOP, PHONE] {
        let mut rt = open(crew::today_quiet_scene, size);
        assert!(says_quiet_day(&rt), "{size:?}");
        update(&mut rt, drop_and_back);
        assert!(!says_quiet_day(&rt), "{size:?}");
        update(&mut rt, |s| {
            s.apply(no_requests());
            s.apply(no_works());
        });
        assert!(!says_quiet_day(&rt), "{size:?}: one of the lists is not here");
        update(&mut rt, |s| {
            s.apply(Output::WatchState {
                watch: WsWatchName::ChatActivity,
                scope: String::new(),
                state: json!({"sessions": {}}),
            });
        });
        assert!(says_quiet_day(&rt), "{size:?}");
    }
    // The same of what was done.
    let mut rt = open(crew::today_quiet_scene, DESKTOP);
    assert!(says(&rt, NOTHING_DONE));
    update(&mut rt, |s| s.apply(Output::Status(Link::Reconnecting { tries: 1, delay_s: 1.0 })));
    assert!(says(&rt, "Checking what your crew did…") && !says(&rt, NOTHING_DONE));
    // A computer too old for all of them is not asked for them again, so there is nothing to wait for.
    let mut rt = open(crew::today_quiet_scene, DESKTOP);
    update(&mut rt, |s| {
        s.apply(refusal(WsWatchName::Crew, "requests", "unsupported"));
        s.apply(refusal(WsWatchName::ChatActivity, "", "unsupported"));
        s.apply(refusal(WsWatchName::Crew, "works", "unsupported"));
        drop_and_back(s);
    });
    assert!(says_quiet_day(&rt));
}

#[test]
fn crews_page_in_code_keeps_its_numbers_and_never_says_nobody() {
    let counted = |rt: &Runtime<State>| {
        let all = rt.elements();
        all.iter()
            .filter(|e| !e.exiting)
            .filter_map(|e| e.text.clone())
            .find(|w| w.contains(" teammates"))
            .expect("the heading")
    };
    let mut rt = open(crew::code_home_scene, DESKTOP);
    let before = counted(&rt);
    assert!(before.contains(" need"), "{before}");
    update(&mut rt, drop_and_back);
    assert_eq!(counted(&rt), before);
    assert!(!says(&rt, "Nothing needs you right now."));
    update(&mut rt, |s| {
        s.crew_ui.approvals.requests.clear();
        s.rail.live.activity.sessions.clear();
    });
    assert!(says(&rt, "Checking what needs you…") && !says(&rt, "Nothing needs you right now."));
}
