//! A routine a teammate suggested: the card under the right answer in each kind of chat, what it says
//! once it is answered, and the row on Today.

use client::ws::Output;
use model::crew::{CrewPage, MemberChat};
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::{DeviceAccess, WsError, WsWatchName};

use crate::crew::{group_silent_scene, suggested_promo as promo, suggested_turned_on as turned_on};
use crate::crew_groups_tests::{live, says, tells, update};
use crate::crew_routines_tests::{answer, calls, watches};
use crate::tests::{present, runtime_with, tap, tap_settled};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const SMALL_PHONE: (f32, f32) = (360.0, 780.0);
const CARD: &str = "crew-suggested-crew-raka-u1";
const ROW: &str = "crew-suggested-row-promo";
const LINE: &str = "crew-suggested-line-promo";
const CHECK: &str = "crew-suggested-check-promo";
const OPEN: &str = "crew-suggested-open-promo";
const ON_TODAY: &str = "crew-suggestion-promo";
const GONE: &str = "This suggestion isn't open any more.";
const HOUR: i64 = 3_600_000;

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    let found = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting);
    found.unwrap_or_else(|| panic!("no element keyed {key}")).rect
}

fn routines(s: &mut State, routines: &[Value]) {
    s.apply(Output::WatchState { watch: WsWatchName::Crew, scope: "routines".into(), state: json!({"routines": routines}) });
}

/// Whether the dialog of a routine is open. A phone has it as a sheet.
fn is_open(rt: &Runtime<State>) -> bool {
    present(rt, "crew-routine-dialog") || present(rt, "crew-routine-sheet")
}

/// `scene` on screen, as the app's poll has seen it.
fn polled(scene: fn(&mut State), size: (f32, f32)) -> Runtime<State> {
    let mut rt = runtime_with(live(scene), size);
    rt.state.crew_suggested_tick();
    rt
}

fn hears(rt: &mut Runtime<State>, list: &[Value]) {
    update(rt, |s| {
        routines(s, list);
        s.crew_suggested_tick();
    });
}

fn on() -> Value {
    turned_on(promo(), crate::ids::now_ms() as i64 + 24 * HOUR)
}

fn with(mut routine: Value, fields: &Value) -> Value {
    routine.as_object_mut().expect("a routine").extend(fields.as_object().expect("fields").clone());
    routine
}

fn from(chat: &str, turn: &str, fields: &Value) -> Value {
    let from = json!({"by": "member", "at": 5, "chatId": chat, "turnId": turn});
    with(promo(), &json!({"from": with(from, fields)}))
}

#[test]
fn a_suggestion_stands_under_its_answer_and_opens_the_dialog() {
    for size in [DESKTOP, PHONE, SMALL_PHONE] {
        let mut rt = polled(crew::chat_routine_offer_scene, size);
        let (said, card) = (rect(&rt, "crew-said-a1"), rect(&rt, CARD));
        assert!(said[1] + said[3] <= card[1] && card[1] + card[3] <= rect(&rt, "crew-message-turn:u2")[1]);
        // On a wide window it begins where the words do, and nothing of that place is left blank in it.
        assert!(size != DESKTOP || card[0] == rect(&rt, "crew-message-a1")[0]);
        assert!(rect(&rt, ROW)[0] - card[0] <= 1.0);
        assert!(says(&rt, "Weekend promo post") && tells(&rt, "17:00"));
        let button = rect(&rt, CHECK);
        assert!(button[0] + button[2] <= card[0] + card[2] && card[0] + card[2] <= size.0);
        assert!(size == DESKTOP || button[3] >= 44.0, "a thumb finds it");
        tap_settled(&mut rt, CHECK);
        assert!(is_open(&rt) && present(&rt, CARD), "over the chat");
        tap(&mut rt, "crew-routine-save");
        let sent = calls(&rt.state, "crew_routine_approve");
        assert_eq!(sent[0].1, json!({"routineId": "promo", "revision": 1, "enabled": true}));
    }
}

#[test]
fn it_stands_under_no_other_answer() {
    for other in [from("crew-mia", "u1", &json!({})), from("crew-raka", "u7", &json!({})), with(promo(), &json!({"from": null}))] {
        let mut s = live(crew::chat_routine_offer_scene);
        routines(&mut s, &[other]);
        let rt = runtime_with(s, DESKTOP);
        assert!(!present(&rt, ROW) && !says(&rt, "Weekend promo post"));
    }
    // Work that went on after a limit has no message of its own, so it stands under the first.
    let mut s = live(crew::chat_routine_offer_scene);
    routines(&mut s, &[from("crew-raka", "u7", &json!({"goesOnWith": "u1"}))]);
    let rt = runtime_with(s, DESKTOP);
    assert!(rect(&rt, ROW)[1] < rect(&rt, "crew-message-turn:u2")[1]);
}

#[test]
fn what_was_suggested_again_waits_under_the_newest_answer() {
    let mut rt = polled(crew::chat_routine_offer_scene, DESKTOP);
    hears(&mut rt, &[from("crew-raka", "u2", &json!({}))]);
    assert!(!present(&rt, CARD));
    assert!(rect(&rt, ROW)[1] > rect(&rt, "crew-said-a2")[1]);
}

#[test]
fn an_answer_changes_the_card_in_its_place_and_nothing_moves() {
    let paused = with(on(), &json!({"enabled": false, "armed": false, "nextRunAt": null, "upcoming": []}));
    // Answered on this device or on another one: the host tells both the same way.
    for (size, list, words) in [
        (DESKTOP, vec![on()], "On, next run "),
        (PHONE, vec![on()], "On, next run "),
        (PHONE, vec![paused], "Paused"),
        (DESKTOP, Vec::new(), GONE),
        (PHONE, Vec::new(), GONE),
    ] {
        let mut rt = polled(crew::chat_routine_offer_scene, size);
        let (row, next) = (rect(&rt, ROW), rect(&rt, "crew-message-turn:u2"));
        hears(&mut rt, &list);
        assert!(tells(&rt, words), "{words}");
        assert_eq!(rect(&rt, ROW)[1], row[1]);
        assert_eq!(rect(&rt, "crew-message-turn:u2")[1], next[1], "{words}: the talk stays where it is");
        assert!(!present(&rt, CHECK));
        assert_eq!(present(&rt, OPEN), !list.is_empty());
    }
}

#[test]
fn no_thanks_takes_the_suggestion_away_where_it_stood() {
    const NO: &str = "crew-routine-no";
    let scenes: [(fn(&mut State), &str); 2] =
        [(crew::chat_routine_offer_scene, ROW), (crew::today_routine_offer_scene, ON_TODAY)];
    for size in [DESKTOP, PHONE, SMALL_PHONE] {
        for (scene, row) in scenes {
            let mut rt = polled(scene, size);
            // On a phone the row of Today is below what fits.
            update(&mut rt, |s| s.open_routine("promo"));
            rt.settle_all();
            rt.frame(0.3);
            let [no, try_it, save] = [NO, "crew-routine-try", "crew-routine-save"].map(|key| rect(&rt, key));
            assert!(no[0] >= 0.0 && no[0] + no[2] <= size.0 && no[1] + no[3] <= size.1, "{no:?} at {size:?}");
            assert!(size == DESKTOP || no[3] >= 44.0 && no[1] >= try_it[1] + try_it[3], "under the others");
            assert!(size != DESKTOP || try_it[0] + try_it[2] <= no[0] && no[0] + no[2] < save[0], "beside the others");
            tap_settled(&mut rt, NO);
            assert!(!is_open(&rt));
            let sent = calls(&rt.state, "crew_routine_delete");
            assert_eq!(sent.last().expect("a delete").1, json!({"routineId": "promo", "revision": 1}));
            answer(&mut rt.state, "crew_routine_delete", Ok(json!({})));
            update(&mut rt, State::crew_suggested_tick);
            assert!(present(&rt, row) && !present(&rt, CHECK));
            assert!(tells(&rt, "You said no to this.") && !tells(&rt, GONE), "at {size:?}");
        }
    }
}

/// Somebody may have turned it on, or the teammate changed it, since it was read.
#[test]
fn no_thanks_leaves_a_suggestion_that_changed_meanwhile() {
    let mut rt = polled(crew::chat_routine_offer_scene, DESKTOP);
    tap_settled(&mut rt, CHECK);
    tap_settled(&mut rt, "crew-routine-no");
    // The dialog read the list when it opened.
    let read = calls(&rt.state, "crew_routines").len();
    answer(&mut rt.state, "crew_routine_delete", Err(("REVISION_CONFLICT", "")));
    update(&mut rt, State::crew_suggested_tick);
    assert!(present(&rt, CHECK) && !tells(&rt, "You said no to this."));
    let told = rt.state.toasts.visible().last().map(|toast| toast.title.clone());
    assert_eq!(told.as_deref(), Some("The suggestion just changed"));
    assert_eq!(calls(&rt.state, "crew_routines").len(), read + 1, "the newest one is read");
}

/// A routine that is on is no suggestion: its form has a Cancel and no "No thanks".
#[test]
fn only_a_suggestion_can_be_said_no_to() {
    let mut s = live(crew::chat_routine_offer_scene);
    routines(&mut s, &[on()]);
    s.edit_routine("promo");
    let rt = runtime_with(s, DESKTOP);
    assert!(is_open(&rt) && present(&rt, "crew-routine-cancel") && !present(&rt, "crew-routine-no"));
}

#[test]
fn the_next_time_it_is_one_quiet_line_that_opens_the_routine() {
    for size in [DESKTOP, PHONE] {
        let mut rt = polled(crew::chat_routine_on_scene, size);
        assert!(tells(&rt, "Weekend promo post is on, next run ") && !present(&rt, ROW));
        let (line, note) = (rect(&rt, LINE), rect(&rt, "crew-remembered-crew-raka-u1"));
        assert!(line[1] + line[3] <= note[1], "the routine first, then what was remembered");
        tap_settled(&mut rt, LINE);
        assert!(present(&rt, "crew-routine-panel-dialog"));
    }
    let mut s = live(crew::chat_routine_on_scene);
    routines(&mut s, &[]);
    let rt = runtime_with(s, DESKTOP);
    assert!(!tells(&rt, "Weekend promo post") && !says(&rt, GONE), "a deleted one leaves nothing");
}

#[test]
fn a_page_that_was_left_forgets_what_was_answered_on_it() {
    let mut rt = polled(crew::chat_routine_offer_scene, DESKTOP);
    hears(&mut rt, &[on()]);
    assert!(present(&rt, ROW));
    update(&mut rt, |s| s.open_crew_page(CrewPage::Today));
    rt.state.crew_suggested_tick();
    assert!(!present(&rt, ON_TODAY), "Today never had it");
    update(&mut rt, |s| {
        s.crew.enter(CrewPage::Member { id: "raka".into() });
        s.crew.member_chat = MemberChat::Open { member_id: "raka".into(), chat_id: "crew-raka".into() };
    });
    assert!(!present(&rt, ROW) && present(&rt, LINE));
}

#[test]
fn two_of_one_answer_in_a_group_share_a_card() {
    for size in [DESKTOP, PHONE] {
        let rt = polled(crew::group_routine_scene, size);
        let (turn, card) = (rect(&rt, "crew-group-turn-t-bima"), rect(&rt, "crew-suggested-crew-bima-crew-t-bima"));
        assert!(turn[1] <= card[1] && card[1] + card[3] <= turn[1] + turn[3], "in Bima's answer");
        for id in ["invoices", "beans"] {
            let row = rect(&rt, &format!("crew-suggested-row-{id}"));
            assert!(card[1] <= row[1] && row[1] + row[3] <= card[1] + card[3]);
            assert!(present(&rt, &format!("crew-suggested-check-{id}")));
        }
    }
}

#[test]
fn a_silent_answer_that_suggested_something_has_a_place_in_the_group() {
    let mut s = live(group_silent_scene);
    routines(&mut s, &[from("crew-raka", "crew-t-raka", &json!({}))]);
    let rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-group-turn-t-raka") && present(&rt, ROW));
}

#[test]
fn in_code_the_dialog_opens_over_the_chat_and_stays() {
    for size in [DESKTOP, PHONE] {
        let mut rt = polled(crew::code_chat_routine_scene, size);
        tap_settled(&mut rt, CHECK);
        rt.state.crew_code_tick();
        update(&mut rt, |_| {});
        assert!(is_open(&rt) && present(&rt, ROW), "without leaving Code");
        assert!(rt.state.close_crew_sheet(), "Back closes it first");
        update(&mut rt, |_| {});
        assert!(!is_open(&rt) && present(&rt, CHECK));
    }
}

#[test]
fn a_device_that_may_only_look_has_no_button() {
    let both: [(fn(&mut State), &str); 2] = [(crew::chat_routine_offer_scene, ROW), (crew::today_routine_offer_scene, ON_TODAY)];
    for (scene, row) in both {
        let mut s = live(scene);
        s.device_trust.list.current_device_access = Some(DeviceAccess::ViewOnly);
        let rt = runtime_with(s, DESKTOP);
        assert!(present(&rt, row) && !present(&rt, CHECK));
    }
}

#[test]
fn an_older_host_shows_nothing_and_leaves_no_gap() {
    let mut s = live(crew::chat_knows_scene);
    let bare = runtime_with(live(crew::chat_knows_scene), DESKTOP);
    let error = WsError { code: "unsupported".into(), message: String::new(), details: None };
    s.apply(Output::WatchRefused { watch: WsWatchName::Crew, scope: "routines".into(), error });
    answer(&mut s, "crew_routines", Err(("unsupported", "")));
    let rt = runtime_with(s, DESKTOP);
    let next = "crew-message-turn:u2";
    assert_eq!(rect(&rt, next), rect(&bare, next));
}

#[test]
fn a_chat_on_screen_watches_the_routines_once() {
    for scene in [crew::chat_routine_offer_scene as fn(&mut State), crew::code_chat_routine_scene, crew::group_routine_scene] {
        let mut rt = runtime_with(live(scene), DESKTOP);
        rt.state.crew_routines_tick();
        rt.state.crew_routines_tick();
        assert_eq!(watches(&rt.state), 1);
    }
}

fn headline(rt: &Runtime<State>) -> Option<String> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some("crew-today-headline")).and_then(|e| e.text.clone())
}

#[test]
fn today_has_a_row_that_stays_once_answered_and_counts_for_nothing() {
    for size in [DESKTOP, PHONE] {
        let mut rt = polled(crew::today_routine_offer_scene, size);
        assert!(says(&rt, "Raka suggests a routine") && tells(&rt, "Weekend promo post · "));
        assert_eq!(headline(&rt), headline(&runtime_with(live(crew::offers_scene), size)));

        let invoices = "crew-suggestion-invoices";
        let apart = |rt: &Runtime<State>| rect(rt, invoices)[1] - rect(rt, ON_TODAY)[1];
        let before = apart(&rt);
        hears(&mut rt, &[on()]);
        assert!(tells(&rt, "Weekend promo post is on, next run ") && says(&rt, GONE));
        assert_eq!(apart(&rt), before, "both stay, as high as they were");

        update(&mut rt, |s| s.open_crew_page(CrewPage::Schedule));
        rt.state.crew_suggested_tick();
        update(&mut rt, |s| s.open_crew_page(CrewPage::Today));
        assert!(!present(&rt, ON_TODAY));
    }
}

#[test]
fn a_suggestion_from_no_chat_is_on_today() {
    let mut s = live(crew::today_routine_offer_scene);
    routines(&mut s, &[with(promo(), &json!({"from": null}))]);
    let mut rt = runtime_with(s, DESKTOP);
    tap_settled(&mut rt, CHECK);
    assert!(is_open(&rt));
}
