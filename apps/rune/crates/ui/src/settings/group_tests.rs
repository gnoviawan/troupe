//! The split group's heading column: its actions wrap inside the 240 px column instead of
//! running over the card beside it (React's `flex-wrap` on the actions row).

use rune::{Cx, El, Env, Runtime};

use super::*;
use crate::{Button, ButtonSize, ButtonVariant};

fn heading_with_two_actions() -> El {
    let t = theme::tokens("termul", true);
    let sync = Button::new("Sync from .gitignore")
        .variant(ButtonVariant::Outline)
        .size(ButtonSize::Sm)
        .build(t)
        .key("sync");
    let add = Button::new("Add directory")
        .variant(ButtonVariant::Default)
        .size(ButtonSize::Sm)
        .build(t)
        .key("add");
    split_heading(t, Heading { title: "2 directories", ..Heading::default() }, vec![sync, add])
}

#[test]
fn a_split_headings_wide_actions_wrap_inside_its_column() {
    fn view(_: &(), _: &mut Cx<()>) -> El {
        heading_with_two_actions()
    }
    let mut rt = Runtime::new((), view, (HEADING, 320.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let elements = rt.elements();
    let rect = |key: &str| {
        elements
            .iter()
            .find(|e| e.key.as_deref() == Some(key))
            .map(|e| e.rect)
            .unwrap_or_else(|| panic!("{key}: {:?}", elements.iter().filter_map(|e| e.key.clone()).collect::<Vec<_>>()))
    };
    let (sync, add) = (rect("sync"), rect("add"));
    assert!(
        add[1] >= sync[1] + sync[3],
        "the second action drops under the first: sync {sync:?}, add {add:?}"
    );
    assert!(add[0] + add[2] <= HEADING, "the wrapped action stays inside the column: {add:?}");
}

#[test]
fn a_page_of_crew_has_its_own_line_and_gap_and_leaves_the_next_page_alone() {
    fn both(_: &(), _: &mut Cx<()>) -> El {
        let t = theme::tokens("termul", true);
        let one = |key: &str| described(t, key, "Limits", "Nobody works past these.", vec![], vec![el().key(format!("{key}-card")).h(40.0)]);
        col().w(900.0).child(crew_page(900.0, || one("crew"))).child(page(900.0, || one("settings")))
    }
    let mut rt = Runtime::new((), both, (900.0, 400.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let elements = rt.elements();
    let card = |key: &str| elements.iter().find(|e| e.key.as_deref() == Some(key)).expect(key).rect[0];
    assert_eq!((card("crew-card"), card("settings-card")), (264.0, 272.0));
    let lines: Vec<f32> = elements.iter().filter(|e| e.key.as_deref() == Some("description")).map(|e| e.rect[3]).collect();
    assert!(lines.len() == 2 && lines[0] == 16.0 && lines[1] > 18.0, "{lines:?}");
}
