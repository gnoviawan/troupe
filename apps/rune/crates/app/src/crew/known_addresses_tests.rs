//! The list of addresses Troupe knows: when it is read, what is searched for in it, and an address
//! that is taken out and put back.

use client::link::Status;
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use troupe_protocol::ws::DeviceAccess;

use super::super::known_addresses_view::row_key;
use crate::State;
use crate::crew;
use crate::crew_routines_tests::{answer, calls};
use crate::sync::CLOSED;
use crate::tests::{present, runtime_with, tap, tap_settled};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const LIST: &str = "crew_addresses";
const FORGET: &str = "crew_address_forget";
const OPEN: &str = "crew-known-open";
const SHEET: &str = "crew-known-sheet-dialog";
const REMOVED: &str = "Removed from the addresses Troupe knows";
const MAIL: &str = "orders@roaster.example";
const SITE: &str = "roaster.example";

/// Settings → Approvals with a link, and nothing known of the addresses yet.
fn settings() -> State {
    let mut s = State::default();
    crew::approval_settings_scene(&mut s);
    s.session.status = Status::Live;
    s.crew.host = Some(s.crew_computer());
    s
}

fn page(rows: &[(&str, u64)], total: u64, next: Option<&str>) -> Value {
    let rows: Vec<Value> = rows.iter().map(|(address, at)| json!({"address": address, "how": "wrote", "lastAt": at})).collect();
    let mut page = json!({"addresses": rows, "total": total});
    if let Some(next) = next {
        page["next"] = json!(next);
    }
    page
}

/// The list is open, with two addresses in it.
fn opened() -> State {
    let mut s = settings();
    s.known_addresses_tick();
    answer(&mut s, LIST, Ok(page(&[(MAIL, 9), (SITE, 8)], 2, None)));
    s.crew_ui.known.open = true;
    s
}

fn asked(s: &State) -> Vec<Value> {
    calls(s, LIST).into_iter().map(|(_, payload, _)| payload).collect()
}

/// The payload and the command id of each change on the wire.
fn changes(s: &State) -> Vec<(Value, String)> {
    calls(s, FORGET).into_iter().map(|(_, payload, id)| (payload, id.expect("a write has a command id"))).collect()
}

fn listed(s: &State) -> Vec<&str> {
    s.crew_ui.known.rows().map(|row| row.address.as_str()).collect()
}

fn search(s: &mut State, words: &str) {
    s.crew_ui.known.search = rune::TextEdit::new(words);
    s.crew_ui.known.searched();
    s.known_addresses_tick();
}

/// Presses the button of the newest notice, which has this title and this button.
fn press(s: &mut State, title: &str, button: &str) {
    let toast = s.toasts.visible().last().expect("a notice");
    assert_eq!((toast.title.as_str(), toast.action.as_deref()), (title, Some(button)));
    let id = toast.id;
    s.run_known_undo(id);
}

fn texts(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().iter().filter(|e| !e.exiting).filter_map(|e| e.text.clone()).collect()
}

fn update(rt: &mut Runtime<State>, change: impl FnOnce(&mut State)) {
    rt.update_if(|s, _| {
        change(s);
        true
    });
    rt.settle_all();
    rt.frame(0.1);
}

#[test]
fn the_row_says_how_many_and_opens_the_list() {
    for size in [DESKTOP, PHONE] {
        let mut s = settings();
        s.known_addresses_tick();
        s.known_addresses_tick();
        assert_eq!(asked(&s), [json!({})], "one read");
        let mut rt = runtime_with(s, size);
        assert!(!present(&rt, OPEN), "nothing is said before the computer answers");
        update(&mut rt, |s| answer(s, LIST, Ok(page(&[(MAIL, 9), (SITE, 8)], 212, None))));
        assert!(texts(&rt).iter().any(|w| w == "Addresses Troupe knows \u{b7} 212"));

        update(&mut rt, |s| s.crew_ui.known.open = true);
        let shown = texts(&rt);
        assert!(present(&rt, SHEET) && present(&rt, &row_key(MAIL)));
        assert!(shown.iter().any(|w| w.starts_with("You wrote it \u{b7} ")), "{shown:?}");
        rt.state.close_crew_sheet();
        assert!(!rt.state.crew_ui.known.open, "Back closes it");
    }
}

#[test]
fn an_older_computer_has_no_row() {
    let mut s = settings();
    s.known_addresses_tick();
    answer(&mut s, LIST, Err(("not_implemented", "unknown request type")));
    s.known_addresses_tick();
    assert_eq!(asked(&s).len(), 1, "it is not asked again on this link");
    let rt = runtime_with(s, DESKTOP);
    assert!(!present(&rt, OPEN) && present(&rt, "crew-always-card"));
}

#[test]
fn an_empty_list_says_how_one_gets_on_it() {
    for size in [DESKTOP, PHONE] {
        let mut s = State::default();
        crew::settings_addresses_empty_scene(&mut s);
        let rt = runtime_with(s, size);
        let empty = "None yet. An address counts as known after you wrote it or allowed something to it.";
        assert!(texts(&rt).iter().any(|w| w == empty));
        assert!(!present(&rt, "crew-known-search"), "there is nothing to search in");
    }
}

#[test]
fn a_row_says_where_it_counts_and_what_keeps_it_known() {
    for size in [DESKTOP, PHONE] {
        let mut s = State::default();
        crew::settings_addresses_scene(&mut s);
        let rt = runtime_with(s, size);
        let shown = texts(&rt);
        let says = |want: &str| shown.iter().any(|w| w == want);
        assert!(says("Only in Board team, which keeps to itself"), "{shown:?}");
        assert!(says("Also known from a mail address there. Remove that one too."), "{shown:?}");
        let keys: Vec<String> = rt.elements().iter().filter_map(|e| e.key.as_deref().map(str::to_owned)).collect();
        assert!(!keys.iter().any(|key| key.contains("roaster")), "a key can get into a log");
    }
}

#[test]
fn remove_acts_at_once_and_undo_brings_the_row_back_as_it_was() {
    let mut rt = runtime_with(opened(), DESKTOP);
    rt.settle_all();
    rt.frame(0.1);
    tap_settled(&mut rt, &format!("{}-remove", row_key(MAIL)));
    let s = &mut rt.state;
    assert_eq!(listed(s), [SITE], "gone before the answer");
    assert!(s.toasts.visible().is_empty(), "nothing is said before the host did it");
    s.remove_known_address(MAIL, 0.0);
    assert_eq!(changes(s).len(), 1, "a second press is for nothing");
    assert_eq!(changes(s)[0].0, json!({"address": MAIL}));

    answer(s, FORGET, Ok(json!({"total": 1})));
    assert_eq!((listed(s), s.crew_ui.known.total), (vec![SITE], 1));
    press(s, REMOVED, "Undo");
    let sent = changes(s);
    assert_eq!(sent[1].0, json!({"address": MAIL, "undone": true}));
    assert_ne!(sent[1].1, sent[0].1, "it is a command of its own");
    answer(s, FORGET, Ok(json!({"total": 2})));
    assert_eq!((listed(s), s.crew_ui.known.total), (vec![MAIL, SITE], 2));
    assert_eq!(s.crew_ui.known.rows().next().map(|row| row.last_at), Some(9));

    let reads = asked(s).len();
    s.known_addresses_tick();
    assert_eq!(asked(s).len(), reads + 1, "what a site says of its mail addresses is read again");
}

/// The list is a dialog, and the notice stands outside of it.
#[test]
fn undo_takes_a_press_while_the_list_is_open() {
    for size in [DESKTOP, PHONE] {
        let mut rt = runtime_with(opened(), size);
        rt.settle_all();
        rt.frame(0.1);
        tap_settled(&mut rt, &format!("{}-remove", row_key(MAIL)));
        update(&mut rt, |s| answer(s, FORGET, Ok(json!({"total": 1}))));
        let elements = rt.elements();
        let notices = elements.iter().find(|e| e.key.as_deref() == Some("toaster") && !e.exiting).expect("the notices");
        let undo = elements.iter().find(|e| e.key.as_deref() == Some("action") && e.path.starts_with(&notices.path));
        let [x, y, w, h] = undo.expect("the button of the notice").rect;
        rt.pointer_down(x + w / 2.0, y + h / 2.0);
        rt.pointer_up(x + w / 2.0, y + h / 2.0);
        rt.frame(0.016);
        let sent = changes(&rt.state);
        assert_eq!(sent.last().map(|(payload, _)| payload), Some(&json!({"address": MAIL, "undone": true})));
        assert!(rt.state.crew_ui.known.open && present(&rt, SHEET), "the list stays open");
    }
}

#[test]
fn a_change_the_host_did_not_do_is_offered_again() {
    let mut s = opened();
    s.remove_known_address(MAIL, 0.0);
    answer(&mut s, FORGET, Err((CLOSED, "the link closed")));
    assert_eq!(listed(&s), [MAIL, SITE], "it may still be there");
    press(&mut s, "Could not remove it", "Try again");
    answer(&mut s, FORGET, Err(("CREW_WRITE_FAILED", "full")));
    press(&mut s, "Could not remove it", "Try again");
    let sent = changes(&s);
    assert_eq!(sent[0], sent[1], "it may have landed, so it is the same command");
    assert_ne!(sent[2].1, sent[1].1, "a refused command is over");

    answer(&mut s, FORGET, Ok(json!({"total": 1})));
    press(&mut s, REMOVED, "Undo");
    answer(&mut s, FORGET, Err(("not_found", "too long ago")));
    let last = s.toasts.visible().last().expect("a notice");
    assert_eq!((last.title.as_str(), last.action.as_deref()), ("Could not put it back", None), "it can never work");
}

#[test]
fn the_search_reads_what_was_typed_last_and_outlives_the_link() {
    let mut s = opened();
    search(&mut s, " roa");
    search(&mut s, "roast");
    assert_eq!(asked(&s)[1..], [json!({"query": "roa"})], "one read at a time");
    answer(&mut s, LIST, Ok(page(&[(MAIL, 9)], 2, None)));
    s.known_addresses_tick();
    assert_eq!(asked(&s)[2], json!({"query": "roast"}));

    s.begin();
    s.session.status = Status::Live;
    assert!(s.crew_ui.known.open);
    assert_eq!(s.crew_ui.known.search.text, "roast");
    s.known_addresses_tick();
    assert_eq!(asked(&s).last(), Some(&json!({"query": "roast"})), "the new link reads it again");
}

#[test]
fn a_search_that_finds_nothing_says_what_was_searched_for() {
    let mut s = opened();
    search(&mut s, "roast");
    answer(&mut s, LIST, Ok(page(&[], 2, None)));
    let rt = runtime_with(s, DESKTOP);
    assert!(texts(&rt).iter().any(|w| w == "Nothing matches \u{201c}roast\u{201d}."));
}

#[test]
fn a_search_that_failed_does_not_show_the_rows_of_another() {
    let mut s = opened();
    search(&mut s, "biji");
    answer(&mut s, LIST, Err(("internal", "no")));
    s.known_addresses_tick();
    assert_eq!(asked(&s).len(), 2, "it waits for Try again");
    let mut rt = runtime_with(s, DESKTOP);
    rt.settle_all();
    rt.frame(0.1);
    assert!(present(&rt, "crew-known-failed") && !present(&rt, &row_key(MAIL)));
    tap(&mut rt, "crew-known-failed-retry");
    rt.state.known_addresses_tick();
    assert_eq!(asked(&rt.state).last(), Some(&json!({"query": "biji"})));
}

#[test]
fn the_end_of_the_list_asks_for_the_next_hundred() {
    for size in [DESKTOP, PHONE] {
        let mut s = State::default();
        crew::settings_addresses_scene(&mut s);
        s.session.status = Status::Live;
        let mut rt = runtime_with(s, size);
        rt.settle_all();
        assert!(asked(&rt.state).is_empty(), "nobody scrolled");
        rt.update_if(|_, tx| {
            tx.scroll_to_bottom_instant("crew-known-body");
            true
        });
        for _ in 0..4 {
            rt.frame(0.016);
        }
        assert_eq!(asked(&rt.state), [json!({"after": "1-1"})], "once");
        update(&mut rt, |s| answer(s, LIST, Ok(page(&[("last@biji.example", 1)], 212, None))));
        assert_eq!(listed(&rt.state).len(), 101);
        assert!(!present(&rt, "crew-known-more"), "that was all");
    }
}

/// The row under the one that goes moves up, and its Remove comes to stand under the finger.
#[test]
fn a_double_press_on_remove_takes_out_one_address() {
    for size in [DESKTOP, PHONE] {
        let mut rt = runtime_with(opened(), size);
        rt.settle_all();
        rt.frame(0.1);
        let remove = |address: &str| format!("{}-remove", row_key(address));
        tap(&mut rt, &remove(MAIL));
        rt.frame(0.1);
        tap(&mut rt, &remove(SITE));
        assert_eq!(listed(&rt.state), [SITE], "{size:?}");
        assert_eq!(changes(&rt.state).len(), 1);

        rt.frame(0.4);
        tap(&mut rt, &remove(SITE));
        assert!(listed(&rt.state).is_empty(), "a press of its own counts: {size:?}");
        assert_eq!(changes(&rt.state).len(), 2);
    }
}

#[test]
fn a_device_that_may_only_look_removes_nothing() {
    let mut s = opened();
    s.device_trust.list.current_device_access = Some(DeviceAccess::ViewOnly);
    s.remove_known_address(MAIL, 0.0);
    assert!(changes(&s).is_empty());
    let rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, &row_key(MAIL)), "it sees the list");
    assert!(!present(&rt, &format!("{}-remove", row_key(MAIL))));
}

#[test]
fn another_computer_gets_nothing_of_it() {
    let mut s = opened();
    s.remove_known_address(MAIL, 0.0);
    answer(&mut s, FORGET, Ok(json!({"total": 1})));
    s.leave_crew();
    assert!(s.toasts.visible().iter().all(|toast| toast.title != REMOVED), "its Undo would go to the other one");
    assert!(listed(&s).is_empty() && !s.crew_ui.known.open);
}

#[test]
fn typing_in_the_search_asks_the_computer() {
    let mut rt = runtime_with(opened(), DESKTOP);
    rt.settle_all();
    rt.frame(0.1);
    tap(&mut rt, "crew-known-search-input");
    rt.key(KeyEvent { key: Key::Text("biji".into()), mods: Mods::default() });
    rt.frame(0.1);
    rt.state.known_addresses_tick();
    assert_eq!(asked(&rt.state).last(), Some(&json!({"query": "biji"})));
}
