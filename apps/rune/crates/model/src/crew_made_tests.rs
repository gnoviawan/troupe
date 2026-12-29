use serde_json::{Value, json};
use troupe_protocol::ws::{CrewMadeFile, CrewMadeItems, CrewMadeState};

use super::{
    Made, More, Press, Row, Who, first, has_picture, icon_name, look_key, looks_for, more, of_item, other_items, press, press_words, shown_as,
    source, title, too_big, words,
};
use crate::crew_viewer::Shown;

const FIXTURE: &str = include_str!("../../../../../crates/troupe-protocol/fixtures/crew-made.json");

fn fixture(at: &str) -> Value {
    let all: Value = serde_json::from_str(FIXTURE).expect("the fixture");
    all.pointer(at).unwrap_or_else(|| panic!("no {at}")).clone()
}

/// What the host has at first, and then what it tells.
fn after(deltas: &[&str]) -> Made {
    let mut made = Made::default();
    assert!(made.replace(&fixture("/watch/state/state")).is_some());
    for delta in deltas {
        made.add(&fixture(&format!("/watch/{delta}/delta")));
    }
    made
}

fn file(fields: Value) -> CrewMadeFile {
    let mut out = json!({
        "id": "f", "rev": 1, "memberId": "bima", "from": {"by": "member", "at": 1, "chatId": "chat", "turnId": "t1"},
        "name": "Invoice 0412.pdf", "kind": "pdf", "fits": true, "edited": false, "size": 48_213, "path": "/home/dina/Invoice 0412.pdf",
        "elsewhere": false, "state": "here", "mark": "m1",
    });
    for (key, value) in fields.as_object().expect("fields") {
        out[key] = value.clone();
    }
    serde_json::from_value(out).expect("a file")
}

const BIMA: Who<'static> = Who { maker: "Bima", other: false, past: false, changer: None };

fn row(fields: Value) -> Row {
    let file = file(fields);
    Row { edited: file.edited, file }
}

fn says(fields: Value, who: Who<'_>) -> String {
    words(&row(fields), who, false).expect("words")
}

fn ids(rows: &[Row]) -> Vec<&str> {
    rows.iter().map(|row| row.file.id.as_str()).collect()
}

fn under(made: &Made, turn: &str) -> Vec<Row> {
    made.under(("chat-bima", turn), |_| true, &[], None)
}

#[test]
fn an_older_host_has_none_and_nobody_waits_for_it() {
    let mut made = Made::default();
    assert_eq!(made.replace(&json!({"members": [], "groups": []})), None);
    assert!(!made.known());
    assert!(after(&[]).known());
}

#[test]
fn an_answer_has_the_files_of_its_own_turn_and_the_rest_comes_last() {
    let made = after(&[]);
    assert_eq!(ids(&under(&made, "turn-1")), ["made-1", "made-2"]);
    let second = under(&made, "turn-2");
    assert_eq!(ids(&second), ["made-3", "made-5", "made-6", "made-7"]);
    assert_eq!(title(&second[3].file), "8 more files");
    assert_eq!(first(&second), (4, 0), "three files, and the row of the rest");
}

#[test]
fn the_host_says_which_turns_it_looked_at_also_when_there_is_nothing() {
    let made = after(&["delta.nothing_made"]);
    assert!(made.has_looked("chat-bima", "turn-2"));
    assert!(made.has_looked("chat-bima", "turn-4"));
    assert!(!made.has_looked("chat-bima", "turn-5"));
    assert!(under(&made, "turn-4").is_empty());
}

#[test]
fn a_look_at_a_turn_without_an_id_is_told_with_its_chat() {
    let mut made = after(&[]);
    assert_eq!(made.add(&json!({"files": [], "looked": [{"chatId": "chat-raka"}]})).chats, ["chat-raka"]);
    assert!(!made.has_looked("chat-raka", "turn-1"));
}

#[test]
fn a_row_fares_as_the_newest_frame_has_it() {
    let made = after(&["delta.changed_by_the_member", "delta.changed_by_nobody_knows_whom", "delta.moved", "delta.gone", "delta.away"]);
    let says = |id: &str, changer| {
        let file = made.get(id).expect("a row").clone();
        words(&Row { edited: file.edited, file }, Who { changer, ..BIMA }, false).expect("words")
    };
    assert_eq!(says("made-1", None), "Changed since then.");
    assert_eq!(says("made-2", None), "It is not in Bima's folder any more.");
    assert_eq!(says("made-5", None), "Your computer can't reach this file right now.");
    // An older frame that comes late does not bring back what was.
    let mut late = made.clone();
    late.add(&fixture("/watch/delta.changed_by_the_member/delta"));
    assert_eq!(late.get("made-1"), made.get("made-1"));
}

#[test]
fn a_row_goes_only_with_its_group() {
    let made = after(&["delta.group_deleted"]);
    assert!(made.get("made-4").is_none());
    let mut again = after(&[]);
    again.replace(&json!({"files": [], "looked": []}));
    assert!(again.get("made-1").is_some(), "one that is older than what the host sends stays");
}

#[test]
fn what_became_another_file_is_told_as_it_was() {
    let was = |made: &mut Made, frame: &str| made.add(&fixture(&format!("/watch/{frame}/delta"))).others;
    let mut made = after(&[]);
    let first = made.get("made-1").expect("a row").clone();
    assert_eq!(was(&mut made, "delta.changed_by_the_member"), [first]);
    assert_eq!(was(&mut made, "delta.gone").len(), 1);
    assert!(was(&mut made, "delta.gone").is_empty(), "told once");
    assert!(was(&mut made, "delta.away").is_empty(), "nobody knows that it is another one");
    assert_eq!(was(&mut made, "delta.group_deleted").len(), 1);
    let mut back = made.get("made-2").expect("a row").clone();
    (back.rev, back.state) = (back.rev + 1, CrewMadeState::Here);
    assert_eq!(made.add(&json!({"files": [back]})).others.len(), 1, "it is there again");
}

#[test]
fn a_file_of_a_group_that_keeps_to_itself_is_there_and_nowhere_else() {
    let made = after(&[]);
    let turn = "crew-5b0c7c1e-4a3f-4a56-8f0e-2f3f0c1f7a11";
    let rows = |group| made.under(("chat-bima-shop", turn), |_| false, &[], group);
    assert_eq!(ids(&rows(Some("shop"))), ["made-4"]);
    assert!(rows(Some("board")).is_empty());
    assert!(rows(None).is_empty());
}

#[test]
fn what_is_folded_into_an_answer_stands_under_it_once() {
    let mut made = Made::default();
    let at = |turn: &str, at: u64| json!({"by": "member", "at": at, "chatId": "chat", "turnId": turn});
    let files = [
        file(json!({"id": "a", "from": at("t1", 1)})),
        file(json!({"id": "b", "from": at("t1", 1), "name": "Prices.xlsx", "path": "/home/dina/Prices.xlsx"})),
        file(json!({"id": "c", "from": at("t2", 2), "edited": true})),
    ];
    made.replace(&json!({"files": files, "looked": []}));
    let folded = [("chat".to_owned(), "t1".to_owned())];
    let rows = made.under(("chat", "t2"), |_| true, &folded, None);
    assert_eq!(ids(&rows), ["c", "b"], "the invoice as the second round left it");
    assert!(!rows[0].edited, "it is new to who sees both rounds as one answer");
    assert_eq!(ids(&made.under(("chat", "t2"), |_| true, &[], None)), ["c"]);
}

#[test]
fn past_three_files_the_rest_waits_behind_a_press() {
    let of = |n: usize| (0..n).map(|n| row(json!({"id": n.to_string()}))).collect::<Vec<_>>();
    assert_eq!(first(&of(3)), (3, 0));
    assert_eq!(first(&of(5)), (3, 2));
    let mut with_list = of(4);
    with_list.push(row(json!({"kind": "list", "name": "", "count": 8})));
    assert_eq!(first(&with_list), (3, 9));
}

#[test]
fn each_kind_has_its_word() {
    let kinds = [
        ("pdf", "PDF"), ("picture", "Picture"), ("drawing", "Picture"), ("table", "Table"), ("document", "Document"), ("slides", "Slides"),
        ("text", "Text"), ("page", "Web page"), ("video", "Video"), ("sound", "Sound"), ("packed", "Packed files"), ("other", "File"),
        ("of a newer host", "File"),
    ];
    for (kind, word) in kinds {
        assert_eq!(says(json!({"kind": kind}), BIMA), word);
    }
    assert_eq!(says(json!({"kind": "folder", "count": 11}), BIMA), "11 files");
    assert_eq!(says(json!({"kind": "folder", "count": 1}), BIMA), "1 file");
    assert_eq!(words(&row(json!({"kind": "list", "count": 8})), BIMA, false), None);
}

#[test]
fn each_state_says_what_is_so() {
    let of_another = Who { other: true, ..BIMA };
    let past = Who { past: true, ..BIMA };
    let changer = Who { changer: Some("Raka"), ..BIMA };
    let table = [
        (json!({"edited": true}), BIMA, "PDF \u{b7} changed"),
        (json!({"size": 48_000_000}), BIMA, "PDF \u{b7} 48 MB"),
        (json!({"size": 2_100_000_000_u64}), BIMA, "PDF \u{b7} 2.1 GB"),
        (json!({}), of_another, "PDF \u{b7} from Bima"),
        (json!({}), past, "PDF \u{b7} from Bima's old folder"),
        (json!({"wasName": "Invoice.pdf"}), BIMA, "was Invoice.pdf"),
        (json!({"state": "changed"}), changer, "Raka changed it later."),
        (json!({"state": "changed"}), BIMA, "Changed since then."),
        (json!({"state": "gone"}), BIMA, "It is not in Bima's folder any more."),
        (json!({"state": "gone"}), past, "It is not in Bima's old folder any more."),
        (json!({"state": "gone", "elsewhere": true}), BIMA, "It is not there any more."),
        (json!({"state": "away"}), BIMA, "Your computer can't reach this file right now."),
        (json!({"state": "of a newer host"}), BIMA, "Your computer can't reach this file right now."),
        (json!({"fits": false, "kind": "other"}), BIMA, "It is called PDF, but it is something else."),
        (json!({"fits": false, "kind": "program"}), BIMA, "It is called PDF, but it is a program."),
        (json!({"name": "setup.exe", "kind": "program"}), BIMA, "A program. Troupe doesn't open it."),
    ];
    for (fields, who, expected) in table {
        assert_eq!(says(fields, who), expected);
    }
}

#[test]
fn the_button_does_what_this_device_can_do() {
    let table = [
        (json!({}), Some(Press::Open), Some(Press::Open)),
        (json!({"kind": "picture", "name": "Flyer.png"}), Some(Press::Open), Some(Press::Open)),
        (json!({"kind": "picture", "name": "Kitchen.heic"}), Some(Press::OwnApp), Some(Press::Copy)),
        (json!({"kind": "picture", "name": "Menu.psd"}), Some(Press::OwnApp), Some(Press::Copy)),
        (json!({"kind": "text", "name": "Notes.md"}), Some(Press::Open), Some(Press::Open)),
        (json!({"kind": "table", "name": "Prices.csv"}), Some(Press::Open), Some(Press::Open)),
        (json!({"kind": "table", "name": "Prices.xlsx"}), Some(Press::OwnApp), Some(Press::Copy)),
        (json!({"kind": "document"}), Some(Press::OwnApp), Some(Press::Copy)),
        (json!({"kind": "document", "name": "Book.epub"}), Some(Press::OwnApp), Some(Press::Copy)),
        (json!({"kind": "sound", "name": "Call.aac"}), Some(Press::OwnApp), Some(Press::Copy)),
        (json!({"kind": "packed", "name": "Photos.tgz"}), Some(Press::OwnApp), Some(Press::Copy)),
        // The viewer's rule keeps these from the computer's own apps, so the row does too.
        (json!({"kind": "table", "name": "Prices.xlsm"}), Some(Press::Copy), Some(Press::Copy)),
        (json!({"kind": "packed", "name": "extension.xyz"}), Some(Press::Copy), Some(Press::Copy)),
        (json!({"kind": "drawing"}), Some(Press::Copy), Some(Press::Copy)),
        (json!({"kind": "other"}), Some(Press::Copy), Some(Press::Copy)),
        (json!({"size": 60 * 1024 * 1024}), Some(Press::OwnApp), Some(Press::Copy)),
        (json!({"size": 200 * 1024 * 1024}), Some(Press::Show), None),
        (json!({"kind": "folder", "count": 11}), Some(Press::Show), Some(Press::List)),
        (json!({"kind": "list", "count": 8}), Some(Press::List), Some(Press::List)),
        (json!({"kind": "program", "name": "setup.exe"}), Some(Press::Copy), Some(Press::Copy)),
        (json!({"kind": "program", "fits": false}), None, None),
        (json!({"fits": false}), None, None),
        (json!({"state": "gone"}), None, None),
        (json!({"state": "away"}), Some(Press::Again), Some(Press::Again)),
    ];
    for (n, (fields, there, far)) in table.into_iter().enumerate() {
        let file = file(fields);
        assert_eq!((press(&file, true), press(&file, false)), (there, far), "case {n}");
    }
}

#[test]
fn a_file_that_can_t_come_here_says_where_it_is() {
    let big = |fields: Value| {
        let mut file = file(fields);
        file.size = 200 * 1024 * 1024;
        file
    };
    let past = Who { past: true, ..BIMA };
    let says = |fields: Value, who, short| too_big(&big(fields), who, short).expect("words");
    assert_eq!(says(json!({}), BIMA, false), "This file is too big to bring here. It is in Bima's folder on your computer.");
    assert_eq!(says(json!({"state": "changed"}), BIMA, true), "Too big to bring here. It is in Bima's folder.");
    assert_eq!(says(json!({}), past, true), "Too big to bring here. It is in Bima's old folder.");
    assert_eq!(says(json!({"elsewhere": true}), BIMA, true), "Too big to bring here. It is on your computer.");
    for fields in [json!({"state": "gone"}), json!({"fits": false}), json!({"kind": "folder"}), json!({"kind": "program"})] {
        assert_eq!(too_big(&big(fields), BIMA, false), None);
    }
    assert_eq!(too_big(&file(json!({})), BIMA, false), None);
}

#[test]
fn a_changed_file_says_that_another_one_opens() {
    let changed = file(json!({"state": "changed"}));
    assert_eq!(press_words(Press::Open, &changed), "Open the new one");
    assert_eq!(press_words(Press::Copy, &changed), "Save the new one");
    assert_eq!(press_words(Press::Open, &file(json!({}))), "Open");
    assert_eq!(press_words(Press::Show, &file(json!({}))), "Show in folder");
}

#[test]
fn the_menu_has_nothing_that_does_not_work() {
    assert_eq!(more(&file(json!({})), true, true), [More::Copy, More::Ask, More::Show]);
    assert_eq!(more(&file(json!({})), false, true), [More::Copy, More::Ask]);
    assert_eq!(more(&file(json!({"kind": "document"})), false, true), [More::Ask], "the button is the copy");
    assert_eq!(more(&file(json!({"fits": false})), false, false), [More::Copy]);
    assert_eq!(more(&file(json!({"kind": "program"})), true, true), [More::Ask, More::Show], "the button is the copy");
    assert_eq!(more(&file(json!({"kind": "folder"})), true, true), [More::Ask]);
    assert!(more(&file(json!({"state": "gone"})), true, true).is_empty());
    assert!(more(&file(json!({"state": "away"})), true, true).is_empty());
}

#[test]
fn only_a_light_file_that_is_what_it_is_called_shows_itself() {
    assert!(has_picture(&file(json!({})), true));
    assert!(!has_picture(&file(json!({"size": 3 * 1024 * 1024})), true));
    assert!(has_picture(&file(json!({"size": 3 * 1024 * 1024})), false));
    for fields in [json!({"size": 11 * 1024 * 1024}), json!({"state": "changed"}), json!({"fits": false}), json!({"kind": "drawing"}), json!({"kind": "table"})] {
        assert!(!has_picture(&file(fields), false));
    }
    assert!(has_picture(&file(json!({"kind": "picture", "name": "Flyer.png"})), true));
    assert!(!has_picture(&file(json!({"kind": "picture", "name": "Kitchen.heic"})), false), "nothing here draws it");
    assert_eq!(icon_name(&file(json!({"fits": false}))), "");
    assert_eq!(icon_name(&file(json!({}))), "Invoice 0412.pdf");
}

#[test]
fn a_look_asks_for_the_file_and_is_no_key_of_its_bytes() {
    let file = file(json!({}));
    let look = look_key(&file);
    assert_eq!(looks_for(&look), Some(source(&file, None)));
    assert_ne!(look, source(&file, None).key());
    assert_eq!(looks_for(&source(&file, None).key()), None);
}

#[test]
fn the_viewer_shows_what_the_host_found_and_not_what_the_name_says() {
    assert_eq!(shown_as(&file(json!({}))), Shown::Pdf);
    assert_eq!(shown_as(&file(json!({"kind": "program", "fits": false}))), Shown::Program);
    assert_eq!(shown_as(&file(json!({"kind": "text", "name": "Notes.md"}))), Shown::Markdown);
    assert_eq!(shown_as(&file(json!({"kind": "table", "name": "Prices.csv"}))), Shown::Table);
}

#[test]
fn a_file_of_a_folder_has_a_row_like_any_other() {
    let items: CrewMadeItems = serde_json::from_value(fixture("/http/items/body")).expect("the items");
    let made = after(&[]);
    let folder = made.get("made-3").expect("the folder");
    let rows: Vec<CrewMadeFile> = items.items.iter().map(|item| of_item(folder, item)).collect();
    let says = |file: &CrewMadeFile| words(&Row { edited: false, file: file.clone() }, BIMA, false);
    let said: Vec<_> = rows.iter().filter_map(says).collect();
    assert_eq!(said, ["PDF", "Changed since then.", "It is not in Bima's folder any more."]);
    assert_eq!(source(&rows[0], Some(0)).key(), "crew-made:made-3/0/2b7de1409c5fa836");
}

#[test]
fn a_list_that_is_read_again_tells_which_of_its_files_are_others() {
    let was: CrewMadeItems = serde_json::from_value(fixture("/http/items/body")).expect("the items");
    let folder = file(json!({"kind": "folder"}));
    assert!(other_items(&folder, &was, &was).is_empty());
    let mut now = was.clone();
    now.items[0].mark = "other".into();
    now.items[1].state = CrewMadeState::Gone;
    now.items[2].state = CrewMadeState::Here;
    let told = other_items(&folder, &was, &now);
    let told: Vec<_> = told.iter().map(|(item, was, now)| (*item, was.name.as_str(), now.as_ref().map(|file| file.mark.as_str()))).collect();
    assert_eq!(told, [(0, "0401.pdf", Some("other")), (1, "0402.pdf", None), (2, "0403.pdf", Some("6ea915d0bc4732f8"))]);
}
