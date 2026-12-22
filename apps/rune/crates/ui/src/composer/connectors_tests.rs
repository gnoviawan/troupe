//! The connector mark: a known brand, else a letter. A resolved picture is covered
//! with the brand path here only as far as the letter tile, which is what shows
//! when the host has no icon.

use std::rc::Rc;

use rune::{Cx, El, Env, Runtime};

use super::connectors::{ConnectorRow, Connectors, Footnote, OnConnectors, button, server_mark};

fn view(_: &(), _: &mut Cx<()>) -> El {
    let t = theme::tokens("termul", true);
    rune::col()
        .child(server_mark(t, "Wonder", None, 16.0).key("wonder"))
        .child(server_mark(t, "GitHub", None, 16.0).key("github"))
}

#[test]
fn an_unknown_server_is_a_letter_and_github_is_not() {
    let mut rt = Runtime::new((), view, (80.0, 80.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let texts: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
    assert!(texts.iter().any(|t| t == "W"), "Wonder falls back to a letter tile: {texts:?}");
    assert!(!texts.iter().any(|t| t == "G"), "GitHub keeps its brand mark, not a letter: {texts:?}");
}

fn menu(_: &(), _: &mut Cx<()>) -> El {
    let server = |name: &str, on: bool| ConnectorRow { id: name.into(), name: name.into(), on, needs_sign_in: !on, icon: None };
    let model = Connectors { rows: vec![server("GitHub", true), server("Linear", false)], footnote: Footnote::NextChat, open: true, disabled: false };
    let on: OnConnectors<()> = Rc::new(|_, _| {});
    let mut layer = Vec::new();
    let chip = button(theme::tokens("termul", true), "c", &model, &on, &mut layer);
    crate::overlay::root(rune::col().padding(20.0).pt(400.0).child(chip), layer)
}

#[test]
fn a_server_that_needs_sign_in_keeps_its_switch_over_a_sign_in_row() {
    let mut rt = Runtime::new((), menu, (800.0, 600.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let find = |f: &dyn Fn(&rune::ElementInfo) -> bool| rt.elements().into_iter().find(|e| f(e)).expect("drawn");
    let words = |w: &str| find(&|e| e.text.as_deref() == Some(w)).rect;
    assert_eq!(find(&|e| e.label.as_deref() == Some("Linear")).role, "menuitemcheckbox", "it can still be switched on");
    let (github, linear, sign_in) = (words("GitHub"), words("Linear"), words("Needs sign-in"));
    assert!(github[0] == linear[0] && linear[0] == sign_in[0], "a logo, a letter and the sign-in row start alike: {github:?} {linear:?} {sign_in:?}");
    assert!(sign_in[1] > linear[1]);
}
