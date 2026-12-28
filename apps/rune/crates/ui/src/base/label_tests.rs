//! `label_for`: a press on the label focuses the control it names.

use rune::{Cx, El, Env, Runtime, col, el};

use super::label_for;

fn view(_: &(), _: &mut Cx<()>) -> El {
    let t = theme::tokens("termul", true);
    col()
        .gap(8.0)
        .child(label_for(t, "Name", false, "name-field").key("name-label"))
        .child(el().key("name-field").w(100.0).h(20.0).focusable(true))
}

#[test]
fn a_press_on_the_label_focuses_its_control() {
    let mut rt = Runtime::new((), view, (300.0, 100.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let (x, y) = rt.find("name-label").expect("the label");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for i in 0..4 {
        rt.frame(0.016 * f64::from(i + 1));
    }
    let field = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("name-field")).expect("the field");
    assert!(field.focused, "the field takes focus");
}
