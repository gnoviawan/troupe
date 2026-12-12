//! GFM task boxes and code-fence colours in the chat's Markdown (#2525 item 14): the boxes
//! draw from the chat card's tokens instead of rune-kit's neutral palette, and the built-in
//! lexers actually colour a fence.

use rune::{Env, Runtime};
use rune_kit::syntax::{Paint, Syntax};

use super::{Hooks, highlighter, prose};

struct S;

const SOURCE: &str = "- [ ] todo\n- [x] done\n\n```bash\necho \"hello\"\n```\n";

fn view(_: &S, _: &mut rune::Cx<S>) -> rune::El {
    let t = theme::tokens("termul", true);
    prose(t, "reply", SOURCE, false, &Hooks::<S>::default())
}

#[test]
fn an_unchecked_task_box_draws_its_border() {
    let mut rt = Runtime::new(S, view, (760.0, 600.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    let t = theme::tokens("termul", true);
    let elements = rt.elements();
    let boxes: Vec<&rune::ElementInfo> = elements.iter().filter(|e| e.role == "checkbox").collect();
    assert_eq!(boxes.len(), 2, "an unchecked and a checked task box");
    let control = |item: &rune::ElementInfo| {
        elements
            .iter()
            .find(|e| e.key.as_deref() == Some("control") && e.path.starts_with(&item.path))
            .unwrap_or_else(|| panic!("a task box inside {}", item.path))
    };
    for item in &boxes {
        assert_eq!(control(item).rect[2], 16.0, "the box is 16 px: {:?}", control(item).rect);
    }
    let borders: Vec<_> = boxes.iter().map(|item| control(item).border_color).collect();
    assert!(
        borders.contains(&Some(t.colors.border)),
        "an unchecked box keeps a visible card-border outline: {borders:?}"
    );
    assert!(
        borders.contains(&Some(t.colors.primary)),
        "a checked box fills with primary: {borders:?}"
    );

}

/// `ui` takes rune-kit with `default-features = false`: without the `syntax` feature the
/// built-in highlighter returns no ranges and every fence draws plain text (#2525 item 14).
#[test]
fn the_builtin_highlighter_colours_a_bash_fence() {
    let highlights = highlighter().highlight(Some("bash"), "echo \"hello\"");
    assert!(
        highlights.iter().any(|(_, paint)| matches!(paint, Paint::Kind(Syntax::String))),
        "the quoted argument is a string token: {highlights:?}"
    );
}
