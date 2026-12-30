//! What looks wrong in a request stands over its answers: whole, once, and before the yes, which steps
//! back. A request without it, and one from a computer that does not look, has the card it always had.

use rune::{ElementInfo, Runtime};
use serde_json::{Value, json};

use crate::State;
use crate::crew;
use crate::crew_approval_guard_tests::{answers, look, wait};
use crate::tests::{present, runtime_with, tap};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const SMALL: (f32, f32) = (320.0, 640.0);
const YES: &str = "crew-approval-send-perm-mia";
const MORE: &str = "crew-approval-checks-more-perm-mia";

fn scene(make: fn(&mut State)) -> State {
    let mut s = State::default();
    make(&mut s);
    s
}

fn draw(make: fn(&mut State), size: (f32, f32)) -> Runtime<State> {
    runtime_with(scene(make), size)
}

/// The scene of one strange thing, with `findings` in its place.
fn with(findings: Value) -> State {
    let mut s = scene(crew::check_alike_scene);
    s.crew_ui.approvals.requests[0].findings = serde_json::from_value(findings).expect("findings");
    s
}

fn at(rt: &Runtime<State>, key: &str) -> ElementInfo {
    let found = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key));
    found.unwrap_or_else(|| panic!("no element keyed {key}"))
}

/// The words of an element, without the marks that hold an address from left to right.
fn said(rt: &Runtime<State>, key: &str) -> String {
    at(rt, key).text.unwrap_or_default().replace(['\u{2066}', '\u{2069}'], "").replace('\u{a0}', " ")
}

fn label(rt: &Runtime<State>, key: &str) -> String {
    at(rt, key).label.unwrap_or_default()
}

fn line(n: usize) -> String {
    format!("crew-approval-check-{n}-perm-mia")
}

/// How many lines say what looks wrong in Mia's request.
fn lines(rt: &Runtime<State>) -> usize {
    (0..12).filter(|n| present(rt, &line(*n))).count()
}

/// Whether the words stand anywhere in the card of request `id`.
fn says(rt: &Runtime<State>, id: &str, words: &str) -> bool {
    let card = format!("crew-approval-{id}");
    rt.elements().iter().any(|e| !e.exiting && e.path.contains(&card) && e.text.as_deref().is_some_and(|text| text.contains(words)))
}

#[test]
fn the_sentence_stands_whole_over_the_answers_in_every_place() {
    let places: [(fn(&mut State), &str); 7] = [
        (crew::check_alike_scene, "perm-mia"),
        (crew::check_link_scene, "perm-mia"),
        (crew::check_group_scene, "perm-raka"),
        (crew::check_today_scene, "perm-leo"),
        (crew::check_code_scene, "perm-mia"),
        (crew::check_rtl_scene, "perm-mia"),
        (crew::check_button_scene, "perm-mia"),
    ];
    for (n, (make, id)) in places.into_iter().enumerate() {
        for size in [DESKTOP, PHONE, SMALL] {
            // On the smallest phone only her chat surely has the card in view.
            if size == SMALL && !matches!(n, 0 | 1 | 5 | 6) {
                continue;
            }
            let s = scene(make);
            let request = s.crew_ui.approvals.get(id).expect("the request");
            let sentence = request.findings[0].says.clone();
            let rt = runtime_with(s, size);
            let key = format!("crew-approval-check-0-{id}");
            let place = format!("place {n} at {size:?}");
            // A failed test names the place and never the sentence.
            assert!(said(&rt, &key) == sentence, "{place}: the words are not the computer's");
            let (line, card) = (at(&rt, &key), at(&rt, &format!("crew-approval-{id}")));
            assert_eq!(line.role, "status", "{place}");
            assert!(line.label.as_deref() == Some(sentence.as_str()), "{place}: what is read aloud is not the sentence");
            let yes = at(&rt, &format!("crew-approval-send-{id}"));
            assert!(line.rect[1] + line.rect[3] <= yes.rect[1], "{place}: over the answers");
            assert!(line.rect[0] >= card.rect[0] && line.rect[0] + line.rect[2] <= card.rect[0] + card.rect[2], "{place}: inside the card");
            let order: Vec<String> = rt.elements().into_iter().filter_map(|e| e.key).collect();
            let read = |key: &str| order.iter().position(|k| k == key);
            assert!(read(&key) < read(&format!("crew-approval-send-{id}")), "{place}: read before the answers");
        }
    }
}

/// The letter has a ground of its own, so that nothing the card says is taken for a part of it.
#[test]
fn the_letter_then_what_is_wrong_then_the_answers() {
    for size in [DESKTOP, PHONE, SMALL] {
        let rt = draw(crew::check_alike_scene, size);
        let (letter, card) = (at(&rt, "crew-approval-letter-perm-mia"), at(&rt, "crew-approval-perm-mia"));
        assert!(letter.fill != card.fill, "{size:?}: its own ground");
        let words = at(&rt, "crew-approval-preview-perm-mia").rect;
        assert!(words[0] >= letter.rect[0] + 12.0 && words[1] >= letter.rect[1] + 10.0, "{size:?}");
        assert!(words[0] + words[2] <= letter.rect[0] + letter.rect[2] - 11.5, "{size:?}: nothing hangs over its edge");
        let (line, yes) = (at(&rt, &line(0)).rect, at(&rt, YES).rect);
        assert!(letter.rect[1] + letter.rect[3] < line[1] && line[1] + line[3] <= yes[1], "{size:?}");
    }
}

#[test]
fn the_yes_loses_its_fill_and_keeps_its_place() {
    for size in [DESKTOP, PHONE] {
        let strange = draw(crew::check_alike_scene, size);
        let plain = draw(crew::check_older_host_scene, size);
        let edit = "crew-approval-edit-perm-mia";
        assert_eq!((label_of(&strange), label_of(&plain)), ("Send anyway".to_owned(), "Send".to_owned()));
        assert!(at(&strange, YES).fill == at(&strange, edit).fill, "{size:?}: no fill that Edit has not");
        assert!(at(&plain, YES).fill != at(&plain, edit).fill, "{size:?}: the plain card has its yes filled");
        assert_eq!(at(&strange, YES).rect[0], at(&plain, YES).rect[0], "{size:?}");
        assert_eq!(at(&strange, YES).rect[3], at(&plain, YES).rect[3], "{size:?}");
        let order = |rt: &Runtime<State>| at(rt, YES).rect[0] < at(rt, edit).rect[0] || at(rt, YES).rect[1] < at(rt, edit).rect[1];
        assert!(order(&strange) && order(&plain), "{size:?}: the yes stands first");
    }
}

/// The words on the yes.
fn label_of(rt: &Runtime<State>) -> String {
    let yes = at(rt, YES);
    let inside = rt.elements().into_iter().filter(|e| !e.exiting && e.path.starts_with(&yes.path));
    inside.filter_map(|e| e.text).next().unwrap_or_default()
}

#[test]
fn money_goes_out_under_its_own_words() {
    let rt = draw(crew::check_account_scene, PHONE);
    assert_eq!(label_of(&rt), "Pay anyway");
    let (line, consequence) = (at(&rt, &line(0)), at(&rt, "crew-approval-consequence-perm-mia"));
    assert!(line.rect[1] < consequence.rect[1], "what looks wrong comes first");
    assert_eq!(said(&rt, "crew-approval-consequence-perm-mia"), "This can move money. Troupe can't undo it.");
}

#[test]
fn a_card_with_a_finding_has_no_second_reason_and_no_offer() {
    for make in [crew::check_alike_scene as fn(&mut State), crew::check_account_scene, crew::check_several_scene] {
        for size in [DESKTOP, PHONE] {
            let rt = draw(make, size);
            assert!(!present(&rt, "crew-approval-always-perm-mia"), "no mark");
            assert!(!present(&rt, "crew-approval-rule-perm-mia"), "no switch");
        }
    }
    assert!(!present(&draw(crew::check_alike_scene, DESKTOP), "crew-approval-consequence-perm-mia"));
}

#[test]
fn a_computer_that_does_not_look_leaves_the_card_as_it_was() {
    for size in [DESKTOP, PHONE] {
        let rt = draw(crew::check_older_host_scene, size);
        assert_eq!(lines(&rt), 0);
        assert!(!present(&rt, "crew-approval-checks-perm-mia"));
        assert!(present(&rt, "crew-approval-rule-perm-mia"), "the switch is there");
        // Nothing may say that somebody looked.
        for words in ["check", "Check", "safe", "looks"] {
            assert!(!says(&rt, "perm-mia", words), "{size:?}: {words}");
        }
    }
}

#[test]
fn three_lines_and_the_rest_opens_in_place() {
    for size in [DESKTOP, PHONE] {
        let mut rt = draw(crew::check_many_scene, size);
        wait(&mut rt);
        assert_eq!(lines(&rt), 3);
        assert!(says(&rt, "perm-mia", "2 more to check"));
        // Its words begin where the sentences do, and what is after them is the arrow.
        let (button, words) = (at(&rt, MORE).rect, rt.elements().into_iter().find(|e| e.text.as_deref() == Some("2 more to check")).expect("its words").rect);
        let side = if size == PHONE { 16.0 } else { 8.0 };
        assert!(button[0] + button[2] - words[0] - words[2] >= side + 14.0, "{size:?}: {button:?} {words:?}");
        let first = at(&rt, &line(0)).rect[1];
        let third = at(&rt, &line(2)).rect[1] - first;
        // The app looks before every frame, so what moves now moved now.
        look(&mut rt);
        look(&mut rt);
        tap(&mut rt, MORE);
        assert!(!present(&rt, MORE), "the press does not come back");
        assert_eq!(lines(&rt), 5);
        assert_eq!(at(&rt, &line(2)).rect[1] - at(&rt, &line(0)).rect[1], third, "{size:?}: what stood there still does");
        // The buttons may have moved, so the pause begins again.
        look(&mut rt);
        tap(&mut rt, YES);
        assert!(answers(&rt.state).is_empty(), "{size:?}");
        wait(&mut rt);
        tap(&mut rt, YES);
        assert_eq!(answers(&rt.state).len(), 1, "{size:?}");
    }
}

#[test]
fn three_of_them_need_no_press() {
    let rt = draw(crew::check_several_scene, PHONE);
    assert_eq!(lines(&rt), 3);
    assert!(!present(&rt, MORE));
}

#[test]
fn what_the_computer_only_counted_is_said_and_not_offered() {
    let mut s = scene(crew::check_many_open_scene);
    s.crew_ui.approvals.requests[0].more_findings = 4;
    let rt = runtime_with(s, PHONE);
    assert_eq!(lines(&rt), 5);
    assert!(!present(&rt, MORE));
    assert!(says(&rt, "perm-mia", "4 more things to check are not shown here."));
}

#[test]
fn a_double_click_answers_nothing_while_the_card_is_new() {
    for size in [DESKTOP, PHONE] {
        let mut rt = draw(crew::check_alike_scene, size);
        look(&mut rt);
        tap(&mut rt, YES);
        tap(&mut rt, YES);
        assert!(answers(&rt.state).is_empty(), "nobody read it yet: {size:?}");
        wait(&mut rt);
        tap(&mut rt, YES);
        assert_eq!(answers(&rt.state), [("perm-mia".to_owned(), "allow".to_owned())]);
    }
}

#[test]
fn a_kind_this_app_does_not_know_shows_its_sentence() {
    let rt = runtime_with(with(json!([{ "kind": "aNewerKind", "about": "aNewerPart", "says": "The time in it is a holiday." }])), PHONE);
    assert_eq!(said(&rt, &line(0)), "The time in it is a holiday.");
    assert_eq!(label_of(&rt), "Send anyway");
}

#[test]
fn an_edit_says_that_it_does_not_change_who_gets_it() {
    let keeps = "crew-approval-edit-keeps-perm-mia";
    for size in [DESKTOP, PHONE] {
        let rt = draw(crew::check_edit_scene, size);
        assert_eq!(said(&rt, keeps), "This changes the words, not who gets it.");
        assert_eq!(lines(&rt), 1, "what looks wrong stays there");
        assert!(at(&rt, keeps).rect[1] >= at(&rt, "crew-approval-edit-field-perm-mia").rect[1]);
        assert!(at(&rt, keeps).rect[1] < at(&rt, &line(0)).rect[1]);
        let mut rt = draw(crew::check_amount_scene, size);
        tap(&mut rt, "crew-approval-edit-perm-mia");
        assert!(present(&rt, "crew-approval-edit-field-perm-mia") && !present(&rt, keeps), "the words are what is wrong");
        assert!(!present(&draw(crew::approval_edit_scene, size), keeps));
    }
}

#[test]
fn a_row_on_today_says_what_to_check() {
    for size in [DESKTOP, PHONE] {
        let rt = draw(crew::check_today_scene, size);
        for (id, words) in [("raka", "Check the link"), ("bima", "Check the amount")] {
            assert_eq!(said(&rt, &format!("crew-approval-row-check-perm-{id}")), words, "{size:?}");
            let row = at(&rt, &format!("crew-approval-row-perm-{id}"));
            let check = at(&rt, &format!("crew-approval-row-check-perm-{id}"));
            assert!(check.rect[0] + check.rect[2] <= row.rect[0] + row.rect[2] && check.rect[1] + check.rect[3] <= row.rect[1] + row.rect[3]);
        }
        let rt = draw(crew::today_waiting_scene, size);
        assert!(!present(&rt, "crew-approval-row-check-perm-raka"));
    }
    let rt = draw(crew::check_today_scene, PHONE);
    assert!(label(&rt, "crew-approval-row-perm-raka").ends_with(". Check the link"), "the row is one button there");
}

/// The chat's own prompt draws the answers this card has no button for. What looks wrong may not get
/// lost with the card.
#[test]
fn the_chats_own_prompt_says_it_too() {
    for size in [DESKTOP, PHONE] {
        let mut s = scene(crew::own_answers_scene);
        let request = s.crew_ui.approvals.requests.iter_mut().find(|r| r.request_id == "perm-sheet").expect("the sheet");
        request.findings = serde_json::from_value(json!([{ "kind": "new", "about": "to", "says": "New here." }])).expect("findings");
        let rt = runtime_with(s, size);
        let (line, prompt) = (at(&rt, "crew-approval-check-0-perm-sheet"), at(&rt, "permission-perm-sheet"));
        assert!(line.rect[1] + line.rect[3] <= prompt.rect[1], "{size:?}: over the prompt");
        assert!(!present(&draw(crew::own_answers_scene, size), "crew-approval-check-0-perm-sheet"));
    }
}

#[test]
fn the_files_that_go_along_stand_with_the_rest_of_the_mail() {
    for size in [DESKTOP, PHONE] {
        let rt = draw(crew::check_amount_scene, size);
        assert!(says(&rt, "perm-mia", "Goes along") && says(&rt, "perm-mia", "0412.pdf"), "{size:?}");
        assert!(!says(&rt, "perm-mia", "invoices/"), "{size:?}: its name, not where it lies");
    }
}

#[test]
fn a_command_that_may_send_says_that_nobody_looks_into_it() {
    let note = "crew-approval-may-send-perm-mia";
    let rt = draw(crew::check_command_scene, PHONE);
    assert_eq!(said(&rt, note), "This command may send something. Troupe doesn't check commands.");
    assert!(at(&rt, note).rect[1] < at(&rt, YES).rect[1]);
    assert!(!present(&draw(crew::approval_command_scene, PHONE), note));
}

#[test]
fn settings_promises_an_address_only_where_the_computer_looks() {
    let mut s = scene(crew::approval_settings_scene);
    let words = |s: &State| crew::approval_settings::always_asks_words(s);
    assert!(words(&s).contains("sends to an address that looks wrong"));
    let rt = runtime_with(scene(crew::approval_settings_scene), PHONE);
    assert!(present(&rt, "crew-always-check_first"), "its row comes from the computer's list");
    s.crew_ui.approval_settings.always.retain(|a| a.id != "check_first");
    assert!(!words(&s).contains("address"));
}

/// The one line with `address` in it, and how wide the address and what follows it are in its size.
fn new_here(address: &str, size: (f32, f32)) -> (ElementInfo, f32) {
    let says = format!("New here: {address}.");
    let mut rt = runtime_with(with(json!([{ "kind": "new", "about": "to", "value": address, "says": says }])), size);
    // The first frame tells the lines how wide they are.
    look(&mut rt);
    look(&mut rt);
    let font = if size == DESKTOP { ui::type_::sans(14.0, 400.0, 20.0) } else { ui::type_::sans(15.0, 400.0, 22.0) };
    let (wide, _) = rune::text::measure(&says["New here: ".len()..], &[], font, None);
    (at(&rt, &line(0)), wide)
}

/// The names of the addresses and not the addresses are in what a failed test says.
#[test]
fn an_address_stands_on_one_line_where_it_fits_and_breaks_where_it_does_not() {
    let addresses = [("the scene's", "orders@roaster-pay.example"), ("the widest", "wwwwwwwwww@mmmmmmmmmm.example")];
    for (name, address) in addresses {
        for size in [SMALL, PHONE, DESKTOP] {
            let (line, wide) = new_here(address, size);
            let drawn = line.text_size.expect("words")[0];
            assert!(drawn <= line.rect[2] + 0.5, "{name} at {size:?}: nothing hangs over its box");
            assert!(!line.text_cut, "{name} at {size:?}: and nothing is cut");
            if wide + 1.0 <= line.rect[2] {
                // A line as wide as the whole address holds it, as the words before it are shorter.
                assert!(drawn >= wide - 0.5, "{name} at {size:?}: it is not broken");
            }
        }
    }
    // The room is there on every phone but the smallest.
    for size in [PHONE, DESKTOP] {
        let (line, wide) = new_here(addresses[0].1, size);
        assert!(wide + 1.0 <= line.rect[2], "{size:?}");
    }
}
