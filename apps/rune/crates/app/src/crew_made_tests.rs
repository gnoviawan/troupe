//! The files under an answer, as one sees them: a row of 64 in every state, in every place an answer
//! has, and the end of an answer in one frame.

use client::ws::Command;
use model::workspace::Tab;
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::WsWatchName;
use ui::chat::lightbox::LIGHTBOX;

use crate::composer::Host;
use crate::crew::made_scenes::{self as scenes, INVOICE, file, invoice_talk, tells as host_tells};
use crate::crew_groups_tests::{as_read, live, says, tells, update};
use crate::crew_rooms_tests::rect;
use crate::tests::{present, runtime_with, tap_settled};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const SMALL_PHONE: (f32, f32) = (320.0, 640.0);
const SIZES: [(f32, f32); 3] = [DESKTOP, PHONE, SMALL_PHONE];
const CHAT: &str = "crew-bima";
const ROW: &str = "crew-made-row-made-invoice";
const OPEN: &str = "crew-made-row-made-invoice-press";
const MORE: &str = "crew-made-row-made-invoice-more";
const PICTURE: &str = "crew-made-row-made-invoice-picture";
const VIEWER: &str = "crew-viewer";
/// What the viewer offers when the file is another one by now.
const NEW_ONE: &str = "Show the new one";
/// What says that a teammate is at work.
const AT_WORK: &str = "crew-now";

const ALL: [fn(&mut State); 13] = [
    scenes::one_scene,
    scenes::one_light_scene,
    scenes::one_indonesian_scene,
    scenes::picture_coming_scene,
    scenes::three_scene,
    scenes::folder_scene,
    scenes::changed_scene,
    scenes::gone_scene,
    scenes::group_simple_scene,
    scenes::group_detailed_scene,
    scenes::hand_off_scene,
    scenes::job_scene,
    scenes::code_scene,
];

fn drawn(scene: fn(&mut State), size: (f32, f32)) -> Runtime<State> {
    let mut s = live(scene);
    s.session.host = Some(crate::host::Host::quiet());
    let mut rt = runtime_with(s, size);
    rt.settle_all();
    rt.frame(0.1);
    rt
}

/// The keys of the rows on screen, from top to bottom.
fn rows(rt: &Runtime<State>) -> Vec<String> {
    let is_row = |key: &String| key.starts_with("crew-made-row-") && !["-press", "-more", "-picture", "-front"].iter().any(|end| key.ends_with(end));
    let mut rows: Vec<(f32, String)> = rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| Some((e.rect[1], e.key?))).filter(|(_, key)| is_row(key)).collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    rows.into_iter().map(|(_, key)| key).collect()
}

/// Where the text `words` stands.
fn place(rt: &Runtime<State>, words: &str) -> [f32; 4] {
    let is_it = |e: &rune::ElementInfo| !e.exiting && e.text.as_deref().is_some_and(|text| as_read(text) == words);
    rt.elements().into_iter().find(is_it).unwrap_or_else(|| panic!("nothing says {words}")).rect
}

fn fetched(rt: &Runtime<State>, key: &str) -> usize {
    rt.state.session.host.as_ref().expect("a host").asked(key).len()
}

/// One row, whose file has these `fields`. `at_home` on the computer that has it.
fn row_of(fields: &Value, at_home: bool, size: (f32, f32)) -> Runtime<State> {
    let mut s = live(invoice_talk);
    s.session.host = Some(crate::host::Host::quiet());
    if at_home {
        crate::explorer_host_tests::install_openers();
        s.host_switcher.active_host_id = model::remote_cache::LOCAL_HOST_ID.to_owned();
        s.host_switcher.is_local_supervised = true;
    }
    host_tells(&mut s, &[file(fields)]);
    let mut rt = runtime_with(s, size);
    rt.settle_all();
    rt.frame(0.1);
    rt
}

/// The key under which the bytes of the invoice are read.
fn invoice_key() -> String {
    format!("crew-made:{INVOICE}/-/5f1c2a90b7d34e68")
}

/// What the computer tells after the first answer.
fn hears(rt: &mut Runtime<State>, delta: &Value) {
    update(rt, |s| s.crew_made_watched(delta, true));
}

#[test]
fn a_row_is_64_high_in_every_state_and_its_buttons_have_room() {
    for size in SIZES {
        for (n, scene) in ALL.into_iter().enumerate() {
            let rt = drawn(scene, size);
            let rows = rows(&rt);
            assert!((1..=3).contains(&rows.len()), "scene {n} at {size:?} has {} rows", rows.len());
            for key in rows {
                let [x, y, w, h] = rect(&rt, &key);
                assert!((h - 64.0).abs() < 0.5 && w <= 460.5 && x >= 0.0 && x + w <= size.0, "scene {n} at {size:?}: {w} x {h}");
                for end in ["press", "more"] {
                    let button = format!("{key}-{end}");
                    if !present(&rt, &button) {
                        continue;
                    }
                    let [bx, by, bw, bh] = rect(&rt, &button);
                    assert!(bx >= x && bx + bw <= x + w + 0.5 && by >= y && by + bh <= y + h, "scene {n} at {size:?}: {end} is in the row");
                    assert!(size == DESKTOP || (bw >= 44.0 && bh >= 44.0), "scene {n} at {size:?}: a thumb finds {end}");
                    let [fx, _, fw, _] = rect(&rt, &format!("{key}-front"));
                    assert!(fx + fw <= bx, "scene {n} at {size:?}: the words end before {end}");
                }
            }
        }
    }
}

#[test]
fn on_a_phone_a_group_has_the_rows_from_margin_to_margin() {
    for size in [PHONE, SMALL_PHONE] {
        let [x, _, w, _] = rect(&drawn(scenes::one_scene, size), ROW);
        assert!((x - 16.0).abs() < 0.5 && (x + w - (size.0 - 16.0)).abs() < 0.5, "a teammate's chat at {size:?}: {x} and {w}");
        for scene in [scenes::group_simple_scene as fn(&mut State), scenes::group_detailed_scene] {
            let rt = drawn(scene, size);
            for key in rows(&rt) {
                let [gx, _, gw, _] = rect(&rt, &key);
                assert!((gx - x).abs() < 0.5 && (gw - w).abs() < 0.5, "{key} at {size:?}: {gx} and {gw}");
            }
        }
    }
}

#[test]
fn on_a_phone_what_a_file_is_has_one_line() {
    for (scene, words) in [
        (scenes::three_scene as fn(&mut State), "Table \u{b7} changed"),
        (scenes::group_simple_scene, "Table \u{b7} changed by Bima"),
        (scenes::group_simple_scene, "Picture \u{b7} from Raka"),
    ] {
        let line = place(&drawn(scene, PHONE), words)[3];
        assert!(line <= 20.5, "{words}: {line}");
    }
    let small = drawn(scenes::group_simple_scene, SMALL_PHONE);
    assert!(place(&small, "Picture \u{b7} from Raka")[3] <= 40.5);
    for name in ["Label Gayo Wine front.png", "Menu for print.pdf"] {
        let room = place(&drawn(scenes::three_scene, SMALL_PHONE), name)[2];
        assert!(room >= 110.0, "{name} has {room}, the room of twelve letters");
    }
}

#[test]
fn a_press_on_the_picture_or_the_words_is_a_press_on_the_button() {
    let front = |file: &str| format!("crew-made-row-made-{file}-front");
    for size in SIZES {
        let mut rt = drawn(scenes::one_scene, size);
        tap_settled(&mut rt, MORE);
        assert!(!present(&rt, VIEWER), "the menu has its own press at {size:?}");
        let mut rt = drawn(scenes::one_scene, size);
        tap_settled(&mut rt, &front("invoice"));
        assert!(present(&rt, VIEWER), "at {size:?}");
        assert_eq!(fetched(&rt, &invoice_key()), 1);

        let mut rt = drawn(scenes::three_scene, size);
        let copy = "crew-made:made-prices/-/c2";
        for _ in 0..2 {
            tap_settled(&mut rt, &front("prices"));
            assert_eq!(fetched(&rt, copy), 1, "none goes through while the copy comes, at {size:?}");
        }

        let mut rt = drawn(scenes::gone_scene, size);
        tap_settled(&mut rt, &front("invoice"));
        assert!(!present(&rt, VIEWER) && fetched(&rt, &invoice_key()) == 0, "one that is gone does nothing at {size:?}");
    }
}

#[test]
fn a_screen_reader_and_the_keyboard_have_one_button_for_a_file() {
    let rt = drawn(scenes::one_scene, DESKTOP);
    let front = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("crew-made-row-made-invoice-front")).expect("the front");
    assert_eq!((front.role, front.focusable), ("presentation", false));
}

#[test]
fn a_picture_takes_the_place_of_the_icon_and_moves_nothing() {
    for size in SIZES {
        let (coming, here) = (drawn(scenes::picture_coming_scene, size), drawn(scenes::one_scene, size));
        assert!(!present(&coming, PICTURE) && present(&here, PICTURE), "at {size:?}");
        for key in [ROW, OPEN, MORE, "crew-said-a1"] {
            assert_eq!(rect(&coming, key), rect(&here, key), "{key} at {size:?}");
        }
    }
}

#[test]
fn a_row_says_what_it_is_and_what_became_of_it() {
    let table: [(fn(&mut State), &[&str]); 5] = [
        (scenes::one_scene, &["Invoice 0412.pdf", "PDF", "Open"]),
        (scenes::three_scene, &["Picture", "Table \u{b7} changed", "PDF \u{b7} 48 MB"]),
        (scenes::folder_scene, &["Invoices", "11 files", "Open"]),
        (scenes::changed_scene, &["Raka changed it later.", "Changed since then.", "was Notes.md", "Open the new one", "Save the new one"]),
        (scenes::gone_scene, &["It is not in Bima's folder any more.", "Your computer can't reach this file right now.", "Try again", "It is called PDF, but it is a program."]),
    ];
    for (scene, words) in table {
        let rt = drawn(scene, DESKTOP);
        for words in words {
            assert!(says(&rt, words), "{words}");
        }
    }
    assert!(!present(&drawn(scenes::gone_scene, DESKTOP), OPEN), "nothing opens a file that is gone");
}

#[test]
fn files_of_one_answer_stand_in_one_order_at_every_size() {
    for size in SIZES {
        assert_eq!(rows(&drawn(scenes::changed_scene, size)), [ROW, "crew-made-row-made-prices", "crew-made-row-made-notes"], "at {size:?}");
    }
}

#[test]
fn the_files_stand_first_under_the_answer_they_came_with() {
    for size in SIZES {
        let rt = drawn(scenes::one_scene, size);
        let (said, row) = (rect(&rt, "crew-said-a1"), rect(&rt, ROW));
        assert!(row[1] >= said[1] + said[3] - 0.5 || row[1] + row[3] <= said[1] + said[3] + 0.5, "at {size:?}");
        assert!(row[1] > rect(&rt, "crew-message-a1")[1], "under the words at {size:?}");
    }
}

#[test]
fn in_simple_what_others_made_is_under_the_answer_that_has_their_work() {
    let all = ["crew-made-row-made-post", "crew-made-row-made-stock"];
    for size in [DESKTOP, PHONE] {
        for scene in [scenes::group_simple_scene as fn(&mut State), scenes::group_detailed_scene] {
            let mut found = rows(&drawn(scene, size));
            found.sort();
            assert_eq!(found, all, "each once at {size:?}");
        }
    }
    let simple = drawn(scenes::group_simple_scene, DESKTOP);
    assert!(says(&simple, "Picture \u{b7} from Raka") && says(&simple, "Table \u{b7} changed \u{b7} from Bima"));
    let detailed = drawn(scenes::group_detailed_scene, DESKTOP);
    assert!(says(&detailed, "Picture") && !tells(&detailed, "from Raka"), "under his own words nobody says whose it is");
}

#[test]
fn the_own_answer_has_what_somebody_else_made_for_it() {
    for size in [DESKTOP, PHONE] {
        let rt = drawn(scenes::hand_off_scene, size);
        assert_eq!(rows(&rt), [ROW, "crew-made-row-made-label"], "at {size:?}");
        assert!(says(&rt, "Picture \u{b7} from Raka"));
    }
}

#[test]
fn a_job_has_what_its_folded_rounds_made_once() {
    let rt = drawn(scenes::job_scene, DESKTOP);
    assert_eq!(rows(&rt).len(), 2);
    assert!(says(&rt, "suppliers.xlsx") && says(&rt, "Table"), "new to who sees all rounds as one");
}

#[test]
fn past_three_files_one_press_brings_the_rest() {
    let mut s = live(invoice_talk);
    let files: Vec<Value> = (0..5).map(|n| file(&json!({"id": format!("made-{n}"), "name": format!("Page {n}.pdf")}))).collect();
    host_tells(&mut s, &files);
    let mut rt = runtime_with(s, DESKTOP);
    assert_eq!(rows(&rt).len(), 3);
    let more = "crew-made-crew-bima-u1-rest";
    assert!(says(&rt, "2 more files"));
    tap_settled(&mut rt, more);
    assert_eq!(rows(&rt).len(), 5);
    tap_settled(&mut rt, more);
    assert_eq!(rows(&rt).len(), 3);
}

#[test]
fn a_file_that_a_group_keeps_to_itself_is_not_in_the_own_chat() {
    let mut s = live(invoice_talk);
    host_tells(&mut s, &[file(&json!({"onlyIn": ["shop-team"]}))]);
    assert!(rows(&runtime_with(s, DESKTOP)).is_empty());
}

#[test]
fn open_shows_the_file_over_the_talk() {
    let mut rt = drawn(scenes::one_scene, DESKTOP);
    tap_settled(&mut rt, OPEN);
    assert!(present(&rt, VIEWER) && rt.state.in_crew());
    assert_eq!(fetched(&rt, &invoice_key()), 1, "asked for by its id");
}

#[test]
fn a_program_is_only_kept_on_every_device_and_the_viewer_offers_the_same() {
    for (size, at_home) in [(DESKTOP, true), (DESKTOP, false), (PHONE, false)] {
        let mut rt = row_of(&json!({"name": "start.fish", "kind": "program"}), at_home, size);
        assert!(says(&rt, "A program. Troupe doesn't open it.") && !says(&rt, "Open"));
        tap_settled(&mut rt, OPEN);
        assert_eq!(fetched(&rt, &invoice_key()), 1, "a copy of it is fetched");

        let mut open = row_of(&json!({"name": "start.fish", "kind": "program"}), at_home, size);
        update(&mut open, |s| {
            let source = model::crew_sources::Source::of_key(&invoice_key()).expect("its key");
            s.view_file(crew::viewer::Handed::of(&source, "start.fish"));
        });
        assert!(says(&open, "This is a program. Troupe doesn't open it.") && says(&open, "Save a copy"));
        assert!(!says(&open, "Open in its own app"));
    }
}

#[test]
fn a_file_that_is_too_big_to_come_says_where_it_is_and_its_row_grows_no_line() {
    let big = json!({"name": "Shop.mp4", "kind": "video", "size": 200 * 1024 * 1024});
    let long = "This file is too big to bring here. It is in Bima's folder on your computer.";
    for (size, words) in [(DESKTOP, long), (PHONE, "Too big to bring here. It is in Bima's folder."), (SMALL_PHONE, "Too big to bring here. It is in Bima's folder.")] {
        let rt = row_of(&big, false, size);
        assert!(says(&rt, words) && !present(&rt, OPEN), "at {size:?}");
        assert!((rect(&rt, ROW)[3] - 64.0).abs() < 0.5, "at {size:?}");
        assert!(present(&rt, MORE), "its maker can still be asked at {size:?}");
    }
    let here = row_of(&big, true, DESKTOP);
    assert!(!says(&here, long) && says(&here, "Show in folder"));
}

#[test]
fn a_kind_the_viewer_keeps_from_the_computers_apps_is_kept_from_them_in_its_row() {
    for (name, kind, button) in [("Prices.xlsm", "table", "Save a copy"), ("Prices.xlsx", "table", "Open"), ("Book.epub", "document", "Open")] {
        assert!(says(&row_of(&json!({"name": name, "kind": kind}), true, DESKTOP), button), "{kind}: {button}");
    }
}

#[test]
fn a_file_that_changes_while_it_is_open_says_so_and_the_new_one_can_be_shown() {
    let notes = |rev: u64, state: &str, mark: &str| file(&json!({"name": "Notes.md", "kind": "text", "rev": rev, "state": state, "mark": mark}));
    let mut s = live(invoice_talk);
    s.session.host = Some(crate::host::Host::quiet());
    host_tells(&mut s, &[notes(1, "here", "a1")]);
    let mut rt = runtime_with(s, DESKTOP);
    tap_settled(&mut rt, OPEN);
    let key = format!("crew-made:{INVOICE}/-/a1");
    update(&mut rt, |s| assert!(s.viewer_read(&key, Ok(b"Deliver on Friday.".to_vec())).is_none(), "the viewer waited for it"));
    assert!(says(&rt, "Deliver on Friday.") && !says(&rt, NEW_ONE));
    hears(&mut rt, &json!({"files": [notes(2, "changed", "b2")]}));
    assert!(says(&rt, NEW_ONE) && says(&rt, "Deliver on Friday."));
    hears(&mut rt, &json!({"files": [notes(3, "gone", "b2")]}));
    assert!(!says(&rt, NEW_ONE) && says(&rt, "Deliver on Friday."), "what is open stays");
    hears(&mut rt, &json!({"files": [notes(4, "here", "a1")]}));
    assert!(!present(&rt, "crew-viewer-changed"), "it is the open one again");
}

#[test]
fn a_picture_of_a_row_opens_without_being_fetched_again() {
    let mut rt = drawn(scenes::three_scene, DESKTOP);
    tap_settled(&mut rt, "crew-made-row-made-label-press");
    assert!(rt.state.overlays.is_open(LIGHTBOX));
    assert!(present(&rt, "crew-made-row-made-label-picture"), "and its row keeps it");
    let store = rt.state.session.chat.images.clone().expect("a store");
    let wanted = store.take_wanted();
    assert!(wanted.files.is_empty() && wanted.web.is_empty(), "nothing is on its way");
}

#[test]
fn an_open_picture_that_has_changed_says_so_over_it_and_moves_nothing() {
    const IMAGE: &str = "image-lightbox-image-0";
    let label = |rev: u64, state: &str| file(&json!({"id": "made-label", "name": "Label Gayo Wine front.png", "kind": "picture", "rev": rev, "state": state, "mark": "9d0e"}));
    for size in SIZES {
        let mut rt = drawn(scenes::three_scene, size);
        tap_settled(&mut rt, "crew-made-row-made-label-press");
        let before = rect(&rt, IMAGE);
        assert!(!present(&rt, "crew-viewer-changed"));
        hears(&mut rt, &json!({"files": [label(2, "changed")]}));
        assert!(says(&rt, "This picture has changed."), "at {size:?}");
        assert_eq!(rect(&rt, IMAGE), before, "at {size:?}");
        let [x, y, w, h] = rect(&rt, "crew-viewer-changed");
        assert!(x >= 0.0 && y >= 0.0 && x + w <= size.0 && h <= 48.0, "one line at {size:?}");
        rt.pointer_down(x + 16.0, y + h / 2.0);
        rt.pointer_up(x + 16.0, y + h / 2.0);
        rt.settle_all();
        assert!(rt.state.overlays.is_open(LIGHTBOX), "a press on the words closes nothing at {size:?}");

        tap_settled(&mut rt, "crew-viewer-show-new");
        assert!(rt.state.overlays.is_open(LIGHTBOX) && !present(&rt, "crew-viewer-changed"));
        let store = rt.state.session.chat.images.clone().expect("a store");
        store.take_wanted();
        assert!(store.is_reading("crew-made:made-label/-/9d0e"), "the new one comes at {size:?}");
        hears(&mut rt, &json!({"files": [label(3, "gone")]}));
        assert!(says(&rt, "This picture is not there any more.") && !says(&rt, NEW_ONE), "at {size:?}");
    }
}

#[test]
fn in_code_open_goes_to_the_viewers_of_code() {
    let mut rt = drawn(scenes::code_scene, DESKTOP);
    assert_eq!(rows(&rt), [ROW]);
    tap_settled(&mut rt, OPEN);
    assert!(!present(&rt, VIEWER) && !rt.state.in_crew());
    let path = "/home/owner/.troupe/crew/bima/Invoice 0412.pdf";
    let leaves = model::workspace::leaves(rt.state.session.workspace.root());
    let has_it = |tab: &Tab| matches!(tab, Tab::Editor { file_path, .. } if file_path == path);
    assert!(leaves.iter().any(|leaf| leaf.tabs.iter().any(has_it)), "a tab has it");
}

/// A list with these files, open over the talk of `scene`.
fn listed(scene: fn(&mut State), items: &[Value], size: (f32, f32)) -> Runtime<State> {
    let mut rt = drawn(scene, size);
    update(&mut rt, |s| s.show_made_list(INVOICE, &json!({"count": items.len(), "items": items})));
    rt
}

/// A file of that list.
fn item(fields: &Value) -> Value {
    let mut out = json!({"item": 0, "name": "Notes.md", "path": "/home/owner/.troupe/crew/bima/Notes.md", "kind": "text", "fits": true, "size": 40, "state": "here", "mark": "i0"});
    out.as_object_mut().expect("a file").extend(fields.as_object().expect("fields").clone());
    out
}

const LIST: &str = "crew-made-files";
/// The button of the first file of the list.
const LISTED: &str = "crew-made-row-made-invoice-0-press";

#[test]
fn in_code_a_file_of_the_list_opens_in_a_tab_and_the_list_goes() {
    for size in [DESKTOP, PHONE] {
        let mut rt = listed(scenes::code_scene, &[item(&json!({}))], size);
        assert!(present(&rt, LIST));
        tap_settled(&mut rt, LISTED);
        assert!(!present(&rt, LIST) && !rt.state.in_crew(), "nothing lies over the tab at {size:?}");
        let leaves = model::workspace::leaves(rt.state.session.workspace.root());
        let has_it = |tab: &Tab| matches!(tab, Tab::Editor { file_path, .. } if file_path.ends_with("/Notes.md"));
        assert!(leaves.iter().any(|leaf| leaf.tabs.iter().any(has_it)), "a tab has it at {size:?}");
    }
}

/// How often the files of the list were asked for.
fn read_lists(rt: &Runtime<State>) -> usize {
    fetched(rt, &format!("/fs/made-file?id={INVOICE}"))
}

/// The computer answers with the files of the list.
fn hands(rt: &mut Runtime<State>, items: &[Value]) {
    update(rt, |s| s.crew_made_listed(INVOICE, Ok(json!({"count": items.len(), "items": items}))));
}

#[test]
fn try_again_on_a_file_of_the_list_reads_the_list_again() {
    for size in [DESKTOP, PHONE] {
        let away = item(&json!({"state": "away"}));
        let mut rt = listed(scenes::one_scene, std::slice::from_ref(&away), size);
        tap_settled(&mut rt, LISTED);
        tap_settled(&mut rt, LISTED);
        assert_eq!(read_lists(&rt), 1, "one press, one question at {size:?}");
        assert!(says(&rt, "Your computer can't reach this file right now."), "the rows stay at {size:?}");
        update(&mut rt, |s| s.crew_made_listed(INVOICE, Err(client::http::HttpError::Network(String::new()))));
        assert!(present(&rt, LISTED), "and also when that fails at {size:?}");
        tap_settled(&mut rt, LISTED);
        assert_eq!(read_lists(&rt), 2);
        hands(&mut rt, &[item(&json!({}))]);
        assert!(!says(&rt, "Your computer can't reach this file right now."));
        tap_settled(&mut rt, LISTED);
        assert_eq!(fetched(&rt, &format!("crew-made:{INVOICE}/0/i0")), 1, "it opens at {size:?}");
    }
}

#[test]
fn a_file_of_the_list_that_is_another_one_by_now_shows_the_new_one() {
    for size in [DESKTOP, PHONE] {
        let mut rt = listed(scenes::one_scene, &[item(&json!({}))], size);
        tap_settled(&mut rt, LISTED);
        let key = |mark: &str| format!("crew-made:{INVOICE}/0/{mark}");
        update(&mut rt, |s| assert!(s.viewer_read(&key("i0"), Err(("CREW_FILE_CHANGED".into(), String::new()))).is_none()));
        assert!(says(&rt, "This file has changed since."));
        assert_eq!(read_lists(&rt), 1, "nobody else tells at {size:?}");
        hands(&mut rt, &[item(&json!({"mark": "i1", "state": "changed"}))]);
        tap_settled(&mut rt, "crew-viewer-show-new");
        update(&mut rt, |s| assert!(s.viewer_read(&key("i1"), Ok(b"The new words.".to_vec())).is_none()));
        assert!(says(&rt, "The new words."), "at {size:?}");
    }
}

#[test]
fn the_menu_keeps_a_copy_and_asks_the_teammate() {
    for size in [DESKTOP, PHONE] {
        let mut rt = drawn(scenes::one_scene, size);
        tap_settled(&mut rt, MORE);
        for words in ["Save a copy", "Ask Bima about it"] {
            assert!(says(&rt, words), "{words} at {size:?}");
        }
        assert!(!tells(&rt, "Show in"), "the file is on another computer");
        tap_settled(&mut rt, "crew-made-menu-item0");
        assert_eq!(fetched(&rt, &invoice_key()), 1);
        tap_settled(&mut rt, MORE);
        tap_settled(&mut rt, "crew-made-menu-item1");
        let (composer, host) = (&rt.state.session.composer, Host::Chat(CHAT.into()));
        let typed = composer.drafts.get(&host).map(|draft| draft.edit.text.clone());
        // It waits for a draft that is read first.
        let waits = composer.saved.by_host.get(&host).and_then(|saved| saved.add.clone());
        let words = typed.into_iter().chain(waits).collect::<String>();
        assert!(words.contains("Invoice 0412.pdf"), "the question is in the box at {size:?}");
    }
}

#[test]
fn in_a_group_the_teammate_is_asked_there() {
    let mut rt = drawn(scenes::group_simple_scene, DESKTOP);
    tap_settled(&mut rt, "crew-made-row-made-stock-more");
    // The button of a sheet keeps a copy here, so the menu only asks.
    tap_settled(&mut rt, "crew-made-menu-item0");
    let draft = &rt.state.crew_ui.rooms.group("shop-team").expect("the group").draft.text;
    assert!(draft.contains("Bima") && draft.contains("Gayo stock.xlsx"));
}

#[test]
fn try_again_asks_for_one_byte_of_that_file() {
    let mut rt = drawn(scenes::gone_scene, DESKTOP);
    tap_settled(&mut rt, "crew-made-row-made-prices-press");
    let look = "crew-made-look:crew-made:made-prices/-/5f1c2a90b7d34e68";
    assert_eq!(fetched(&rt, look), 1);
    tap_settled(&mut rt, "crew-made-row-made-prices-press");
    assert_eq!(fetched(&rt, look), 1, "one press, one question");
    update(&mut rt, |s| assert!(s.crew_made_read(look, &Err(("CREW_FILE_AWAY".into(), String::new())))));
    tap_settled(&mut rt, "crew-made-row-made-prices-press");
    assert_eq!(fetched(&rt, look), 2);
}

#[test]
fn the_files_past_the_first_have_rows_too() {
    for size in SIZES {
        let rt = drawn(scenes::list_scene, size);
        assert!(present(&rt, "crew-made-files") && present(&rt, "crew-made-row-made-rest-0"), "at {size:?}");
        assert!(says(&rt, "It is not in Bima's folder any more."), "each says how it fares");
    }
}

fn with_a_store(s: &mut State) {
    scenes::picture_coming_scene(s);
    let wake: rune::Waker = std::sync::Arc::new(|| {});
    s.session.chat.images = Some(crate::chat_images::ChatImages::new(wake.clone()));
    s.session.viewers.waker = Some(wake);
}

#[test]
fn a_small_picture_is_asked_for_near_the_window_and_one_at_a_time_on_a_phone() {
    let mut rt = drawn(with_a_store, PHONE);
    let ticks = |rt: &mut Runtime<State>, at: f64| {
        rt.update_if(|s, tx| {
            s.now = at;
            s.crew_made_tick(at, tx).0
        });
        rt.frame(0.1);
    };
    ticks(&mut rt, 1.0);
    assert_eq!(fetched(&rt, &invoice_key()), 0, "the talk may still move");
    ticks(&mut rt, 1.5);
    assert_eq!(fetched(&rt, &invoice_key()), 1);
    ticks(&mut rt, 2.0);
    assert_eq!(fetched(&rt, &invoice_key()), 1, "once");
}

#[test]
fn a_photo_nothing_here_draws_goes_to_its_own_app_and_is_not_fetched_for_its_row() {
    for (name, wanted, at_home, button) in [("Kitchen.png", 1, true, "Open"), ("Kitchen.heic", 0, true, "Open"), ("Kitchen.heic", 0, false, "Save a copy")] {
        let mut rt = row_of(&json!({"name": name, "kind": "picture"}), at_home, DESKTOP);
        let store = crate::chat_images::ChatImages::new(std::sync::Arc::new(|| {}));
        update(&mut rt, |s| s.session.chat.images = Some(store.clone()));
        rt.update_if(|s, tx| s.crew_made_tick(1.0, tx).0);
        assert_eq!(store.take_wanted().files.len(), wanted, "{button}");
        assert!(says(&rt, button), "{button}");
        tap_settled(&mut rt, OPEN);
        assert_eq!(rt.state.overlays.is_open(LIGHTBOX), wanted == 1, "{button}");
        assert!(!present(&rt, VIEWER));
    }
}

/// Bima's answer, which is written while his turn is still at work. `knows` is whether the computer
/// tells what teammates make.
fn at_work(size: (f32, f32), knows: bool) -> Runtime<State> {
    let mut s = live(invoice_talk);
    if knows {
        host_tells(&mut s, &[]);
    }
    s.session.chat.acp.sessions.get_mut(CHAT).expect("the chat").active_turn = true;
    let mut rt = runtime_with(s, size);
    rt.settle_all();
    rt.frame(0.1);
    assert!(present(&rt, AT_WORK));
    rt
}

fn ends(rt: &mut Runtime<State>) {
    rt.update_if(|s, _| {
        s.session.chat.acp.sessions.get_mut(CHAT).expect("the chat").active_turn = false;
        true
    });
}

/// One frame as the window draws it: the app's own look, then the picture.
fn frame(rt: &mut Runtime<State>) {
    rt.update_if(|s, tx| {
        s.now += 0.016;
        s.crew_made_tick(s.now, tx).0
    });
    rt.frame(0.016);
}

fn looked(files: &[Value]) -> Value {
    json!({"files": files, "looked": [{"chatId": CHAT, "turnId": "u1"}]})
}

#[test]
fn the_end_of_an_answer_and_its_files_come_in_one_frame() {
    for size in SIZES {
        let mut rt = at_work(size, true);
        let before = (rect(&rt, "crew-said-a1"), rect(&rt, AT_WORK));
        ends(&mut rt);
        // The computer looks at the files for a quarter of a second.
        for n in 0..15 {
            frame(&mut rt);
            assert!(rows(&rt).is_empty() && present(&rt, AT_WORK), "frame {n} at {size:?} has the answer go on");
            assert_eq!((rect(&rt, "crew-said-a1"), rect(&rt, AT_WORK)), before, "frame {n} at {size:?}");
        }
        rt.update_if(|s, _| {
            s.crew_made_watched(&looked(&[file(&json!({}))]), true);
            true
        });
        frame(&mut rt);
        assert!(present(&rt, ROW) && !present(&rt, AT_WORK), "both in one frame at {size:?}");
        let there = rect(&rt, ROW);
        assert!((there[3] - 64.0).abs() < 0.5, "it does not grow at {size:?}");
        for n in 0..30 {
            frame(&mut rt);
            assert_eq!(rect(&rt, ROW), there, "frame {n} after it at {size:?}");
        }
    }
}

#[test]
fn an_answer_without_files_ends_as_soon_as_the_computer_looked() {
    let mut rt = at_work(DESKTOP, true);
    ends(&mut rt);
    frame(&mut rt);
    assert!(present(&rt, AT_WORK));
    hears(&mut rt, &looked(&[]));
    assert!(!present(&rt, AT_WORK) && rows(&rt).is_empty());
}

#[test]
fn nobody_waits_longer_than_half_a_second_and_a_late_file_still_comes() {
    let mut rt = at_work(DESKTOP, true);
    ends(&mut rt);
    for _ in 0..28 {
        frame(&mut rt);
    }
    assert!(present(&rt, AT_WORK));
    for _ in 0..8 {
        frame(&mut rt);
    }
    assert!(!present(&rt, AT_WORK));
    hears(&mut rt, &looked(&[file(&json!({}))]));
    assert_eq!(rows(&rt), [ROW]);
}

#[test]
fn an_older_computer_has_no_rows_and_nobody_waits_for_it() {
    let mut rt = at_work(DESKTOP, false);
    ends(&mut rt);
    frame(&mut rt);
    assert!(!present(&rt, AT_WORK) && rows(&rt).is_empty());
    // It answers the watch with its Crew view.
    update(&mut rt, |s| s.crew_made_watched(&json!({"members": [], "groups": []}), false));
    assert!(rows(&rt).is_empty());
}

#[test]
fn in_code_the_buttons_of_the_answer_come_with_its_files() {
    let mut s = live(scenes::code_scene);
    s.crew_ui.made = Default::default();
    host_tells(&mut s, &[]);
    s.session.chat.acp.sessions.get_mut(CHAT).expect("the chat").active_turn = true;
    let mut rt = runtime_with(s, DESKTOP);
    rt.settle_all();
    let copy = format!("copy:message:{CHAT}:a1-action");
    ends(&mut rt);
    frame(&mut rt);
    assert!(!present(&rt, &copy) && rows(&rt).is_empty());
    rt.update_if(|s, _| {
        s.crew_made_watched(&looked(&[file(&json!({}))]), true);
        true
    });
    frame(&mut rt);
    assert!(present(&rt, &copy) && present(&rt, ROW));
}

#[test]
fn the_files_are_asked_for_once_a_talk_is_on_screen_and_again_on_a_new_link() {
    let watches = |s: &State| {
        let asks = |c: &&Command| matches!(c, Command::Watch { watch: WsWatchName::Crew, scope } if scope == "made");
        s.session.sync.sent.iter().filter(asks).count()
    };
    let mut rt = drawn(scenes::one_scene, DESKTOP);
    for _ in 0..3 {
        frame(&mut rt);
    }
    assert_eq!(watches(&rt.state), 1);
    update(&mut rt, |s| s.crew_ui.made.relink());
    frame(&mut rt);
    assert_eq!(watches(&rt.state), 2);
    let mut today = drawn(crew::first_scene, DESKTOP);
    frame(&mut today);
    assert_eq!(watches(&today.state), 0);
}
