//! The connector mark: a known brand, else a letter. A resolved picture is covered
//! with the brand path here only as far as the letter tile, which is what shows
//! when the host has no icon.

use rune::{Cx, El, Env, Runtime};

use super::connectors::server_mark;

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
