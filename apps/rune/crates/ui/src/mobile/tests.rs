//! The phone's icon buttons and sheet rows answer a tap and take keyboard focus.

use rune::{Cx, El, Env, Runtime, col};

struct S;

fn view(_: &S, _: &mut Cx<S>) -> El {
    let t = theme::tokens("termul", true);
    let x = theme::icons::named("X").expect("bundled icon");
    col()
        .child(super::icon_button(t, x, "Close").key("icon").on_press(|_: &mut S| {}))
        .child(super::sheet_row(t, x, "Delete", true).key("row").on_press(|_: &mut S| {}))
}

#[test]
fn phone_icon_buttons_and_sheet_rows_are_focusable() {
    let mut rt = Runtime::new(S, view, (390.0, 844.0), Env::new(true, 1.0));
    rt.frame(0.0);
    for key in ["icon", "row"] {
        let e = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).expect(key);
        assert!(e.focusable, "{key} is focusable");
        assert!(e.rect[3] >= super::TOUCH, "{key} keeps the 44 px floor");
    }
}
