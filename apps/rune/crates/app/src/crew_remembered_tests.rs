//! What a teammate remembered: the line under an answer in each kind of chat, Undo and Undo of that,
//! and where the notes in About → Memory come from.

use client::ws::{Command, Output};
use model::crew::CrewPage;
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::{DeviceAccess, WsError, WsRequestType, WsWatchName};

use crate::crew::about_state::{AboutTab, MemoryStatus};
use crate::crew::{group_silent_scene, remembered_change as change};
use crate::crew_about_tests::about;
use crate::crew_groups_tests::{live, page, says, tells};
use crate::crew_routines_tests::{answer, calls};
use crate::sync::CLOSED;
use crate::tests::{present, runtime_with, tap};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const ONE: &str = "Remembered: “Invoices go out on Fridays”";
const FORGOTTEN: &str = "Forgotten: “Invoices go out on Fridays”";
const UNDO: &str = "crew-remembered-undo-c1";
const FIRST: &str = "crew-remembered-crew-raka-u1";
const SECOND: &str = "crew-remembered-crew-raka-u2";
const GONE: &str = "That note is gone or was changed since, so nothing was done.";

fn drawn(scene: fn(&mut State), size: (f32, f32)) -> Runtime<State> {
    runtime_with(live(scene), size)
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    let found = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting);
    found.unwrap_or_else(|| panic!("no element keyed {key}")).rect
}

/// What the host was asked to turn round: the call, the change, and to which side.
fn asked(s: &State) -> Vec<(u64, Value)> {
    let sent = s.session.sync.sent.iter();
    sent.filter_map(|c| match c {
        Command::Call { call, kind: WsRequestType::CrewRememberedSet, payload, .. } => Some((*call, payload.clone())),
        _ => None,
    })
    .collect()
}

fn reply(rt: &mut Runtime<State>, result: Result<Value, &str>) {
    let call = asked(&rt.state).last().expect("a request on the wire").0;
    let result = result.map(Some).map_err(|code| WsError { code: code.into(), message: String::new(), details: None });
    rt.update_if(|s, _| {
        s.apply(Output::Reply { call, result });
        true
    });
    redraw(rt);
}

fn redraw(rt: &mut Runtime<State>) {
    rt.frame(1.0);
    rt.frame(1.016);
}

fn delta(s: &mut State, changes: &[Value]) {
    s.apply(Output::WatchDelta { watch: WsWatchName::Crew, scope: "remembered".into(), delta: json!({"changes": changes}) });
}

fn watches(s: &State) -> usize {
    let asks = |c: &&Command| matches!(c, Command::Watch { watch: WsWatchName::Crew, scope } if scope == "remembered");
    s.session.sync.sent.iter().filter(asks).count()
}

#[test]
fn a_note_stands_under_the_answer_and_what_they_knew_over_it() {
    for size in [DESKTOP, PHONE] {
        let rt = drawn(crew::chat_remembered_scene, size);
        assert!(says(&rt, ONE));
        let (knows, answer) = (rect(&rt, "crew-knows-turn:u1"), rect(&rt, "crew-said-a1"));
        let line = rect(&rt, FIRST);
        assert!(knows[1] + knows[3] <= answer[1] && answer[1] + answer[3] <= line[1], "over it and under it");
        assert!(line[1] + line[3] <= rect(&rt, "crew-message-turn:u2")[1], "before the next message");
    }
}

#[test]
fn several_changes_are_one_line_that_opens() {
    let mut rt = drawn(crew::chat_remembered_scene, DESKTOP);
    assert!(says(&rt, "Remembered 1 thing, changed\u{a0}1, forgot\u{a0}1"));
    assert!(says(&rt, "Forgot: “Ask Bima before every post”"));
    assert!(says(&rt, "Changed a note: “Post at 10:00”") && says(&rt, "It was “Post at 09:00”."));
    for id in ["c2", "c3", "c4"] {
        assert!(present(&rt, &format!("crew-remembered-undo-{id}")));
    }
    tap(&mut rt, &format!("{SECOND}-open"));
    assert!(!present(&rt, "crew-remembered-undo-c2"));
}

#[test]
fn the_icon_stands_at_the_first_line_and_undo_under_undo() {
    for size in [DESKTOP, PHONE] {
        let rt = drawn(crew::chat_remembered_scene, size);
        let drawn = rt.elements();
        let mark = drawn.iter().find(|e| !e.exiting && e.key.as_deref() == Some("mark") && e.path.contains(FIRST)).expect("the icon").rect;
        let words = drawn.iter().find(|e| !e.exiting && e.text.as_deref() == Some(ONE)).expect("the words").rect;
        assert!((mark[1] - words[1]).abs() < 0.5, "{mark:?} beside {words:?} at {size:?}");
        let ends = ["c2", "c3", "c4"].map(|id| rect(&rt, &format!("crew-remembered-undo-{id}"))).map(|undo| undo[0] + undo[2]);
        assert!((ends[0] - ends[1]).abs() < 0.5 && (ends[1] - ends[2]).abs() < 0.5, "{ends:?} at {size:?}");
    }
}

#[test]
fn undo_waits_for_the_host_and_can_be_undone() {
    let mut rt = drawn(crew::chat_remembered_scene, DESKTOP);
    tap(&mut rt, UNDO);
    assert_eq!(asked(&rt.state)[0].1, json!({"changeId": "c1", "undone": true}));
    assert!(says(&rt, ONE), "it is not forgotten before the host says so");
    tap(&mut rt, UNDO);
    assert_eq!(asked(&rt.state).len(), 1, "one press, one request");

    let of = |rev, undone: bool| change("c1", rev, "crew-raka", "u1", &json!({"undone": undone}));
    reply(&mut rt, Ok(of(9, true)));
    assert!(says(&rt, FORGOTTEN) && !says(&rt, ONE));

    tap(&mut rt, UNDO);
    assert_eq!(asked(&rt.state)[1].1, json!({"changeId": "c1", "undone": false}));
    reply(&mut rt, Ok(of(10, false)));
    assert!(says(&rt, ONE));
}

#[test]
fn a_note_that_was_changed_meanwhile_stays_and_the_line_says_so() {
    let mut rt = drawn(crew::chat_remembered_scene, DESKTOP);
    tap(&mut rt, UNDO);
    reply(&mut rt, Err("CREW_NOTE_CHANGED"));
    assert!(says(&rt, ONE) && says(&rt, GONE));
    assert!(!present(&rt, UNDO), "a press would do nothing again");
}

#[test]
fn an_undo_that_got_lost_can_be_pressed_again() {
    let mut rt = drawn(crew::chat_remembered_scene, DESKTOP);
    tap(&mut rt, UNDO);
    reply(&mut rt, Err(CLOSED));
    assert!(rt.state.toasts.visible().iter().any(|t| t.title == "Could not undo it"));
    tap(&mut rt, UNDO);
    assert_eq!(asked(&rt.state).len(), 2);
}

#[test]
fn a_note_added_in_a_group_is_undone_from_the_phone() {
    let mut rt = drawn(crew::group_remembered_scene, PHONE);
    let line = "crew-remembered-crew-bima-crew-t-bima";
    let (answer, under) = (rect(&rt, "crew-group-turn-t-bima"), rect(&rt, line));
    assert!(answer[1] <= under[1] && under[1] + under[3] <= answer[1] + answer[3], "in Bima's answer");
    let button = rect(&rt, "crew-remembered-undo-c2");
    assert!(button[2] >= 44.0 && button[3] >= 44.0 && button[0] + button[2] <= PHONE.0);
    tap(&mut rt, "crew-remembered-undo-c2");
    assert_eq!(asked(&rt.state)[0].1, json!({"changeId": "c2", "undone": true}));
    let undone = change("c2", 9, "crew-bima", "crew-t-bima", &json!({"memberId": "bima", "undone": true}));
    reply(&mut rt, Ok(undone));
    assert!(says(&rt, FORGOTTEN));
}

#[test]
fn a_silent_hand_off_that_left_a_note_has_a_place_in_the_group() {
    let mut s = live(group_silent_scene);
    let key = "crew-group-turn-t-raka";
    assert!(!present(&runtime_with(live(group_silent_scene), DESKTOP), key), "Raka's part is a row under who asked");
    delta(&mut s, &[change("c1", 1, "crew-raka", "crew-t-raka", &json!({}))]);
    let rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, key) && says(&rt, ONE));
}

#[test]
fn code_and_the_chat_for_a_group_have_the_line_too() {
    let mut rt = drawn(crew::code_chat_remembered_scene, DESKTOP);
    assert!(says(&rt, ONE) && says(&rt, "Remembered 1 thing, changed\u{a0}1, forgot\u{a0}1"));
    tap(&mut rt, UNDO);
    assert_eq!(asked(&rt.state).len(), 1);
    let rt = drawn(crew::work_remembered_scene, DESKTOP);
    assert!(says(&rt, "Remembered: “The promo is never more than 80 bags”"));
}

#[test]
fn what_may_be_a_password_shows_no_word_and_undo_where_it_always_is() {
    let rt = drawn(crew::chat_remembered_undone_scene, DESKTOP);
    let words = "Remembered: a note that looks like a password";
    let said = rt.elements().into_iter().find(|e| e.text.as_deref() == Some(words) && !e.exiting).expect("the line");
    let undo = rect(&rt, "crew-remembered-undo-c2");
    assert!(said.rect[0] + said.rect[2] <= undo[0], "after the words");
}

#[test]
fn only_what_the_host_is_sure_of_has_a_line() {
    let mut s = live(crew::chat_knows_scene);
    let from = json!({"by": "unclear", "at": crate::ids::now_ms() as i64});
    delta(&mut s, &[change("c1", 1, "crew-raka", "u1", &json!({"from": from}))]);
    assert!(!says(&runtime_with(s, DESKTOP), ONE));
}

#[test]
fn a_device_that_may_only_look_has_no_undo() {
    let mut s = live(crew::chat_remembered_scene);
    s.device_trust.list.current_device_access = Some(DeviceAccess::ViewOnly);
    let rt = runtime_with(s, DESKTOP);
    assert!(says(&rt, ONE) && !present(&rt, UNDO));
}

#[test]
fn an_older_host_shows_nothing_new() {
    let mut s = live(crew::chat_knows_scene);
    let members = json!(s.crew.members);
    // It answers a scope it does not know with the whole crew.
    s.apply(Output::WatchState { watch: WsWatchName::Crew, scope: "remembered".into(), state: json!({"members": members}) });
    let error = WsError { code: "unsupported".into(), message: String::new(), details: None };
    s.apply(Output::WatchRefused { watch: WsWatchName::Crew, scope: "remembered".into(), error });
    assert!(s.crew.unavailable.is_none(), "the crew itself is fine");
    let rt = runtime_with(s, DESKTOP);
    assert!(says(&rt, "Knows what happened in") && !tells(&rt, "Remembered"));
}

#[test]
fn the_notes_are_watched_once_and_only_where_they_show() {
    let mut rt = drawn(crew::first_scene, DESKTOP);
    rt.state.crew_remembered_tick();
    assert_eq!(watches(&rt.state), 0, "Today does not tell about them");
    let mut rt = drawn(crew::chat_remembered_scene, DESKTOP);
    rt.state.crew_remembered_tick();
    rt.state.crew_remembered_tick();
    assert_eq!(watches(&rt.state), 1);
}

#[test]
fn memory_says_where_a_note_comes_from_and_opens_that_answer() {
    for size in [DESKTOP, PHONE] {
        let mut rt = drawn(crew::memory_from_scene, size);
        assert!(says(&rt, "From Shop team, yesterday"));
        assert!(tells(&rt, "Added by you, "));
        assert!(!present(&rt, "crew-memory-from-note-2"), "nobody knows which of two chats wrote it");
        assert!(!present(&rt, "crew-memory-everywhere-note-0"), "an older computer keeps no note to a group");
        tap(&mut rt, "crew-memory-from-note-0");
        assert_eq!(page(&rt.state), Some("shop-team"));
    }
}

#[test]
fn neighbouring_notes_from_the_same_place_say_it_once() {
    let mut s = memory();
    let yesterday = crate::ids::now_ms() as i64 - 24 * 60 * 60 * 1000;
    let note = |id: &str, by: Value| json!({"id": id, "text": format!("Note {id}"), "from": by});
    let shop = || json!({"by": "member", "at": yesterday, "chatId": "c", "place": {"kind": "group", "id": "gone"}});
    let user = || json!({"by": "user", "at": yesterday});
    let notes = json!([note("a", shop()), note("b", shop()), note("c", shop()), note("d", user()), note("e", shop())]);
    s.crew_ui.memory.stale = true;
    s.crew_about_tick(None);
    answer(&mut s, "crew_member_memory", Ok(json!({"notes": notes, "file": "MEMORY.md", "truncated": false})));
    let rt = runtime_with(s, PHONE);
    let shown = |id: &str| present(&rt, &format!("crew-memory-from-{id}"));
    assert_eq!(["a", "b", "c", "d", "e"].map(shown), [false, false, true, true, true]);
    assert!(says(&rt, "3 notes from a group that is gone, yesterday"));
    assert!(says(&rt, "Added by you, yesterday") && says(&rt, "From a group that is gone, yesterday"));
}

#[test]
fn an_origin_that_is_gone_is_named_and_opens_nothing() {
    let mut s = live(crew::memory_from_scene);
    s.crew.groups.retain(|group| group.id != "shop-team");
    let mut rt = runtime_with(s, DESKTOP);
    assert!(says(&rt, "From a group that is gone, yesterday"));
    tap(&mut rt, "crew-memory-from-note-0");
    assert!(matches!(rt.state.crew.crew_page, CrewPage::Member { .. }));
}

#[test]
fn a_note_of_a_group_that_keeps_to_itself_says_where_it_counts() {
    for size in [DESKTOP, PHONE] {
        let mut rt = drawn(crew::group_remembered_kept_scene, size);
        assert!(says(&rt, "Remembered: “We roast on Thursday” · only for Shop team"));
        assert!(says(&rt, "Remembered 2 things · only for Shop team"));
        assert!(says(&rt, "Remembered: “The rent is due on the 5th”"), "the line over it said it for both");
        // The person made one of them count everywhere.
        let of = json!({"memberId": "bima", "text": "The rent is due on the 5th"});
        rt.update_if(|s, _| {
            delta(s, &[change("c3", 9, "crew-bima", "crew-t-bima", &of)]);
            true
        });
        redraw(&mut rt);
        assert!(says(&rt, "Remembered 2 things") && says(&rt, "Remembered: “The rent is due on the 5th”"));
        assert!(says(&rt, "Remembered: “Invoices go out on Fridays” · only for Shop team"));
    }
}

#[test]
fn memory_says_where_a_note_counts_and_can_let_it_count_everywhere() {
    for size in [DESKTOP, PHONE] {
        let mut rt = drawn(crew::memory_kept_scene, size);
        assert!(says(&rt, "Only for Shop team, yesterday"));
        assert!(tells(&rt, "From a group that is gone, ") && tells(&rt, " · used nowhere"));
        assert!(!present(&rt, "crew-memory-everywhere-note-1"), "the person's own note counts everywhere");
        assert!(present(&rt, "crew-memory-everywhere-note-2") && present(&rt, "crew-memory-remove-note-2"));
        let button = rect(&rt, "crew-memory-everywhere-note-0");
        assert!(button[0] + button[2] <= rect(&rt, "crew-memory-remove-note-0")[0], "clear of the cross");

        tap(&mut rt, "crew-memory-everywhere-note-0");
        tap(&mut rt, "crew-memory-everywhere-note-0");
        let sent = calls(&rt.state, "crew_member_memory_everywhere");
        assert_eq!(sent.len(), 1, "one press, one request");
        assert_eq!(sent[0].1, json!({"memberId": "mia", "noteId": "note-0", "text": "The shop closes at 17:00 on Friday."}));
        assert!(says(&rt, "Only for Shop team, yesterday"), "until the computer did it");

        let at = crate::ids::now_ms() as i64 - 24 * 60 * 60 * 1000;
        let from = json!({"by": "member", "at": at, "chatId": "shop-mia", "place": {"kind": "group", "id": "shop-team"}});
        let notes = json!([{"id": "note-0", "text": "The shop closes at 17:00 on Friday.", "from": from}]);
        rt.update_if(|s, _| {
            answer(s, "crew_member_memory_everywhere", Ok(json!({"notes": notes, "file": "MEMORY.md", "truncated": false})));
            true
        });
        redraw(&mut rt);
        assert!(says(&rt, "From Shop team, yesterday") && !present(&rt, "crew-memory-everywhere-note-0"));
    }
}

/// Beside the words there is no room for them on a phone.
#[test]
fn on_a_phone_use_everywhere_stands_under_the_words() {
    for width in [320.0, 390.0] {
        let rt = drawn(crew::memory_kept_scene, (width, PHONE.1));
        for note in ["note-0", "note-2"] {
            let words = rect(&rt, &format!("crew-memory-from-{note}"));
            let button = rect(&rt, &format!("crew-memory-everywhere-{note}"));
            assert!(button[1] >= words[1] + words[3], "{note} at {width}");
            assert!((button[0] + 16.0 - words[0]).abs() < 1.0, "it begins where the words do");
            assert!(button[3] >= 44.0 && words[0] + words[2] <= rect(&rt, &format!("crew-memory-remove-{note}"))[0]);
        }
        assert!(rect(&rt, "crew-memory-from-note-2")[3] <= 60.0, "no column of four lines");
    }
    let rt = drawn(crew::memory_kept_scene, DESKTOP);
    let (words, button) = (rect(&rt, "crew-memory-from-note-0"), rect(&rt, "crew-memory-everywhere-note-0"));
    assert!(button[0] >= words[0] + words[2], "a desktop has room for both");
}

/// Of a list that is too long the host changes no line, but this changes none.
#[test]
fn a_note_in_a_list_that_is_too_long_can_count_everywhere() {
    fn too_long(s: &mut State) {
        crew::memory_kept_scene(s);
        let MemoryStatus::Ready(view) = &mut s.crew_ui.memory.status else { panic!("the notes") };
        view.truncated = true;
    }
    let mut rt = drawn(too_long, DESKTOP);
    tap(&mut rt, "crew-memory-remove-note-0");
    assert!(calls(&rt.state, "crew_member_memory_remove").is_empty());
    tap(&mut rt, "crew-memory-everywhere-note-0");
    assert_eq!(calls(&rt.state, "crew_member_memory_everywhere").len(), 1);
}

#[test]
fn a_note_that_could_not_be_made_to_count_everywhere_stays_and_the_page_says_so() {
    let mut rt = drawn(crew::memory_kept_scene, DESKTOP);
    let reads = |rt: &Runtime<State>| calls(&rt.state, "crew_member_memory").len();
    let before = reads(&rt);
    tap(&mut rt, "crew-memory-everywhere-note-0");
    rt.update_if(|s, _| {
        answer(s, "crew_member_memory_everywhere", Err(("CREW_NOTE_CHANGED", "the note is gone or was changed since")));
        true
    });
    redraw(&mut rt);
    assert!(says(&rt, "Only for Shop team, yesterday") && says(&rt, GONE));
    assert_eq!(reads(&rt), before + 1, "the list may be an old one, so it is read again");
}

/// Mia's Memory with one note, on a live link.
fn memory() -> State {
    let mut s = about();
    s.session.status = client::link::Status::Live;
    s.select_about_tab(AboutTab::Memory);
    s.crew_about_tick(None);
    let notes = json!({"notes": [{"id": "a", "text": "Likes concise replies"}], "file": "MEMORY.md", "truncated": false});
    answer(&mut s, "crew_member_memory", Ok(notes));
    s
}

#[test]
fn an_open_memory_page_shows_what_a_turn_just_wrote() {
    let mut s = memory();
    let reads = |s: &State| calls(s, "crew_member_memory").len();
    let before = reads(&s);
    delta(&mut s, &[change("c1", 1, "crew-raka", "u1", &json!({}))]);
    s.crew_about_tick(None);
    assert_eq!(reads(&s), before, "Raka's notes are not on this page");
    delta(&mut s, &[change("c2", 2, "crew-mia", "u1", &json!({"memberId": "mia"}))]);
    s.crew_about_tick(None);
    assert_eq!(reads(&s), before + 1);
}

#[test]
fn a_removed_note_goes_back_to_its_place_when_the_host_can() {
    let mut s = memory();
    s.remove_about_memory("mia", "a");
    answer(&mut s, "crew_member_memory_remove", Ok(json!({"notes": [], "file": "MEMORY.md", "truncated": false, "changeId": "c7"})));
    let toast = s.toasts.visible().last().expect("a notice").id;
    s.run_memory_undo(toast);
    let sent = calls(&s, "crew_remembered_set");
    assert_eq!(sent[0].1, json!({"changeId": "c7", "undone": true}));
    assert!(calls(&s, "crew_member_memory_add").is_empty());

    answer(&mut s, "crew_remembered_set", Err(("CREW_NOTE_CHANGED", "")));
    let offered = s.toasts.visible().iter().any(|t| t.action.is_some());
    assert!(!offered, "a second try would fail the same way");
}
