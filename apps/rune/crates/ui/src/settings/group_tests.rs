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
