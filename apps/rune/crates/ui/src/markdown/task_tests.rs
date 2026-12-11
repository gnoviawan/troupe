//! GFM task boxes and code-fence colours in the chat's Markdown (#2525 item 14): the boxes
//! draw from the chat card's tokens instead of rune-kit's neutral palette, and a highlighted
//! fence keeps its syntax colours.

use rune::{Env, Runtime};

use super::{Hooks, prose};

struct S;

const SOURCE: &str = "- [ ] todo\n- [x] done\n\n```bash\necho \"hello\"\n```\n";

fn view(_: &S, _: &mut rune::Cx<S>) -> rune::El {
    let t = theme::tokens("termul", true);
    prose(t, "reply", SOURCE, false, &Hooks::<S>::default())
}

#[test]
fn an_unchecked_task_box_draws_its_border_and_a_code_fence_keeps_its_syntax_colours() {
    let rt = Runtime::new(S, view, (760.0, 600.0), Env::new(true, 1.0));
    let t = theme::tokens("termul", true);
    let elements = rt.elements();
    let item = |key: &str| elements.iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key} drawn")).path.clone();
    let control = |item: &str| {
        elements
            .iter()
            .find(|e| e.key.as_deref() == Some("control") && e.path.starts_with(item))
            .unwrap_or_else(|| panic!("the task box inside {item}"))
    };

    let unchecked = control(&item("i0"));
    assert_eq!(unchecked.rect[2], 16.0, "the box is 16 px: {:?}", unchecked.rect);
    assert_eq!(
        unchecked.border_color,
        Some(t.colors.border),
        "an unchecked box keeps a visible card-border outline"
    );
    let checked = control(&item("i1"));
    assert_eq!(
        checked.border_color,
        Some(t.colors.primary),
        "a checked box fills with primary"
    );

    assert!(
        elements.iter().any(|e| {
            e.text.as_deref().is_some_and(|text| text.contains("hello"))
                && e.text_color == Some(t.syntax.string)
        }),
        "the bash fence's string keeps its syntax colour"
    );
}
