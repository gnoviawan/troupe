use rune::{el, text_input, Env, Runtime, TextEdit};

use super::*;
use crate::type_::TEXT_BASE;

struct App {
    edit: TextEdit,
    phone: bool,
    one_row: bool,
    failed: bool,
}

fn draw(words: &str, phone: bool, one_row: bool, failed: bool) -> Runtime<App> {
    let view = |s: &App, _: &mut rune::Cx<App>| {
        let t = theme::tokens("termul", true);
        let button = |key: &str| el().key(key.to_owned()).w(32.0).h(32.0);
        let parts = MessageBox {
            key: "b".into(),
            field_key: "b-field".into(),
            phone: s.phone,
            one_row: s.one_row,
            busy: false,
            files: None,
            above: None,
            field: text_input(&s.edit, TEXT_BASE)
                .key("b-field")
                .w_full()
                .h(24.0),
            start: Some(button("b-add")),
            end: button("b-send"),
            strip: Strip {
                key: "b-strip".into(),
                faces: Vec::new(),
                words: "Goes to Mia".into(),
                failed: s.failed,
                one_line: false,
            },
        };
        col().child(
            col()
                .w(if s.phone { 358.0 } else { 640.0 })
                .child(message_box(t, parts)),
        )
    };
    let mut rt = Runtime::new(
        App {
            edit: TextEdit::new(words),
            phone,
            one_row,
            failed,
        },
        view,
        (800.0, 400.0),
        Env::new(true, 1.0),
    );
    rt.frame(0.0);
    rt
}

fn rect(rt: &Runtime<App>, key: &str) -> [f32; 4] {
    rt.presented(key)
        .unwrap_or_else(|| panic!("{key} is not drawn"))
        .0
}

#[test]
fn the_words_stand_over_the_buttons_and_the_line_under_both() {
    let rt = draw("Count the bags.", false, false, false);
    let (field, add, send) = (
        rect(&rt, "b-field"),
        rect(&rt, "b-add"),
        rect(&rt, "b-send"),
    );
    let (card, line) = (rect(&rt, "b-card"), rect(&rt, "b-strip"));
    assert!(
        field[1] + field[3] <= add[1],
        "the words over the buttons: {field:?} {add:?}"
    );
    assert!(
        (add[1] - send[1]).abs() < 1.0 && add[0] < send[0],
        "+ left and Send right: {add:?} {send:?}"
    );
    assert!(
        line[1] >= card[1] + card[3] - 1.0,
        "the line is under the card: {line:?} {card:?}"
    );
    assert!(
        (line[2] - card[2]).abs() < 1.0,
        "and as wide: {line:?} {card:?}"
    );
}

#[test]
fn a_phone_with_nothing_written_has_the_words_between_the_buttons() {
    let rt = draw("", true, true, false);
    let (field, add, send) = (
        rect(&rt, "b-field"),
        rect(&rt, "b-add"),
        rect(&rt, "b-send"),
    );
    assert!(
        add[0] + add[2] <= field[0] && field[0] + field[2] <= send[0],
        "{add:?} {field:?} {send:?}"
    );
}

#[test]
fn a_failure_is_read_out_as_one() {
    let role = |failed| {
        let rt = draw("Hi", false, false, failed);
        rt.elements()
            .into_iter()
            .find(|e| e.text.as_deref() == Some("Goes to Mia"))
            .expect("the line")
            .role
    };
    assert_eq!((role(false), role(true)), ("status", "alert"));
}
