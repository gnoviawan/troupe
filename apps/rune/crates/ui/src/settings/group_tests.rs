use rune::{Cx, El, Env, Runtime, col, row};

use super::{described, page};

struct S;

/// Two actions wider together than the 240 px heading column, as on Settings → Agents.
fn view(_: &S, _: &mut Cx<S>) -> El {
    let t = theme::tokens("termul", true);
    let actions = vec![row().key("add").w(150.0).h(28.0), row().key("check").w(150.0).h(28.0)];
    let content = vec![row().key("card").w_full().h(80.0)];
    let group = page(900.0, || described(t, "agents", "Available agents", "Installed coding agents.", actions, content));
    col().w_full().child(group)
}

#[test]
fn split_actions_wrap_inside_the_heading_column() {
    let mut rt = Runtime::new(S, view, (900.0, 400.0), Env::new(true, 1.0));
    for _ in 0..3 {
        rt.frame(0.016);
    }
    let elements = rt.elements();
    let rect = |key: &str| elements.iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}")).rect;
    let (add, check, card) = (rect("add"), rect("check"), rect("card"));
    assert!(check[1] > add[1] + 8.0, "the second action moves to the next line: add {add:?} check {check:?}");
    assert!(check[0] + check[2] <= card[0], "the action stays clear of the content column: check {check:?} card {card:?}");
}
